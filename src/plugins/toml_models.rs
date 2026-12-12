use anyhow::{Context, Result};
use toml_edit::{DocumentMut, Item, Table, value};

fn section<'doc>(parent: &'doc mut Table, name: &str) -> Result<&'doc mut Table> {
    parent
        .entry(name)
        .or_insert(Item::Table(Table::new()))
        .as_table_mut()
        .context("配置表格式不兼容")
}

pub fn merge(
    doc: &mut DocumentMut,
    adapter: &str,
    id: &str,
    base: &str,
    key: &str,
    protocol: &str,
) -> Result<()> {
    let reference = format!("pica/{id}");
    let root = doc.as_table_mut();
    match adapter {
        "jcode" => {
            let provider = section(section(root, "providers")?, "pica")?;
            provider["type"] = value("openai-compatible");
            provider["base_url"] = value(base);
            provider["api_key"] = value(key);
            let models = provider
                .entry("models")
                .or_insert(Item::ArrayOfTables(toml_edit::ArrayOfTables::new()))
                .as_array_of_tables_mut()
                .context("JCode models 不是表数组")?;
            if !models
                .iter()
                .any(|model| model.get("id").and_then(Item::as_str) == Some(id))
            {
                let mut entry = Table::new();
                entry["id"] = value(id);
                entry["context_window"] = value(128000);
                models.push(entry);
            }
            let defaults = section(root, "provider")?;
            defaults["default_provider"] = value("pica");
            defaults["default_model"] = value(id);
        }
        "atomcode" => {
            let account = section(section(root, "provider_accounts")?, "pica")?;
            account["provider"] = value("openai-compatible");
            account["base_url"] = value(base);
            account["api_key"] = value(key);
            let model = section(section(root, "models")?, &reference)?;
            model["account"] = value("pica");
            model["model"] = value(id);
            model.entry("context_window").or_insert(value(128000));
            root["default_provider"] = value(&reference);
            root["default_model"] = value(reference);
        }
        "kimi" => {
            let provider = section(section(root, "providers")?, "pica")?;
            provider["type"] = value("kimi");
            provider["base_url"] = value(base);
            provider["api_key"] = value(key);
            let model = section(section(root, "models")?, &reference)?;
            model["provider"] = value("pica");
            model["model"] = value(id);
            model.entry("max_context_size").or_insert(value(128000));
            root["default_model"] = value(reference);
        }
        "grok" => {
            let model = section(section(root, "model")?, &reference)?;
            model["name"] = value(id);
            model["model"] = value(id);
            model["base_url"] = value(base);
            model["api_key"] = value(key);
            model["api_backend"] = value(match protocol {
                "anthropic" => "messages",
                "openai" => "responses",
                _ => "chat_completions",
            });
            section(root, "models")?["default"] = value(reference);
            section(root, "features")?["campaigns"] = value(false);
        }
        "codex" => {
            root["model"] = value(id);
            root["model_provider"] = value("pica");
            let provider = section(section(root, "model_providers")?, "pica")?;
            provider["name"] = value("Pica");
            provider["wire_api"] = value("responses");
            provider["base_url"] = value(base);
            provider["experimental_bearer_token"] = value(key);
        }
        _ => anyhow::bail!("未适配 TOML 模型配置"),
    }
    Ok(())
}
