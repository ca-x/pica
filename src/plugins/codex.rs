mod daemon;
pub use daemon::{RestartError, StaleCatalog};

use crate::Source;
use crate::agents::{Agent, Change};
use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::{Value, json};
use std::path::Path;
use toml_edit::{DocumentMut, Item, Table, value};

pub(crate) const CATALOG_FILENAME: &str = "pica-model-catalog.json";
const MODEL_CATALOG_JSON: &str = "model_catalog_json";
const BASE_INSTRUCTIONS: &str = "You are Codex, a coding agent. You and the user share the same workspace and collaborate to achieve the user's goals.";
const DEFAULT_CONTEXT_WINDOW: u64 = 128_000;
const PRIORITY: u64 = 1000;
const REASONING_LEVELS: &[(&str, &str)] = &[
    ("none", "Disable Thinking"),
    ("minimal", "Minimal reasoning"),
    ("low", "Fast responses with lighter reasoning"),
    (
        "medium",
        "Balances speed and reasoning depth for everyday tasks",
    ),
    ("high", "Greater reasoning depth for complex problems"),
    ("xhigh", "Extra high reasoning depth for complex problems"),
    ("max", "Maximum reasoning depth for the hardest problems"),
    ("ultra", "Ultra reasoning depth"),
];

/// Codex reads `model_catalog_json` as an absolute path or as a file name in its config directory.
pub(crate) fn catalog_pointer(config_dir: &Path) -> String {
    let catalog = config_dir.join(CATALOG_FILENAME);
    let text = catalog.to_string_lossy();
    let unc = text.starts_with(r"\\") || text.starts_with("//");
    if unc || !catalog.is_absolute() {
        CATALOG_FILENAME.to_owned()
    } else {
        text.into_owned()
    }
}

fn is_managed_pointer(pointer: &str, config_dir: &Path) -> bool {
    let path = Path::new(pointer);
    path == Path::new(CATALOG_FILENAME) || path == config_dir.join(CATALOG_FILENAME)
}

/// Points Codex at Pica's catalog unless the user already configured a different catalog.
pub(crate) fn ensure_pointer(table: &mut Table, config_dir: &Path) {
    let foreign = table
        .get(MODEL_CATALOG_JSON)
        .and_then(Item::as_str)
        .is_some_and(|pointer| !is_managed_pointer(pointer, config_dir));
    if !foreign {
        table[MODEL_CATALOG_JSON] = value(catalog_pointer(config_dir));
    }
}

fn catalog_defaults(doc: &DocumentMut) -> (u64, &str, Option<&str>) {
    let context_window = doc
        .get("model_context_window")
        .and_then(Item::as_integer)
        .and_then(|window| u64::try_from(window).ok())
        .filter(|window| *window > 0)
        .unwrap_or(DEFAULT_CONTEXT_WINDOW);
    let default_level = doc
        .get("model_reasoning_effort")
        .and_then(Item::as_str)
        .filter(|level| REASONING_LEVELS.iter().any(|(name, _)| name == level))
        .unwrap_or("high");
    // Codex ignores model_verbosity unless the selected model opts in.
    let verbosity = doc.get("model_verbosity").and_then(Item::as_str);
    (context_window, default_level, verbosity)
}

/// A settings-only edit has no selected source. Keep the existing catalog's
/// slugs, order and other metadata rather than guessing which source to use.
pub(crate) fn option_catalog((config, original, updated): &Change) -> Result<Option<Change>> {
    let dir = config.parent().context("配置路径无效")?;
    let parse = |bytes: &[u8]| -> Result<DocumentMut> {
        std::str::from_utf8(bytes)?
            .parse()
            .map_err(|_| anyhow::anyhow!("无法解析 TOML"))
    };
    let doc = parse(updated)?;
    if !doc
        .get(MODEL_CATALOG_JSON)
        .and_then(Item::as_str)
        .is_some_and(|pointer| is_managed_pointer(pointer, dir))
    {
        return Ok(None);
    }
    let path = dir.join(CATALOG_FILENAME);
    let before = crate::read(&path)?;
    if before.is_empty() {
        return Ok(None);
    }
    let (window, level, verbosity) = catalog_defaults(&doc);
    let old = parse(original)?;
    let (old_window, old_level, old_verbosity) = catalog_defaults(&old);
    let after = if window != old_window || level != old_level || verbosity != old_verbosity {
        let mut catalog: Value = serde_json::from_slice(&before)?;
        let models = catalog
            .get_mut("models")
            .and_then(Value::as_array_mut)
            .context("Codex 模型目录格式错误")?;
        for entry in models {
            anyhow::ensure!(entry.is_object(), "Codex 模型目录格式错误");
            if window != old_window {
                entry["context_window"] = json!(window);
                entry["max_context_window"] = json!(window);
            }
            if level != old_level {
                entry["default_reasoning_level"] = json!(level);
            }
            if verbosity != old_verbosity {
                entry["support_verbosity"] = json!(verbosity.is_some());
            }
        }
        let mut after = serde_json::to_vec(&catalog)?;
        after.push(b'\n');
        after
    } else {
        before.clone()
    };
    Ok(Some((path, before, after)))
}

/// Builds the catalog update that keeps Codex's own model picker in sync with Pica.
pub(crate) fn catalog_change(
    agent: Agent,
    source: &Source,
    id: &str,
    config_path: &Path,
    config: &[u8],
) -> Result<Option<Change>> {
    if agent.model != "codex" {
        return Ok(None);
    }
    let config_dir = config_path.parent().context("配置路径无效")?;
    let text = std::str::from_utf8(config).context("Codex 配置不是 UTF-8")?;
    let doc = text
        .parse::<DocumentMut>()
        .map_err(|_| anyhow::anyhow!("无法解析 TOML"))?;
    let Some(pointer) = doc.get(MODEL_CATALOG_JSON).and_then(Item::as_str) else {
        return Ok(None);
    };
    if !is_managed_pointer(pointer, config_dir) {
        return Ok(None);
    }
    let (context_window, default_level, verbosity) = catalog_defaults(&doc);
    let supported: Vec<Value> = REASONING_LEVELS
        .iter()
        .map(|(effort, description)| json!({ "effort": effort, "description": description }))
        .collect();
    let common = json!({
        "base_instructions": BASE_INSTRUCTIONS,
        "default_reasoning_level": default_level,
        "supported_reasoning_levels": supported,
        "shell_type": "shell_command",
        "visibility": "list",
        "supported_in_api": true,
        "supports_reasoning_summaries": true,
        "default_reasoning_summary": "none",
        "support_verbosity": verbosity.is_some(),
        "truncation_policy": { "mode": "bytes", "limit": 10000 },
        "supports_parallel_tool_calls": false,
        "supports_image_detail_original": false,
        "context_window": context_window,
        "max_context_window": context_window,
        "effective_context_window_percent": 95,
        "experimental_supported_tools": [],
        "input_modalities": ["text", "image"],
        "supports_search_tool": false,
        "additional_speed_tiers": [],
        "service_tiers": [],
        "availability_nux": null,
        "upgrade": null
    });
    // Share the metadata during serialization: large gateways can have thousands of models.
    #[derive(Serialize)]
    struct Entry<'a> {
        slug: &'a str,
        display_name: &'a str,
        description: &'a str,
        priority: u64,
        #[serde(flatten)]
        metadata: &'a Value,
    }
    #[derive(Serialize)]
    struct Catalog<'a> {
        models: Vec<Entry<'a>>,
    }
    let models = source
        .selected_first(id)
        .enumerate()
        .map(|(index, (slug, name))| Entry {
            slug,
            display_name: name,
            description: name,
            priority: PRIORITY + index as u64,
            metadata: &common,
        })
        .collect();
    let mut after = serde_json::to_vec(&Catalog { models })?;
    after.push(b'\n');
    let path = config_dir.join(CATALOG_FILENAME);
    let before = crate::read(&path)?;
    Ok(Some((path, before, after)))
}
