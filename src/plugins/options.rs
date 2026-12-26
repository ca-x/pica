use crate::{
    agents::{Agent, Change, OptionsEdit},
    apply::object,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::Path;
use toml_edit::{DocumentMut, Item, Table, value};

#[derive(Clone, Copy)]
pub struct OptionField {
    pub id: &'static str,
    pub choices: &'static [&'static str],
    key: &'static str,
}

const fn field(
    id: &'static str,
    key: &'static str,
    choices: &'static [&'static str],
) -> OptionField {
    OptionField { id, key, choices }
}
const LEVELS: &[&str] = &["low", "medium", "high", "xhigh", "max"];
impl OptionField {
    pub fn numeric(self) -> bool {
        matches!(
            self.id,
            "context"
                | "compact"
                | "max_threads"
                | "context_tokens"
                | "concurrency"
                | "timeout_seconds"
                | "session_turns"
                | "output_tokens"
                | "tool_iterations"
        )
    }
}
const REASONING: &[&str] = &["none", "minimal", "low", "medium", "high", "xhigh", "max"];
const CODEX_EFFORTS: &[&str] = &[
    "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
];
const THINKING: &[&str] = &["off", "minimal", "low", "medium", "high", "xhigh", "max"];
const CODEX: &[OptionField] = &[
    field("effort", "model_reasoning_effort", CODEX_EFFORTS),
    field("context", "model_context_window", &[]),
    field("compact", "model_auto_compact_token_limit", &[]),
    field("review_model", "review_model", &[]),
    field("verbosity", "model_verbosity", &["low", "medium", "high"]),
    field(
        "approval",
        "approval_policy",
        &["untrusted", "on-request", "never"],
    ),
    field(
        "sandbox",
        "sandbox_mode",
        &["read-only", "workspace-write", "danger-full-access"],
    ),
    field("subagent", "agents.default_subagent_model", &[]),
    field(
        "subagent_effort",
        "agents.default_subagent_reasoning_effort",
        CODEX_EFFORTS,
    ),
    field("max_threads", "agents.max_threads", &[]),
    field("extract_model", "memories.extract_model", &[]),
    field("consolidation_model", "memories.consolidation_model", &[]),
];
const CLAUDE: &[OptionField] = &[
    field("effort", "env.CLAUDE_CODE_EFFORT_LEVEL", LEVELS),
    field("subagent", "env.CLAUDE_CODE_SUBAGENT_MODEL", &[]),
    field("haiku", "env.ANTHROPIC_DEFAULT_HAIKU_MODEL", &[]),
    field("sonnet", "env.ANTHROPIC_DEFAULT_SONNET_MODEL", &[]),
    field("opus", "env.ANTHROPIC_DEFAULT_OPUS_MODEL", &[]),
    field("fable", "env.ANTHROPIC_DEFAULT_FABLE_MODEL", &[]),
    field("haiku_name", "env.ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME", &[]),
    field(
        "sonnet_name",
        "env.ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
        &[],
    ),
    field("opus_name", "env.ANTHROPIC_DEFAULT_OPUS_MODEL_NAME", &[]),
    field("fable_name", "env.ANTHROPIC_DEFAULT_FABLE_MODEL_NAME", &[]),
    field("context", "env.CLAUDE_CODE_MAX_CONTEXT_TOKENS", &[]),
    field("compact", "env.CLAUDE_CODE_AUTO_COMPACT_WINDOW", &[]),
    field("auto_mode", "env.CLAUDE_CODE_AUTO_MODE_MODEL", &[]),
    field("advisor", "advisorModel", &[]),
    field(
        "advisor_tool",
        "env.CLAUDE_CODE_ENABLE_EXPERIMENTAL_ADVISOR_TOOL",
        &["1", "0"],
    ),
    field("ultracode", "ultracode", &["on", "off"]),
    field(
        "permission_mode",
        "permissions.defaultMode",
        &[
            "default",
            "acceptEdits",
            "plan",
            "auto",
            "dontAsk",
            "bypassPermissions",
        ],
    ),
];
const PI: &[OptionField] = &[
    field("effort", "defaultThinkingLevel", THINKING),
    field("subagent", "subagents.defaultModel", &[]),
    field("subagent_effort", "subagents.defaultThinking", THINKING),
];

/// Respect provider restrictions rather than silently writing a hidden default.
pub(crate) fn check_opencode_model(doc: &Value, id: &str) -> Result<()> {
    for (key, enabled) in [("disabled_providers", false), ("enabled_providers", true)] {
        if let Some(list) = doc.get(key) {
            let providers = list.as_array().with_context(|| format!("{key} 不是数组"))?;
            ensure!(
                providers.iter().any(|p| p == "pica") == enabled,
                "{key} 阻止了 Pica 提供商，请先检查该设置"
            );
        }
    }
    ensure!(
        doc["provider"]["pica"]["models"][id]["status"] != "deprecated",
        "所选模型已标为 deprecated，请先检查模型目录"
    );
    Ok(())
}

impl Agent {
    pub(crate) fn check_config_path(self, root: &Path) -> Result<()> {
        if self.model == "opencode" && self.path(root, 1)?.try_exists()? {
            anyhow::bail!(
                "已有 {}，请在 Agent 页手动编辑，避免覆盖注释",
                self.files[1]
            )
        }
        Ok(())
    }

    /// Snapshot the form and its dependent files together. Quick edits and the
    /// desktop form use the same validation and transactional save as switches.
    pub fn option_changes(
        self,
        root: &Path,
        edit: Option<&OptionsEdit<'_>>,
    ) -> Result<Vec<Change>> {
        self.check_config_path(root)?;
        let path = self.path(root, self.option_file())?;
        let original = crate::read(&path)?;
        let updated = match edit {
            Some(edit) => edit(std::str::from_utf8(&original)?)?.into_bytes(),
            None => original.clone(),
        };
        let mut changes = vec![(path, original, updated)];
        if self.model == "pi" && !self.options().is_empty() {
            let path = self.path(root, 0)?;
            let bytes = crate::read(&path)?;
            if !bytes.is_empty() {
                changes.push((path, bytes.clone(), bytes));
            }
            if edit.is_some() {
                super::pi::sync_thinking(self, root, &mut changes)?;
            }
        } else if self.model == "codex"
            && let Some(catalog) = super::codex::option_catalog(&changes[0])?
        {
            changes.push(catalog);
        }
        Ok(changes)
    }

    pub fn save_option(self, root: &Path, id: &str, input: &str) -> Result<String> {
        let changes = self.option_changes(root, Some(&|text| self.set_option(text, id, input)))?;
        crate::agents::save_all(&changes)
    }

    pub fn option_file(self) -> usize {
        match self.id {
            "pi" | "mu" | "omo" | "feynman" | "omp" | "copilot" => 2,
            "primeagent" => 1,
            _ => 0,
        }
    }
    pub fn options(self) -> &'static [OptionField] {
        const GROK: &[OptionField] = &[field(
            "effort",
            "models.default_reasoning_effort",
            REASONING,
        )];
        const KIMI: &[OptionField] = &[
            field(
                "effort",
                "thinking.effort",
                &["off", "low", "medium", "high"],
            ),
            field("subagent", "secondary_model.default_model", &[]),
            field(
                "subagent_effort",
                "secondary_model.default_effort",
                &["off", "low", "medium", "high"],
            ),
        ];
        const LEGACY: &[OptionField] = &[field("effort", "default_thinking", &["off", "on"])];
        const HERMES: &[OptionField] = &[
            field(
                "effort",
                "agent.reasoning_effort",
                &["none", "minimal", "low", "medium", "high", "xhigh"],
            ),
            field("vision", "auxiliary.vision.model", &[]),
            field("compression", "auxiliary.compression.model", &[]),
            field("approval_model", "auxiliary.approval.model", &[]),
            field("mcp_model", "auxiliary.mcp.model", &[]),
            field("title_generation", "auxiliary.title_generation.model", &[]),
            field("review_model", "auxiliary.review.model", &[]),
            field(
                "memory_query_rewrite",
                "auxiliary.memory_query_rewrite.model",
                &[],
            ),
            field("tts_audio_tags", "auxiliary.tts_audio_tags.model", &[]),
            field("voice_chat", "auxiliary.voice_chat.model", &[]),
            field("triage_specifier", "auxiliary.triage_specifier.model", &[]),
            field(
                "kanban_decomposer",
                "auxiliary.kanban_decomposer.model",
                &[],
            ),
            field(
                "profile_describer",
                "auxiliary.profile_describer.model",
                &[],
            ),
            field("curator", "auxiliary.curator.model", &[]),
            field("group_router", "auxiliary.group_router.model", &[]),
            field("subagent", "delegation.model", &[]),
        ];
        const MORPH: &[OptionField] = &[field("effort", "llm.reasoning_effort", REASONING)];
        const GOOSE: &[OptionField] = &[field(
            "effort",
            "GOOSE_THINKING_EFFORT",
            &["off", "low", "medium", "high", "max"],
        )];
        const OMP: &[OptionField] = &[
            field(
                "effort",
                "defaultThinkingLevel",
                &["auto", "minimal", "low", "medium", "high", "xhigh", "max"],
            ),
            field("subagent", "modelRoles.task", &[]),
            field("small", "modelRoles.smol", &[]),
            field("slow", "modelRoles.slow", &[]),
            field("plan", "modelRoles.plan", &[]),
            field("vision", "modelRoles.vision", &[]),
            field("advisor", "modelRoles.advisor", &[]),
            field("commit", "modelRoles.commit", &[]),
            field("tiny", "modelRoles.tiny", &[]),
            field("memory", "modelRoles.memory", &[]),
            field(
                "advisor_review",
                "advisor.reviewMode",
                &["off", "turn", "agent-end"],
            ),
            field(
                "advisor_wait",
                "advisor.syncBacklog",
                &["off", "1", "3", "5", "strict"],
            ),
            field(
                "advisor_wake",
                "advisor.continueSeverity",
                &["nit", "concern", "blocker"],
            ),
        ];
        const CLINE: &[OptionField] = &[field("effort", "reasoning", REASONING)];
        const SNOW: &[OptionField] = &[
            field("small", "snowcfg.basicModel", &[]),
            field("effort", "snowcfg.chatThinking", LEVELS),
        ];
        const QWENPAW: &[OptionField] = &[field(
            "effort",
            "thinking_level",
            &["minimal", "low", "medium", "high", "xhigh", "max"],
        )];
        const OPEN_CODE: &[OptionField] = &[field("small", "small_model", &[])];
        const CRUSH: &[OptionField] = &[field(
            "effort",
            "models.large.reasoning_effort",
            &["low", "medium", "high"],
        )];
        const COMMAND: &[OptionField] = &[field("effort", "reasoningEffort", LEVELS)];
        const QODER: &[OptionField] = &[field("effort", "model.reasoningEffort", LEVELS)];
        const ATOM: &[OptionField] = &[field("effort", "reasoning_effort", LEVELS)];
        const REASONIX: &[OptionField] = &[field("planner", "agent.planner_model", &[])];
        const GEMINI: &[OptionField] = &[
            field("session_turns", "model.maxSessionTurns", &[]),
            field(
                "checkpoints",
                "general.checkpointing.enabled",
                &["on", "off"],
            ),
            field("memory_usage", "ui.showMemoryUsage", &["on", "off"]),
        ];
        const OPENCLAW: &[OptionField] = &[
            field("context_tokens", "agents.defaults.contextTokens", &[]),
            field("concurrency", "agents.defaults.maxConcurrent", &[]),
            field("timeout_seconds", "agents.defaults.timeoutSeconds", &[]),
        ];
        const NANOBOT: &[OptionField] = &[
            field("output_tokens", "agents.defaults.maxTokens", &[]),
            field("tool_iterations", "agents.defaults.maxToolIterations", &[]),
        ];
        match self.id {
            "gemini" => GEMINI,
            "qwen" => &GEMINI[..1],
            "openclaw" => OPENCLAW,
            "nanobot" => NANOBOT,
            "codex" => CODEX,
            "claude" => CLAUDE,
            "pi" => PI,
            "mu" | "omo" | "primeagent" | "feynman" | "mothx" => &PI[..1],
            "grokbuild" | "kigi" | "grok-app" => GROK,
            "cline" => CLINE,
            "snow" => SNOW,
            "qwenpaw" => QWENPAW,
            "kimi" => KIMI,
            "kimi-legacy" => LEGACY,
            "hermes" => HERMES,
            "morph" => MORPH,
            "goose" => GOOSE,
            "omp" => OMP,
            "opencode" | "mimocode" | "deveco" => OPEN_CODE,
            "crush" => CRUSH,
            "commandcode" => COMMAND,
            "qoder" | "qoder-cn" => QODER,
            "atomcode" => ATOM,
            "reasonix" => REASONIX,
            _ => &[],
        }
    }
    pub fn role_models(self, content: &str, id: &str, store: &crate::Store) -> Vec<String> {
        if self.id == "kimi" && id == "subagent" {
            return parse_toml(content)
                .ok()
                .and_then(|doc| {
                    Some(
                        doc.get("models")?
                            .as_table()?
                            .iter()
                            .map(|(name, _)| name.to_string())
                            .collect(),
                    )
                })
                .unwrap_or_default();
        }
        if self.model == "opencode" && id == "small" {
            return self
                .connected_sources(content, store)
                .flat_map(|(_, source)| source.models.keys().map(|model| format!("pica/{model}")))
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
        }
        if !matches!(
            id,
            "subagent"
                | "haiku"
                | "sonnet"
                | "opus"
                | "fable"
                | "auto_mode"
                | "advisor"
                | "extract_model"
                | "consolidation_model"
                | "review_model"
        ) {
            return Vec::new();
        }
        self.connected_sources(content, store)
            .flat_map(|(_, source)| source.models.keys().cloned())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    }
    fn connected_sources<'store>(
        self,
        content: &str,
        store: &'store crate::Store,
    ) -> impl Iterator<Item = (&'store String, &'store crate::Source)> {
        let mut opencode_sdk = None;
        let connection = match self.model {
            "claude" => serde_json::from_str::<Value>(content).ok().and_then(|doc| {
                let env = &doc["env"];
                Some((
                    env["ANTHROPIC_BASE_URL"].as_str()?.to_owned(),
                    env["ANTHROPIC_AUTH_TOKEN"]
                        .as_str()
                        .or_else(|| env["ANTHROPIC_API_KEY"].as_str())?
                        .to_owned(),
                ))
            }),
            "codex" => content.parse::<DocumentMut>().ok().and_then(|doc| {
                let provider = doc
                    .get("model_providers")?
                    .get(doc.get("model_provider")?.as_str()?)?;
                Some((
                    provider.get("base_url")?.as_str()?.to_owned(),
                    provider
                        .get("experimental_bearer_token")?
                        .as_str()?
                        .to_owned(),
                ))
            }),
            "opencode" => serde_json::from_str::<Value>(content).ok().and_then(|doc| {
                if !doc["model"].as_str()?.starts_with("pica/") {
                    return None;
                }
                opencode_sdk = doc["provider"]["pica"]["npm"].as_str().map(str::to_owned);
                let options = &doc["provider"]["pica"]["options"];
                Some((
                    options["baseURL"].as_str()?.to_owned(),
                    options["apiKey"].as_str()?.to_owned(),
                ))
            }),
            _ => None,
        };
        store.sources.iter().filter(move |(_, source)| {
            connection.as_ref().is_some_and(|(url, token)| {
                &source.key == token
                    && opencode_sdk
                        .as_ref()
                        .is_none_or(|sdk| sdk == source.opencode_sdk())
                    && self
                        .model_endpoint(source)
                        .is_ok_and(|endpoint| endpoint == url.trim_end_matches('/'))
            })
        })
    }
    pub fn configured_model(
        self,
        root: &std::path::Path,
        store: &crate::Store,
    ) -> Option<(Option<String>, String)> {
        if self.model_action() != crate::agents::ModelAction::Switch {
            return None;
        }
        let index = match self.id {
            "pi" | "mu" | "omo" | "feynman" | "omp" | "copilot" | "codebuddy" | "cline" => 2,
            "primeagent" | "stepcode" => 1,
            _ => 0,
        };
        let content = std::fs::read_to_string(self.path(root, index).ok()?).ok()?;
        let model = if self.files[index].ends_with(".toml") {
            let doc = content.parse::<DocumentMut>().ok()?;
            match self.model {
                "codex" => doc.get("model")?.as_str()?,
                "grok" => doc
                    .get("model")?
                    .get(doc.get("models")?.get("default")?.as_str()?)?
                    .get("model")?
                    .as_str()?,
                "atomcode" | "kimi" => doc
                    .get("models")?
                    .get(doc.get("default_model")?.as_str()?)?
                    .get("model")?
                    .as_str()?,
                "jcode" => doc.get("provider")?.get("default_model")?.as_str()?,
                "penguin" => doc.get("default_model")?.get("model_id")?.as_str()?,
                _ if self.id == "stepcode" => doc.get("defaultModel")?.as_str()?,
                _ => return None,
            }
            .to_owned()
        } else {
            let doc: Value =
                if self.files[index].ends_with(".yaml") || self.files[index].ends_with(".yml") {
                    serde_yaml::from_str(&content).ok()?
                } else {
                    serde_json::from_str(&content).ok()?
                };
            let value = match self.model {
                "claude" => doc["model"]
                    .as_str()
                    .or_else(|| doc["env"]["ANTHROPIC_MODEL"].as_str())?,
                "gemini" => doc["model"]["name"].as_str()?,
                "claude-desktop" => doc["inferenceModels"][0].as_str()?,
                "cc-haha" => doc["providers"]
                    .as_array()?
                    .iter()
                    .find(|entry| entry["id"] == doc["activeId"])?["models"]["main"]
                    .as_str()?,
                "agy" => doc["models"]["defaultModelId"].as_str()?,
                "snow" => doc["snowcfg"]["advancedModel"].as_str()?,
                "miniq" => doc["provider"]["model"].as_str()?,
                "ocr" => doc["model"].as_str()?,
                "nextai" => doc["apiModel"].as_str()?,
                "paimon" | "bub" => doc["model"].as_str()?.split_once(':')?.1,
                "morph" => doc["llm"]["model"].as_str()?,
                "mcode" => {
                    let key = doc["defaultModel"]
                        .as_str()?
                        .strip_prefix("custom_provider:pica/")?;
                    doc["custom_provider"]["pica"]["models"][key]["name"].as_str()?
                }
                "qoder" | "qwen" => doc["model"]["name"].as_str()?,
                "nanobot" => doc["agents"]["defaults"]["model"].as_str()?,
                "hermes" => doc["model"]["default"].as_str()?,
                "crush" => doc["models"]["large"]["model"].as_str()?,
                "droid" => doc["sessionDefaultSettings"]["model"]
                    .as_str()?
                    .strip_prefix("custom:pica/")?,
                "openclaw" => doc["agents"]["defaults"]["model"]["primary"].as_str()?,
                "dsh" => doc
                    .as_array()?
                    .iter()
                    .find(|row| row["id"] == "agent-default-model")?["config"]["model"]
                    .as_str()?,
                "opencode" | "copilot" => doc["model"].as_str()?,
                "omp" => doc["modelRoles"]["default"].as_str()?,
                "cline" => {
                    doc["providers"]["openai-compatible"]["provider"]["defaultModelId"].as_str()?
                }
                _ if self.id == "codebuddy" => {
                    doc["model"].as_str()?.strip_prefix("custom-local:")?
                }
                _ => doc["defaultModel"].as_str()?,
            };
            if matches!(
                self.model,
                "opencode" | "copilot" | "omp" | "qoder" | "qwen" | "nanobot" | "openclaw"
            ) {
                value.strip_prefix("pica/").unwrap_or(value).to_owned()
            } else {
                value.to_owned()
            }
        };
        // A picker can change the active model without regenerating its catalog. Match
        // the actual connection, not the order or freshness of thousands of entries.
        if matches!(self.model, "codex" | "opencode") {
            let mut matches = self
                .connected_sources(&content, store)
                .filter(|(_, source)| source.models.contains_key(&model));
            let name = matches
                .next()
                .map(|(name, _)| name.clone())
                .filter(|_| matches.next().is_none());
            return Some((name, model));
        }
        let mut sources = store.sources.iter().filter(|(_, source)| {
            source.models.contains_key(&model)
                && self.accepts(&source.kind)
                && source
                    .changes(root, self.id, "model", &model)
                    .is_ok_and(|changes| changes.iter().all(|(path, before, after)| {
                        if before == after { return true; }
                        if path.extension().is_some_and(|extension| extension == "json") {
                            return matches!(
                                (serde_json::from_slice::<Value>(before), serde_json::from_slice::<Value>(after)),
                                (Ok(previous), Ok(next)) if previous == next
                            );
                        }
                        false
                    }))
        });
        let name = sources
            .next()
            .map(|(name, _)| name.clone())
            .filter(|_| sources.next().is_none());
        Some((name, model))
    }
    fn option(self, id: &str) -> Result<&'static OptionField> {
        self.options()
            .iter()
            .find(|field| field.id == id)
            .context("该 Agent 不支持此选项")
    }
    fn yaml(self) -> bool {
        self.files[self.option_file()].ends_with(".yaml")
            || self.files[self.option_file()].ends_with(".yml")
    }
    fn document(self, content: &str) -> Result<Value> {
        if content.trim().is_empty() {
            return Ok(json!({}));
        }
        if self.yaml() {
            return serde_yaml::from_str(content).context("YAML 格式错误");
        }
        Ok(serde_json::from_str(content)?)
    }
    pub fn option_value(self, content: &str, id: &str) -> Result<Option<String>> {
        let field = self.option(id)?;
        if self.files[self.option_file()].ends_with(".toml") {
            let doc = parse_toml(content)?;
            if self.id == "kimi"
                && id == "effort"
                && doc
                    .get("thinking")
                    .and_then(|table| table.get("enabled"))
                    .and_then(Item::as_bool)
                    == Some(false)
            {
                return Ok(Some("off".into()));
            }
            let (section, key) = toml_path(&doc, self.id, field)?;
            let parent = section
                .iter()
                .try_fold(doc.as_item(), |item, name| item.get(name.as_str()));
            return Ok(parent.and_then(|item| item.get(key)).and_then(|item| {
                item.as_str()
                    .map(str::to_owned)
                    .or_else(|| item.as_integer().map(|number| number.to_string()))
                    .or_else(|| item.as_bool().map(toggle))
            }));
        }
        let doc = self.document(content)?;
        if id == "advisor_review" && doc["advisor"]["enabled"] == false {
            return Ok(Some("off".into()));
        }
        let current = match self.id {
            "cline" => {
                let reasoning = &doc["providers"]
                    [doc["lastUsedProvider"].as_str().unwrap_or_default()]["settings"]["reasoning"];
                if reasoning["enabled"] == false {
                    return Ok(Some("none".into()));
                }
                &reasoning["effort"]
            }
            "snow" if id == "effort" => &doc["snowcfg"]["chatThinking"]["reasoning_effort"],
            "commandcode" => &doc[field.key][doc["model"].as_str().unwrap_or_default()],
            "qoder" | "qoder-cn" => {
                let model = &doc["model"];
                let prefs = &model["preferences"][model["name"].as_str().unwrap_or_default()];
                prefs
                    .pointer("/reasoning/effort")
                    .or_else(|| prefs.pointer("/generation/reasoning/effort"))
                    .unwrap_or(&model["reasoningEffort"])
            }
            _ => field.key.split('.').fold(&doc, |parent, key| &parent[key]),
        };
        Ok(current
            .as_str()
            .map(str::to_owned)
            .or_else(|| current.as_i64().map(|number| number.to_string()))
            .or_else(|| current.as_bool().map(toggle)))
    }
    pub fn set_option(self, content: &str, id: &str, input: &str) -> Result<String> {
        let field = self.option(id)?;
        let input = input.trim();
        ensure!(!input.chars().any(char::is_control), "不允许控制字符");
        ensure!(
            input.is_empty() || field.choices.is_empty() || field.choices.contains(&input),
            "不支持的选项值，应为 {:?}",
            field.choices
        );
        let number = if !input.is_empty() && field.numeric() {
            let tokens = input.parse::<i64>().context("请填写正整数")?;
            ensure!(
                tokens > 0 || (id == "session_turns" && tokens == -1),
                "请填写正整数"
            );
            Some(tokens)
        } else {
            None
        };
        let updated = if self.files[self.option_file()].ends_with(".toml") {
            let mut doc = parse_toml(content)?;
            let (section, key) = toml_path(&doc, self.id, field)?;
            let mut table = doc.as_table_mut();
            for name in section {
                if input.is_empty() && !table.contains_key(&name) {
                    return Ok(content.to_owned());
                }
                table = table
                    .entry(&name)
                    .or_insert(Item::Table(Table::new()))
                    .as_table_mut()
                    .context("配置表格式不兼容")?;
            }
            if id == "max_threads" {
                table.remove("max_threads");
                table.remove("max_concurrent_threads_per_session");
            }
            if self.id == "kimi" && id == "effort" {
                if input.is_empty() {
                    table.remove("enabled");
                } else {
                    table["enabled"] = value(input != "off");
                }
            }
            if input.is_empty() {
                table.remove(key);
            } else if self.id == "kimi-legacy" {
                table[key] = value(input == "on");
            } else if let Some(number) = number {
                table[key] = value(number);
            } else if self.id != "kimi" || id != "effort" || input != "off" {
                table[key] = value(input);
            }
            if self.id == "kimi" && id.starts_with("subagent") {
                if id == "subagent" {
                    table.remove("model");
                }
                validate_secondary(&doc)?;
            }
            doc.to_string()
        } else {
            let mut doc = self.document(content)?;
            ensure!(doc.is_object(), "配置不是对象");
            if self.model == "opencode"
                && let Some(model) = input.strip_prefix("pica/")
            {
                check_opencode_model(&doc, model)?;
            }
            let mut path: Vec<_> = field.key.split('.').collect();
            let model = doc["model"].as_str().unwrap_or_default().to_owned();
            let provider = doc["lastUsedProvider"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            if self.id == "cline" {
                ensure!(
                    doc["providers"][&provider]["settings"].is_object(),
                    "请先选择 Cline 提供商"
                );
                path = vec!["providers", &provider, "settings", "reasoning"];
            }
            if self.id == "qwenpaw" {
                doc.as_object_mut()
                    .context("格式错误")?
                    .remove("thinking_budget");
            }
            if self.id == "commandcode" {
                ensure!(!model.is_empty(), "请先选择模型");
                path.push(&model);
            }
            if self.id == "crush" {
                ensure!(
                    doc["models"]["large"]["model"].is_string(),
                    "请先选择大型模型"
                );
            }
            if self.model == "qoder"
                && let Some(name) = doc["model"]["name"].as_str().map(str::to_owned)
            {
                let prefs = object(object(object(&mut doc, "model")?, "preferences")?, &name)?;
                if let Some(old) = prefs
                    .pointer_mut("/generation/reasoning")
                    .and_then(Value::as_object_mut)
                {
                    old.remove("effort");
                }
                let reasoning = object(prefs, "reasoning")?
                    .as_object_mut()
                    .context("格式错误")?;
                if input.is_empty() {
                    reasoning.remove("effort");
                } else {
                    if reasoning.get("enabled") == Some(&Value::Bool(false)) {
                        reasoning.remove("enabled");
                    }
                    reasoning.insert("effort".into(), json!(input));
                }
            }
            let key = path.pop().context("无效字段")?;
            let mut parent = &mut doc;
            for part in path {
                if input.is_empty() && parent.get(part).is_none() {
                    return Ok(content.to_owned());
                }
                parent = object(parent, part)?;
            }
            if id == "advisor_review" {
                let settings = parent.as_object_mut().context("advisor 格式错误")?;
                if input.is_empty() {
                    settings.remove("enabled");
                } else {
                    settings.insert("enabled".into(), json!(input != "off"));
                }
            }
            if matches!(self.id, "cline" | "snow") && id == "effort" {
                // Only these two properties belong to the effort picker. Preserve
                // unrelated provider settings (e.g. a custom token budget).
                let effort = if self.id == "cline" {
                    "effort"
                } else {
                    "reasoning_effort"
                };
                let settings = object(parent, key)?.as_object_mut().context("格式错误")?;
                if input.is_empty() {
                    settings.remove("enabled");
                    settings.remove(effort);
                    if settings.is_empty() {
                        parent.as_object_mut().context("格式错误")?.remove(key);
                    }
                } else {
                    settings.insert("enabled".into(), json!(input != "none"));
                    if input == "none" {
                        settings.remove(effort);
                    } else {
                        settings.insert(effort.into(), json!(input));
                    }
                }
            } else if input.is_empty() || id == "advisor_review" && input == "off" {
                parent.as_object_mut().context("格式错误")?.remove(key);
            } else if matches!(id, "ultracode" | "checkpoints" | "memory_usage") {
                parent[key] = json!(input == "on");
            } else if let Some(number) = number {
                parent[key] = if field.key.starts_with("env.") {
                    json!(number.to_string())
                } else {
                    json!(number)
                };
            } else {
                parent[key] = json!(input);
            }
            if self.yaml() {
                serde_yaml::to_string(&doc)?
            } else {
                serde_json::to_string_pretty(&doc)?
            }
        };
        if matches!(id, "context" | "compact") && !input.is_empty() {
            let tokens = |key| -> Result<Option<i64>> {
                Ok(self
                    .option_value(&updated, key)?
                    .map(|number| number.parse())
                    .transpose()?)
            };
            if let (Some(window), Some(limit)) = (tokens("context")?, tokens("compact")?) {
                ensure!(limit <= window, "自动压缩阈值不能超过上下文窗口");
            }
        }
        Ok(updated)
    }
}

fn validate_secondary(doc: &DocumentMut) -> Result<()> {
    let section = doc.get("secondary_model").context("缺少子 Agent 配置")?;
    let Some(default) = section.get("default_model").and_then(Item::as_str) else {
        ensure!(
            section.get("models").is_none() && section.get("default_effort").is_none(),
            "模型池或推理强度需要默认模型"
        );
        return Ok(());
    };
    let mut names = vec![default];
    if let Some(pool) = section.get("models") {
        let pool = pool.as_table_like().context("模型池格式错误")?;
        ensure!(pool.contains_key(default), "默认模型不在模型池内");
        names.extend(pool.iter().map(|(name, _)| name));
    }
    for name in names {
        let model = doc
            .get("models")
            .and_then(|models| models.get(name))
            .context("未知的 Kimi 模型别名")?;
        if let Some(effort) = section.get("default_effort").and_then(Item::as_str) {
            if effort == "off" {
                ensure!(
                    !model
                        .get("capabilities")
                        .and_then(Item::as_array)
                        .is_some_and(|caps| caps
                            .iter()
                            .any(|cap| cap.as_str() == Some("always_thinking"))),
                    "该模型不允许关闭思考"
                );
            } else if let Some(levels) = model.get("support_efforts").and_then(Item::as_array) {
                ensure!(
                    levels.iter().any(|level| level.as_str() == Some(effort)),
                    "模型池不支持此强度"
                );
            }
        }
    }
    Ok(())
}

fn toggle(enabled: bool) -> String {
    if enabled { "on" } else { "off" }.into()
}
fn parse_toml(content: &str) -> Result<DocumentMut> {
    content
        .parse()
        .map_err(|_| anyhow::anyhow!("TOML 格式错误"))
}
fn toml_path(
    doc: &DocumentMut,
    agent: &str,
    field: &OptionField,
) -> Result<(Vec<String>, &'static str)> {
    if agent == "atomcode" {
        let model = doc
            .get("default_model")
            .and_then(Item::as_str)
            .context("请先选择模型")?;
        ensure!(
            doc.get("models")
                .and_then(|models| models.get(model))
                .is_some(),
            "找不到当前模型"
        );
        return Ok((vec!["models".into(), model.into()], field.key));
    }
    if field.id == "max_threads"
        && doc
            .get("agents")
            .and_then(|table| table.get("max_concurrent_threads_per_session"))
            .is_some()
    {
        return Ok((vec!["agents".into()], "max_concurrent_threads_per_session"));
    }
    Ok(match field.key.split_once('.') {
        Some((section, key)) => (vec![section.into()], key),
        None => (Vec::new(), field.key),
    })
}
