use crate::{
    agents::{Agent, Change},
    apply::object,
    read,
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::path::Path;
use toml_edit::{DocumentMut, value};

pub fn gemini_env(original: &str, base: &str, key: &str) -> Result<String> {
    ensure!(
        !base.contains(['\'', '\n', '\r']) && !key.contains(['\'', '\n', '\r']),
        "Gemini .env 不支持此地址或密钥"
    );
    let mut output = String::new();
    for line in original.lines() {
        let trimmed = line.trim_start();
        let name = trimmed
            .strip_prefix("export ")
            .unwrap_or(trimmed)
            .split_once('=')
            .map(|pair| pair.0.trim());
        if !matches!(name, Some("GOOGLE_GEMINI_BASE_URL" | "GEMINI_API_KEY")) {
            output.push_str(line);
            output.push('\n');
        }
    }
    output.push_str(&format!(
        "GOOGLE_GEMINI_BASE_URL='{base}'\nGEMINI_API_KEY='{key}'\n"
    ));
    Ok(output)
}
pub fn companion(agent: Agent, root: &Path, id: &str) -> Result<Option<Change>> {
    let index = match agent.id {
        "gemini" => 0,
        "pi" | "mu" | "omo" | "feynman" | "omp" | "copilot" | "codebuddy" => 2,
        "primeagent" | "stepcode" => 1,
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
                if let Some(enabled) = doc["enabledModels"].as_array_mut()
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
