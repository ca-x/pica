use super::models::pi_api;
use crate::{
    Source,
    agents::{Agent, Change},
    apply::object,
    read,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::Path;

fn patch_rows(bytes: &[u8]) -> Result<Vec<Value>> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let text = std::str::from_utf8(bytes)?;
    ensure!(
        !text.contains("!!") && !text.contains("<<:") && !text.contains("!<"),
        "DSH 包含自定义 YAML 标签或合并键，请手动编辑"
    );
    serde_yaml::from_str(text).context("DSH profile 格式错误")
}

fn config<'doc>(rows: &'doc mut Vec<Value>, name: &str) -> Result<&'doc mut Value> {
    let mut matches = rows.iter().enumerate().filter(|(_, row)| row["id"] == name);
    let index = if let Some((index, _)) = matches.next() {
        ensure!(matches.next().is_none(), "重复的 DSH 配置：{name}");
        index
    } else {
        rows.push(json!({"id":name}));
        rows.len() - 1
    };
    object(&mut rows[index], "config")
}

pub fn dsh(original: &[u8], endpoint: &str, source: &Source, id: &str) -> Result<Vec<u8>> {
    let mut rows = patch_rows(original)?;
    let providers = object(config(&mut rows, "llm-pi-ai")?, "providers")?;
    let models: Vec<_> = source
        .catalog()
        .map(|(id, name)| json!({"id":id,"name":name}))
        .collect();
    providers["pica"] = json!({"displayName":"Pica","api":pi_api(&source.kind),"baseURL":endpoint,"apiKeyEnv":"PICA_DSH_KEY","models":models});
    let default = config(&mut rows, "agent-default-model")?;
    default["provider"] = json!("pica");
    default["model"] = json!(id);
    Ok(serde_yaml::to_string(&rows)?.into_bytes())
}

fn credentials(original: &[u8], key: &str) -> Result<Vec<u8>> {
    let mut doc: Value = if original.is_empty() {
        json!({"version":1,"records":{}})
    } else {
        serde_yaml::from_slice(original).context("DSH 凭据文件格式错误")?
    };
    ensure!(doc["version"] == 1, "不支持的 DSH 凭据文件版本");
    object(&mut doc, "refs")?["PICA_DSH_KEY"] = json!(key);
    Ok(serde_yaml::to_string(&doc)?.into_bytes())
}

fn desktop(original: &[u8], profile: &str, metadata: bool) -> Result<Vec<u8>> {
    let mut doc: Value = if original.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(original)?
    };
    let map = doc.as_object_mut().context("Claude Desktop 配置不是对象")?;
    if metadata {
        let entries = map
            .entry("entries")
            .or_insert(json!([]))
            .as_array_mut()
            .context("Claude Desktop entries 不是数组")?;
        if !entries.iter().any(|entry| entry["id"] == profile) {
            entries.push(json!({"id":profile,"name":"Pica"}));
        }
        doc["appliedId"] = json!(profile);
    } else {
        doc["deploymentMode"] = json!("3p");
    }
    Ok(serde_json::to_vec_pretty(&doc)?)
}

pub fn companions(
    changes: &mut Vec<Change>,
    agent: Agent,
    root: &Path,
    source: &Source,
    id: &str,
) -> Result<()> {
    match agent.model {
        "claude-desktop" => {
            let profile = Path::new(agent.files[0])
                .file_stem()
                .and_then(|stem| stem.to_str())
                .context("无效的 profile ID")?;
            for index in 1..=3 {
                let path = agent.path(root, index)?;
                let original = read(&path)?;
                let updated = desktop(&original, profile, index == 1)?;
                changes.push((path, original, updated));
            }
        }
        "dsh" => {
            let overrides = patch_rows(&read(&agent.path(root, 1)?)?)?;
            ensure!(
                !overrides.iter().any(|row| matches!(
                    row["id"].as_str(),
                    Some("llm-pi-ai" | "agent-default-model")
                ) && !row["config"].is_null()),
                "DSH 主页补丁覆盖了 profile，请先检查 cordis.patch.yml"
            );
            for index in 2..=6 {
                let path = agent.path(root, index)?;
                if matches!(index, 4 | 5) && !path.try_exists()? {
                    continue;
                }
                ensure!(
                    !path.parent().context("缺少 profile 目录")?.is_symlink(),
                    "不覆盖链接的 DSH profile"
                );
                let original = read(&path)?;
                let updated = match index {
                    2 => credentials(&original, &source.key)?,
                    6 => super::defaults::patch_env(
                        std::str::from_utf8(&original)?,
                        &[("PICA_DSH_KEY", &source.key)],
                    )?
                    .into_bytes(),
                    _ => dsh(&original, &agent.model_endpoint(source)?, source, id)?,
                };
                changes.push((path, original, updated));
            }
        }
        _ => {}
    }
    Ok(())
}
