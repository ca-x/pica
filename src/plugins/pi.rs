use crate::{
    agents::{Agent, Change},
    apply::object,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::Path;

/// Pi clamps the requested level to `off` for models without reasoning support.
/// Only opt in models actually selected with a thinking level, never the whole source.
pub(crate) fn sync_thinking(agent: Agent, root: &Path, changes: &mut [Change]) -> Result<()> {
    if agent.model != "pi" || agent.options().is_empty() {
        return Ok(());
    }
    let settings_path = agent.path(root, agent.option_file())?;
    let Some((_, _, bytes)) = changes.iter().find(|file| file.0 == settings_path) else {
        return Ok(());
    };
    if bytes.trim_ascii().is_empty() {
        return Ok(());
    }
    let settings: Value = serde_json::from_slice(bytes)?;
    let main = (settings["defaultProvider"] == "pica")
        .then(|| settings["defaultModel"].as_str())
        .flatten();
    let sub = &settings["subagents"];
    let secondary = sub["defaultModel"]
        .as_str()
        .and_then(|id| id.strip_prefix("pica/"));
    let requests = [
        (main, settings["defaultThinkingLevel"].as_str()),
        (secondary, sub["defaultThinking"].as_str()),
    ];
    let mut selected = requests
        .into_iter()
        .filter_map(|(model, level)| {
            let level = level?;
            matches!(
                level,
                "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
            )
            .then_some((model?, level))
        })
        .peekable();
    if selected.peek().is_none() {
        return Ok(());
    }
    let path = agent.path(root, 0)?;
    let (_, _, bytes) = changes
        .iter_mut()
        .find(|file| file.0 == path && !file.2.is_empty())
        .context("缺少 Pi 模型目录，请先重新切换模型")?;
    let mut doc: Value = serde_json::from_slice(bytes)?;
    let mut changed = false;
    for (id, level) in selected {
        let entry = doc
            .pointer_mut("/providers/pica/models")
            .and_then(Value::as_array_mut)
            .and_then(|models| models.iter_mut().find(|m| m["id"] == id))
            .context("Pi 模型目录中没有所选模型，请先重新切换模型")?;
        ensure!(
            entry.get("reasoning").is_none() || entry["reasoning"] == true,
            "Pi 模型 {id} 未启用 reasoning，请先检查 models.json"
        );
        if entry.get("reasoning").is_none() {
            entry["reasoning"] = json!(true);
            changed = true;
        }
        if entry.get("thinkingLevelMap").is_some() || matches!(level, "xhigh" | "max") {
            let map = object(entry, "thinkingLevelMap")?;
            if let Some(mapped) = map.get(level) {
                ensure!(
                    mapped.is_string(),
                    "Pi 模型 {id} 已禁用 {level}，请检查 thinkingLevelMap"
                );
            } else if matches!(level, "xhigh" | "max") {
                map[level] = json!(level);
                changed = true;
            }
        }
    }
    if changed {
        *bytes = serde_json::to_vec_pretty(&doc)?;
    }
    Ok(())
}
