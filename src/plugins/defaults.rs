use crate::{
    agents::{Agent, Change},
    apply::object,
    read,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::Path;
use toml_edit::{DocumentMut, value};

pub fn patch_env(original: &str, fields: &[(&str, &str)]) -> Result<String> {
    let mut output = String::new();
    for line in original.lines() {
        let trimmed = line.trim_start();
        let name = trimmed
            .strip_prefix("export ")
            .unwrap_or(trimmed)
            .split_once('=')
            .map(|pair| pair.0.trim());
        if !fields.iter().any(|(field, _)| Some(*field) == name) {
            output.push_str(line);
            output.push('\n');
        }
    }
    for (name, value) in fields {
        ensure!(!value.contains(['\'', '\n', '\r', '\0']), ".env 不支持此值");
        output.push_str(&format!("{name}='{value}'\n"));
    }
    Ok(output)
}
pub fn companion(
    agent: Agent,
    root: &Path,
    id: &str,
    source: &crate::Source,
) -> Result<Option<Change>> {
    let index = match agent.id {
        "gemini" => 0,
        "pi" | "mu" | "omo" | "feynman" | "omp" | "copilot" | "codebuddy" => 2,
        "primeagent" | "stepcode" | "snow" => 1,
        "cline" => 2,
        _ => return Ok(None),
    };
    let path = agent.path(root, index)?;
    let original = read(&path)?;
    let updated = if agent.id == "omp" {
        let mut doc: Value = if original.is_empty() {
            json!({})
        } else {
            serde_yaml::from_slice(&original).map_err(|_| anyhow::anyhow!("OMP YAML 格式错误"))?
        };
        object(&mut doc, "modelRoles")?["default"] = json!(format!("pica/{id}"));
        serde_yaml::to_string(&doc)?.into_bytes()
    } else if agent.id == "stepcode" {
        let mut doc = std::str::from_utf8(&original)?
            .parse::<DocumentMut>()
            .map_err(|_| anyhow::anyhow!("StepCode TOML 格式错误"))?;
        doc["defaultProvider"] = value("pica");
        doc["defaultModel"] = value(id);
        doc.to_string().into_bytes()
    } else {
        let mut doc: Value = if original.is_empty() {
            json!({})
        } else {
            serde_json::from_slice(&original)?
        };
        ensure!(doc.is_object(), "settings.json 不是对象");
        let reference = format!("pica/{id}");
        match agent.id {
            "snow" => doc["activeProfile"] = json!("pica"),
            "cline" => {
                let entry = object(object(&mut doc, "providers")?, "openai-compatible")?;
                let provider = object(entry, "provider")?;
                let base = agent.model_endpoint(source)?;
                ensure!(
                    provider.get("baseUrl").is_none() || provider["baseUrl"] == base,
                    "Cline 模型目录已关联其他接口"
                );
                provider["name"] = json!("Pica");
                provider["baseUrl"] = json!(base);
                provider["defaultModelId"] = json!(id);
                // Cline shares this provider with user-defined entries; only upsert.
                let models = object(entry, "models")?;
                for (slug, name) in source.catalog() {
                    let model = object(models, slug)?;
                    model["id"] = json!(slug);
                    if model.get("name").is_none() || model["name"] == slug {
                        model["name"] = json!(name);
                    }
                    if model.get("capabilities").is_none() {
                        model["capabilities"] = json!(["streaming", "tools"]);
                    }
                }
            }
            "gemini" => {
                object(object(&mut doc, "security")?, "auth")?["selectedType"] =
                    json!("gemini-api-key");
                object(&mut doc, "model")?["name"] = json!(id);
            }
            "copilot" => doc["model"] = json!(reference),
            "codebuddy" => doc["model"] = json!(format!("custom-local:{id}")),
            _ => {
                doc["defaultProvider"] = json!("pica");
                doc["defaultModel"] = json!(id);
                let settings = doc.as_object_mut().context("settings.json 不是对象")?;
                // Older releases inserted null when the list was absent.
                if settings.get("enabledModels").is_some_and(Value::is_null) {
                    settings.remove("enabledModels");
                }
                if let Some(enabled) = settings
                    .get_mut("enabledModels")
                    .and_then(Value::as_array_mut)
                    && !enabled.is_empty()
                    && !enabled.iter().any(|entry| entry == &reference)
                {
                    enabled.push(json!(reference))
                }
            }
        }
        serde_json::to_vec_pretty(&doc)?
    };
    Ok(Some((path, original, updated)))
}
