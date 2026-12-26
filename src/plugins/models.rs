use crate::{
    Source,
    agents::{Agent, ModelAction},
    apply::object,
};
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
pub(super) fn pi_api(protocol: &str) -> &'static str {
    match protocol {
        "anthropic" => "anthropic-messages",
        "openai" => "openai-responses",
        "gemini" => "google-generative-ai",
        _ => "openai-completions",
    }
}

fn model_list(provider: &mut Value) -> Result<&mut Vec<Value>> {
    list(provider, "models")
        .as_array_mut()
        .context("models 不是数组")
}

// Reconcile only the Pica-owned list. Keep per-model tuning on matching IDs and
// index once rather than scanning the growing list for every catalog entry.
fn sync_models<'a>(
    items: &mut Vec<Value>,
    catalog: impl Iterator<Item = (&'a str, &'a str)>,
    id_key: &str,
    name_key: &str,
    defaults: Value,
) -> Result<()> {
    let mut previous = std::collections::HashMap::with_capacity(items.len());
    for row in items.drain(..) {
        let id = row[id_key].as_str().context("模型缺少 ID")?.to_owned();
        previous.insert(id, row);
    }
    for (id, name) in catalog {
        let mut row = previous.remove(id).unwrap_or_else(|| {
            let mut row = defaults.clone();
            row[id_key] = json!(id);
            row
        });
        if row.get(name_key).is_none() || row[name_key] == id {
            row[name_key] = json!(name);
        }
        items.push(row);
    }
    Ok(())
}

pub fn merge(doc: &mut Value, agent: Agent, base: &str, source: &Source, id: &str) -> Result<()> {
    let adapter = agent.model;
    let key = &source.key;
    let protocol = source.kind.as_str();
    let reference = format!("pica/{id}");
    match adapter {
        "claude-desktop" => {
            doc["inferenceGatewayApiKey"] = json!(key);
            doc["inferenceGatewayAuthScheme"] = json!("bearer");
            doc["inferenceGatewayBaseUrl"] = json!(base);
            doc["inferenceProvider"] = json!("gateway");
            // Desktop limits inferenceModels to 200 and uses Claude route IDs for its menu.
            doc["inferenceModels"] = source
                .selected_first(id)
                .map(|(slug, _)| slug)
                .filter(|slug| {
                    *slug == id
                        || slug.starts_with("claude-")
                        || slug.starts_with("anthropic/claude-")
                })
                .take(200)
                .map(Value::from)
                .collect();
        }
        "cc-haha" => {
            if doc.get("schemaVersion").is_none() {
                doc["schemaVersion"] = json!(11);
            }
            ensure!(doc["schemaVersion"] == 11, "不支持的 CC Haha 配置版本");
            doc["activeId"] = json!("pica");
            let order = list(doc, "providerOrder")
                .as_array_mut()
                .context("providerOrder 不是数组")?;
            if !order.iter().any(|entry| entry == "pica") {
                order.push(json!("pica"));
            }
            let providers = list(doc, "providers");
            append(
                providers,
                json!({"id":"pica","name":"Pica","apiFormat":"anthropic","runtimeKind":"anthropic_compatible","baseUrl":base,"apiKey":key}),
            )?;
            let entry = providers
                .as_array_mut()
                .and_then(|entries| entries.iter_mut().find(|entry| entry["id"] == "pica"))
                .context("找不到 Pica")?;
            let models = object(entry, "models")?;
            for tier in ["haiku", "sonnet", "opus"] {
                if models[tier].is_null() || models[tier] == models["main"] {
                    models[tier] = json!(id);
                }
            }
            models["main"] = json!(id);
        }
        "agy" => {
            let url = base;
            let google =
                reqwest::Url::parse(url)?.host_str() == Some("generativelanguage.googleapis.com");
            let genai = protocol != "chat";
            let mut gateway = json!({"enabled":true,"url":url,"apiKey":if google && genai {""} else {key},"wireProtocol":if genai {"genai"} else {"openai"}});
            if genai {
                gateway["customHeaders"] = json!({"x-goog-api-key":key});
            }
            let reset = doc["gateway"]["url"] != url
                || doc["gateway"]["wireProtocol"] != gateway["wireProtocol"];
            doc["gateway"] = gateway;
            let models = object(doc, "models")?;
            models["defaultModelId"] = json!(id);
            if reset {
                models["list"] = json!([]);
            }
            let entries = list(models, "list")
                .as_array_mut()
                .context("models.list 不是数组")?;
            // agy 1.6.4 lists only the first 32 entries, even with defaultModelId set.
            sync_models(
                entries,
                source.selected_first(id),
                "modelId",
                "displayName",
                json!({}),
            )?;
        }
        "zoo-code" => {
            let profiles = object(doc, "providerProfiles")?;
            profiles["currentApiConfigName"] = json!("Pica");
            let entry = object(object(profiles, "apiConfigs")?, "Pica")?;
            entry["id"] = json!("pica");
            entry["apiProvider"] = json!("openai");
            entry["openAiBaseUrl"] = json!(base);
            entry["openAiApiKey"] = json!(key);
            entry["openAiModelId"] = json!(id);
        }
        "tuanjie" => {
            append(
                list(doc, "customModelProviders"),
                json!({"id":"pica","name":"Pica","baseUrl":base,"apiKey":key,"authType":"openai"}),
            )?;
            let models = list(doc, "customModels");
            models
                .as_array_mut()
                .context("customModels 不是数组")?
                .retain(|item| item["providerId"] != "pica" || item["id"] == "pica");
            let wire = if protocol == "openai" {
                "responses"
            } else {
                "chat"
            };
            append(
                models,
                json!({"id":"pica","model":id,"providerId":"pica","displayName":id,"roles":["model"],"wireApi":wire}),
            )?;
        }
        "liveagent" => {
            let provider = object(object(doc, "providers")?, "pica")?;
            if provider["baseUrl"] != base {
                provider["models"] = json!([]);
                provider["modelOrder"] = json!([]);
            }
            provider["name"] = json!("Pica");
            provider["type"] = json!("codex");
            provider["api"] = json!("openai-completions");
            provider["requestFormat"] = json!("openai-completions");
            provider["baseUrl"] = json!(base);
            provider["apiKey"] = json!(key);
            append(
                list(provider, "models"),
                json!({"id":id,"displayName":id,"input":["text"]}),
            )?;
            let order = list(provider, "modelOrder")
                .as_array_mut()
                .context("modelOrder 不是数组")?;
            if !order.iter().any(|entry| entry == id) {
                order.push(json!(id));
            }
        }
        "raycast" => {
            let providers = list(doc, "providers");
            let items = providers.as_array_mut().context("providers 不是数组")?;
            if !items.iter().any(|entry| entry["id"] == "pica") {
                items.push(json!({"id":"pica","name":"Pica"}));
            }
            let entry = items
                .iter_mut()
                .find(|entry| entry["id"] == "pica")
                .context("找不到 Pica")?;
            if entry["base_url"] != base {
                entry["models"] = json!([]);
            }
            entry["base_url"] = json!(base);
            object(entry, "api_keys")?["pica"] = json!(key);
            append(list(entry, "models"), json!({"id":id,"name":id}))?;
        }
        "snow" => {
            let settings = object(doc, "snowcfg")?;
            settings["baseUrl"] = json!(base);
            settings["apiKey"] = json!(key);
            settings["requestMethod"] = json!("chat");
            settings["baseUrlMode"] = json!("base");
            settings["advancedModel"] = json!(id);
            if !settings["basicModel"].is_string() {
                settings["basicModel"] = json!(id);
            }
        }
        "cline" => {
            if doc.get("version").is_none() {
                doc["version"] = json!(1);
            }
            object(doc, "modes")?;
            doc["lastUsedProvider"] = json!("openai-compatible");
            let entry = object(object(doc, "providers")?, "openai-compatible")?;
            entry["tokenSource"] = json!("manual");
            let settings = object(entry, "settings")?;
            ensure!(
                settings.get("baseUrl").is_none() || settings["baseUrl"] == base,
                "Cline 已配置其他兼容接口，请先手动检查"
            );
            settings["provider"] = json!("openai-compatible");
            settings["model"] = json!(id);
            settings["baseUrl"] = json!(base);
            settings["apiKey"] = json!(key);
        }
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
            let changed = rule["api"]["type"].as_str() != Some("anthropic-messages")
                || rule["api"]["baseUrl"].as_str() != Some(base);
            rule["access"] = json!({"type":"api-key","apiKey":key});
            rule["api"] = json!({"type":"anthropic-messages","baseUrl":base});
            for field in ["personalModelIds", "modelOrder"] {
                let ids = list(rule, field)
                    .as_array_mut()
                    .context("模型顺序不是数组")?;
                if changed {
                    ids.clear();
                }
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
            if changed {
                models.retain(|rule| rule["providerId"] != "pica");
            }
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
            if provider["options"]["baseURL"].as_str() != Some(base) {
                provider["models"] = json!({});
            }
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
            sync_models(
                model_list(provider)?,
                source.catalog(),
                "id",
                "name",
                json!({"contextWindow":128000,"maxTokens":8192}),
            )?;
            if adapter == "mothx" {
                provider["api"] = json!("openai-chat");
                provider["thinkingFormat"] = json!("openai");
                doc["defaultProvider"] = json!("pica");
                doc["defaultModel"] = json!(id);
            } else {
                provider["api"] = json!(pi_api(protocol));
                provider["auth"] = json!("apiKey");
            }
        }
        "jetbrains" => {
            doc["pica-provider-config"] = json!({"groupName":"pica","apiType":"chatCompletions"});
            doc["pica-api-key"] = json!(key);
            let url = format!("{base}/chat/completions");
            let models = object(doc, "pica-models-config")?;
            let entries = models
                .as_object_mut()
                .context("pica-models-config 不是对象")?;
            entries.retain(|_, entry| entry["deploymentUrl"].as_str() == Some(url.as_str()));
            entries.insert(
                id.to_owned(),
                json!({"deploymentUrl":url,"isRegistered":true,"isCustomModel":true,"modelCapabilities":{"name":id,"maxInputTokens":128000,"maxOutputTokens":8192,"toolCalling":true}}),
            );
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
            sync_models(
                model_list(provider)?,
                source.catalog(),
                "model",
                "displayName",
                json!({"capabilities":{"tools":true}}),
            )?;
            object(doc, "model")?["name"] = json!(reference);
        }
        "copilot" => {
            let providers = list(doc, "providers")
                .as_array_mut()
                .context("providers 不是数组")?;
            let mut provider = json!({"name":"pica","type":"openai","baseUrl":base,"apiKey":key});
            if protocol == "anthropic" {
                provider["type"] = json!("anthropic");
            } else {
                provider["wireApi"] = json!(if protocol == "openai" {
                    "responses"
                } else {
                    "completions"
                });
            }
            let mut reset = false;
            if let Some(current) = providers.iter_mut().find(|entry| entry["name"] == "pica") {
                reset = current["baseUrl"] != base
                    || current["type"] != provider["type"]
                    || current["wireApi"] != provider["wireApi"];
                *current = provider;
            } else {
                providers.push(provider)
            }
            let models = model_list(doc)?;
            let mut managed = Vec::new();
            models.retain_mut(|entry| {
                if entry["provider"] != "pica" {
                    return true;
                }
                if !reset {
                    managed.push(entry.take());
                }
                false
            });
            sync_models(
                &mut managed,
                source.catalog(),
                "id",
                "name",
                json!({"provider":"pica"}),
            )?;
            models.append(&mut managed);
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
                provider["api_mode"] = json!(match protocol {
                    "anthropic" => "anthropic_messages",
                    "openai" => "codex_responses",
                    _ => "chat_completions",
                });
                // Hermes uses an ID-keyed YAML map. Migrate the previous Pica string list.
                if provider["models"].is_array() {
                    provider["models"] = json!({});
                }
                source.sync_model_map(provider, false)?;
                if doc["model"].is_string() {
                    doc["model"] = json!({})
                }
                let model = object(doc, "model")?;
                model["provider"] = json!("pica");
                model["default"] = json!(id);
            } else {
                provider["type"] = json!("openai");
                sync_models(
                    model_list(provider)?,
                    source.catalog(),
                    "id",
                    "name",
                    json!({"context_window":128000,"default_max_tokens":8192}),
                )?;
                let model = object(object(doc, "models")?, "large")?;
                model["provider"] = json!("pica");
                model["model"] = json!(id);
            }
        }
        "buddy" => {
            let models = if doc.is_array() {
                &mut *doc
            } else {
                list(doc, "models")
            };
            let url = format!("{base}/chat/completions");
            let mut removed = std::collections::HashSet::new();
            {
                let items = models.as_array_mut().context("已有的模型列表不是数组")?;
                if items.iter().any(|item| {
                    item["vendor"] == "pica" && item["url"].as_str() != Some(url.as_str())
                }) {
                    items.retain(|item| {
                        if item["vendor"] != "pica" {
                            return true;
                        }
                        if let Some(old) = item["id"].as_str() {
                            removed.insert(old.to_owned());
                        }
                        false
                    });
                }
            }
            append(
                models,
                json!({"id":id,"name":id,"vendor":"pica","apiKey":key,"url":url,"supportsToolCall":true}),
            )?;
            // An absent or empty list means unrestricted. Never turn it into a filter.
            if let Some(allowed) = doc.get_mut("availableModels").and_then(Value::as_array_mut)
                && !allowed.is_empty()
            {
                allowed.retain(|value| {
                    value
                        .as_str()
                        .is_none_or(|old| old == id || !removed.contains(old))
                });
                if !allowed.iter().any(|value| value == id) {
                    allowed.push(json!(id));
                }
            }
        }
        "droid" => {
            let provider = match protocol {
                "anthropic" => "anthropic",
                "openai" => "openai",
                _ => "generic-chat-completion-api",
            };
            let selected = format!("custom:{reference}");
            let models = list(doc, "customModels");
            {
                let items = models.as_array_mut().context("customModels 不是数组")?;
                if items.iter().any(|item| {
                    item["id"]
                        .as_str()
                        .is_some_and(|id| id.starts_with("custom:pica/"))
                        && (item["baseUrl"].as_str() != Some(base)
                            || item["provider"].as_str() != Some(provider))
                }) {
                    items.retain(|item| {
                        !item["id"]
                            .as_str()
                            .is_some_and(|id| id.starts_with("custom:pica/"))
                    });
                }
            }
            append(
                models,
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
                sync_models(
                    model_list(provider)?,
                    source.catalog(),
                    "id",
                    "displayName",
                    json!({}),
                )?;
                object(doc, "model")?["name"] = json!(reference);
            } else {
                provider["api"] = json!(pi_api(protocol));
                if agent.model_action() == ModelAction::Switch {
                    sync_models(
                        model_list(provider)?,
                        source.catalog(),
                        "id",
                        "name",
                        json!({}),
                    )?;
                } else {
                    append(list(provider, "models"), json!({"id":id,"name":id}))?;
                }
                if adapter == "openclaw" {
                    let defaults = object(object(doc, "agents")?, "defaults")?;
                    if defaults["model"].is_string() {
                        defaults["model"] = json!({})
                    }
                    object(defaults, "model")?["primary"] = json!(reference);
                    // An empty map does not restrict the picker. Do not turn it into a single-model list.
                    if let Some(allowed) = defaults.get_mut("models")
                        && !allowed.as_object().context("models 不是对象")?.is_empty()
                    {
                        object(allowed, &reference)?;
                    }
                }
            }
        }
        _ => anyhow::bail!("未适配模型配置"),
    }
    Ok(())
}
