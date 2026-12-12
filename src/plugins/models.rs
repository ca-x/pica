use crate::apply::object;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

fn append(list: &mut Value, entry: Value) -> Result<()> {
    let items = list.as_array_mut().context("已有的模型列表不是数组")?;
    if let Some(item) = items.iter_mut().find(|item| item["id"] == entry["id"]) {
        ensure!(
            entry.get("vendor").is_none() || item["vendor"] == "pica",
            "已保留同名本地模型"
        );
        item.as_object_mut()
            .context("模型不是对象")?
            .extend(entry.as_object().context("无效模型")?.clone());
    } else {
        items.push(entry)
    }
    Ok(())
}
fn list<'doc>(doc: &'doc mut Value, key: &str) -> &'doc mut Value {
    if doc.get(key).is_none() {
        doc[key] = json!([])
    }
    &mut doc[key]
}
pub fn merge(
    doc: &mut Value,
    adapter: &str,
    base: &str,
    key: &str,
    id: &str,
    protocol: &str,
) -> Result<()> {
    let reference = format!("pica/{id}");
    match adapter {
        "openpencil" => {
            if doc.get("version").is_none() {
                doc["version"] = json!(1)
            }
            let agents = list(doc, "builtin_agents")
                .as_array_mut()
                .context("builtin_agents 不是数组")?;
            if !agents.iter().any(|agent| agent["id"] == "pica") {
                agents.push(
                    json!({"id":"pica","preset":"custom","display_name":"Pica","enabled":true}),
                );
            }
            let agent = agents
                .iter_mut()
                .find(|agent| agent["id"] == "pica")
                .context("找不到 Pica")?;
            if agent["base_url"] != base {
                agent["models"] = json!([])
            }
            agent["kind"] = json!("openai-compat");
            agent["api_key"] = json!(key);
            agent["base_url"] = json!(base);
            agent["model"] = json!(id);
            let models = list(agent, "models")
                .as_array_mut()
                .context("models 不是数组")?;
            if !models.iter().any(|model| model == id) {
                models.push(json!(id))
            }
        }
        "miniq" => {
            let provider = object(doc, "provider")?;
            provider["baseUrl"] = json!(base);
            provider["apiKey"] = json!(key);
            provider["model"] = json!(id);
            provider["apiProtocol"] = json!("chat_completions");
        }
        "ocr" => {
            let provider = object(object(doc, "custom_providers")?, "pica")?;
            provider["protocol"] = json!("openai");
            provider["url"] = json!(base);
            provider["api_key"] = json!(key);
            provider["model"] = json!(id);
            doc["provider"] = json!("pica");
            doc["model"] = json!(id);
        }
        "nextai" => {
            doc["provider"] = json!("OpenAI");
            doc["apiURL"] = json!(base);
            doc["apiURLPath"] = json!("/chat/completions");
            doc["apiKeys"] = json!(key);
            doc["apiModel"] = json!(id);
        }
        "paimon" | "bub" => {
            let name = if adapter == "bub" { "pica" } else { "litellm" };
            let provider = object(object(doc, "providers")?, name)?;
            if adapter == "bub" {
                provider["type"] = json!("magpie")
            }
            provider["api_base"] = json!(base);
            provider["api_key"] = json!(key);
            doc["model"] = json!(format!("{name}:{id}"));
        }
        "morph" => {
            let llm = object(doc, "llm")?;
            llm["inference_provider"] = json!("openai_response_compatible");
            llm["endpoint"] = json!(base);
            llm["api_key"] = json!(key);
            llm["model"] = json!(id);
        }
        "zcode" => {
            if doc.get("schemaVersion").is_none() {
                doc["schemaVersion"] = json!(1)
            }
            ensure!(doc["schemaVersion"] == 1, "不支持此版本的 ZCode 配置");
            let config = object(doc, "config")?;
            let providers = list(object(config, "providerConfigRules")?, "providerRules")
                .as_array_mut()
                .context("providerRules 不是数组")?;
            if !providers.iter().any(|rule| rule["providerId"] == "pica") {
                providers.push(json!({"providerId":"pica","providerName":"Pica","enabled":true,"config":{"group":"standard-personal"}}));
            }
            let provider = providers
                .iter_mut()
                .find(|rule| rule["providerId"] == "pica")
                .context("ZCode provider 不存在")?;
            let rule = object(provider, "config")?;
            rule["access"] = json!({"type":"api-key","apiKey":key});
            rule["api"] = json!({"type":"anthropic-messages","baseUrl":base});
            for field in ["personalModelIds", "modelOrder"] {
                let ids = list(rule, field)
                    .as_array_mut()
                    .context("模型顺序不是数组")?;
                if !ids.iter().any(|item| item == id) {
                    ids.push(json!(id))
                }
            }
            let rules = object(config, "modelConfigRules")?;
            let manual = list(rules, "manualProviderModelRules")
                .as_array()
                .context("无效的手动模型规则")?
                .iter()
                .any(|rule| rule["providerId"] == "pica" && rule["modelId"] == id);
            let models = list(rules, "providerModelRules")
                .as_array_mut()
                .context("无效的模型规则")?;
            if !manual
                && !models
                    .iter()
                    .any(|rule| rule["providerId"] == "pica" && rule["modelId"] == id)
            {
                models.push(json!({"providerId":"pica","modelId":id,"config":{"properties":{"contextWindow":128000},"optionSpecs":{"maxOutputTokens":{"max":8192}}}}))
            }
        }
        "mcode" => {
            let flat = if protocol == "magpie" {
                id.replace('/', "~")
            } else {
                id.to_owned()
            };
            let provider = object(object(doc, "custom_provider")?, "pica")?;
            provider["name"] = json!("Pica");
            provider["kind"] = json!("custom");
            provider["enabled"] = json!(true);
            provider["api"] = json!("anthropic-messages");
            let options = object(provider, "options")?;
            options["apiKey"] = json!(key);
            options["baseURL"] = json!(base);
            options["authMode"] = json!("api-key");
            object(object(provider, "models")?, &flat)?["name"] = json!(id);
            doc["defaultModel"] = json!(format!("custom_provider:pica/{flat}"));
        }
        "mothx" | "omp" => {
            let provider = object(object(doc, "providers")?, "pica")?;
            if provider["baseUrl"] != base {
                provider["models"] = json!([])
            }
            provider["baseUrl"] = json!(base);
            provider["apiKey"] = json!(key);
            append(
                list(provider, "models"),
                json!({"id":id,"name":id,"contextWindow":128000,"maxTokens":8192}),
            )?;
            if adapter == "mothx" {
                provider["api"] = json!("openai-chat");
                provider["thinkingFormat"] = json!("openai");
                doc["defaultProvider"] = json!("pica");
                doc["defaultModel"] = json!(id);
            } else {
                provider["api"] = json!("openai-completions");
                provider["auth"] = json!("apiKey");
            }
        }
        "jetbrains" => {
            doc["pica-provider-config"] = json!({"groupName":"pica","apiType":"chatCompletions"});
            doc["pica-api-key"] = json!(key);
            let models = object(doc, "pica-models-config")?;
            let url = format!("{base}/chat/completions");
            ensure!(
                models.as_object().is_some_and(|entries| entries
                    .values()
                    .all(|entry| entry["deploymentUrl"] == url)),
                "已有其他地址的 JetBrains 模型，请手动编辑，避免跨来源使用密钥"
            );
            models[id] = json!({"deploymentUrl":url,"isRegistered":true,"isCustomModel":true,"modelCapabilities":{"name":id,"maxInputTokens":128000,"maxOutputTokens":8192,"toolCalling":true}});
        }
        "qoder" => {
            let provider = object(object(doc, "providers")?, "pica")?;
            if provider["baseUrl"] != base {
                provider["models"] = json!([])
            }
            provider["displayName"] = json!("Pica");
            provider["protocol"] = json!("openai");
            provider["baseUrl"] = json!(base);
            provider["apiKey"] = json!(key);
            provider["model"] = json!(id);
            let models = list(provider, "models")
                .as_array_mut()
                .context("models 不是数组")?;
            if !models.iter().any(|entry| entry["model"] == id) {
                models.push(json!({"model":id,"displayName":id,"capabilities":{"tools":true}}))
            }
            object(doc, "model")?["name"] = json!(reference);
        }
        "copilot" => {
            let providers = list(doc, "providers")
                .as_array_mut()
                .context("providers 不是数组")?;
            let provider = json!({"name":"pica","type":"openai","baseUrl":base,"apiKey":key});
            if let Some(current) = providers.iter_mut().find(|entry| entry["name"] == "pica") {
                current["baseUrl"] = json!(base);
                current["apiKey"] = json!(key);
                current["type"] = json!("openai");
            } else {
                providers.push(provider)
            }
            let models = list(doc, "models")
                .as_array_mut()
                .context("models 不是数组")?;
            if !models
                .iter()
                .any(|entry| entry["provider"] == "pica" && entry["id"] == id)
            {
                models.push(json!({"provider":"pica","id":id,"name":id}));
            }
        }
        "nanobot" => {
            let provider = object(object(doc, "providers")?, "pica")?;
            provider["apiBase"] = json!(base);
            provider["apiKey"] = json!(key);
            let defaults = object(object(doc, "agents")?, "defaults")?;
            for field in ["modelPreset", "model_preset"] {
                if defaults.get(field).is_some() {
                    defaults[field] = json!("")
                }
            }
            defaults["provider"] = json!("pica");
            defaults["model"] = json!(reference);
        }
        "hermes" | "crush" => {
            let provider = object(object(doc, "providers")?, "pica")?;
            if provider["base_url"] != base {
                provider["models"] = json!([])
            }
            provider["name"] = json!("pica");
            provider["base_url"] = json!(base);
            provider["api_key"] = json!(key);
            if adapter == "hermes" {
                provider["api_mode"] = json!(if protocol == "anthropic" {
                    "anthropic_messages"
                } else {
                    "chat_completions"
                });
                let models = list(provider, "models")
                    .as_array_mut()
                    .context("models 不是数组")?;
                if !models.iter().any(|entry| entry == id) {
                    models.push(json!(id))
                }
                if doc["model"].is_string() {
                    doc["model"] = json!({})
                }
                let model = object(doc, "model")?;
                model["provider"] = json!("pica");
                model["default"] = json!(id);
            } else {
                provider["type"] = json!("openai");
                append(
                    list(provider, "models"),
                    json!({"id":id,"name":id,"context_window":128000,"default_max_tokens":8192}),
                )?;
                let model = object(object(doc, "models")?, "large")?;
                model["provider"] = json!("pica");
                model["model"] = json!(id);
            }
        }
        "buddy" => {
            let models = if doc.is_array() {
                doc
            } else {
                list(doc, "models")
            };
            append(
                models,
                json!({"id":id,"name":id,"vendor":"pica","apiKey":key,"url":format!("{base}/chat/completions"),"supportsToolCall":true}),
            )?;
        }
        "droid" => {
            let provider = match protocol {
                "anthropic" => "anthropic",
                "openai" => "openai",
                _ => "generic-chat-completion-api",
            };
            let selected = format!("custom:{reference}");
            append(
                list(doc, "customModels"),
                json!({"id":selected,"model":id,"displayName":id,"baseUrl":base,"apiKey":key,"provider":provider}),
            )?;
            object(doc, "sessionDefaultSettings")?["model"] = json!(selected);
        }
        "qwen" | "openclaw" | "pi" => {
            let parent = if adapter == "openclaw" {
                object(doc, "models")?
            } else {
                &mut *doc
            };
            let provider = object(object(parent, "providers")?, "pica")?;
            if provider["baseUrl"] != base {
                provider["models"] = json!([])
            }
            provider["baseUrl"] = json!(base);
            provider["apiKey"] = json!(key);
            if adapter == "qwen" {
                provider["model"] = json!(id);
                append(list(provider, "models"), json!({"id":id,"displayName":id}))?;
                object(doc, "model")?["name"] = json!(reference);
            } else {
                provider["api"] = json!(if protocol == "anthropic" {
                    "anthropic-messages"
                } else {
                    "openai-completions"
                });
                append(list(provider, "models"), json!({"id":id,"name":id}))?;
                if adapter == "openclaw" {
                    let defaults = object(object(doc, "agents")?, "defaults")?;
                    if defaults["model"].is_string() {
                        defaults["model"] = json!({})
                    }
                    object(defaults, "model")?["primary"] = json!(reference);
                    if defaults.get("models").is_some() {
                        object(object(defaults, "models")?, &reference)?;
                    }
                }
            }
        }
        _ => anyhow::bail!("未适配模型配置"),
    }
    Ok(())
}
