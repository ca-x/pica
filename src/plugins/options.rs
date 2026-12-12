use crate::{agents::Agent, apply::object};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use toml_edit::{DocumentMut, value};

#[derive(Clone, Copy)]
pub struct OptionField {
    pub id: &'static str,
    pub choices: &'static [&'static str],
    key: &'static str,
}
const CODEX: &[OptionField] = &[
    OptionField {
        id: "effort",
        key: "model_reasoning_effort",
        choices: &["minimal", "low", "medium", "high", "xhigh"],
    },
    OptionField {
        id: "context",
        key: "model_context_window",
        choices: &[],
    },
    OptionField {
        id: "compact",
        key: "model_auto_compact_token_limit",
        choices: &[],
    },
];
const CLAUDE: &[OptionField] = &[
    OptionField {
        id: "effort",
        key: "CLAUDE_CODE_EFFORT_LEVEL",
        choices: &["low", "medium", "high", "xhigh", "max"],
    },
    OptionField {
        id: "subagent",
        key: "CLAUDE_CODE_SUBAGENT_MODEL",
        choices: &[],
    },
    OptionField {
        id: "haiku",
        key: "ANTHROPIC_DEFAULT_HAIKU_MODEL",
        choices: &[],
    },
    OptionField {
        id: "sonnet",
        key: "ANTHROPIC_DEFAULT_SONNET_MODEL",
        choices: &[],
    },
    OptionField {
        id: "opus",
        key: "ANTHROPIC_DEFAULT_OPUS_MODEL",
        choices: &[],
    },
];
impl Agent {
    pub fn role_models(self, content: &str, id: &str, store: &crate::Store) -> Vec<String> {
        if self.model != "claude" || !matches!(id, "subagent" | "haiku" | "sonnet" | "opus") {
            return Vec::new();
        }
        let Ok(doc) = serde_json::from_str::<Value>(content) else {
            return Vec::new();
        };
        let env = &doc["env"];
        let Some(url) = env["ANTHROPIC_BASE_URL"].as_str() else {
            return Vec::new();
        };
        let token = env["ANTHROPIC_AUTH_TOKEN"]
            .as_str()
            .or_else(|| env["ANTHROPIC_API_KEY"].as_str());
        store
            .sources
            .values()
            .filter(|source| {
                self.accepts(&source.kind)
                    && source.url == url.trim_end_matches('/')
                    && token == Some(source.key.as_str())
            })
            .flat_map(|source| source.models.keys().cloned())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    }
    pub fn options(self) -> &'static [OptionField] {
        match self.model {
            "codex" => CODEX,
            "claude" => CLAUDE,
            _ => &[],
        }
    }
    fn option(self, id: &str) -> Result<&'static OptionField> {
        self.options()
            .iter()
            .find(|field| field.id == id)
            .context("该 Agent 不支持此选项")
    }
    pub fn option_value(self, content: &str, id: &str) -> Result<Option<String>> {
        let field = self.option(id)?;
        if content.trim().is_empty() {
            return Ok(None);
        }
        if self.model == "codex" {
            let doc = content
                .parse::<DocumentMut>()
                .map_err(|_| anyhow::anyhow!("TOML 格式错误"))?;
            Ok(doc.get(field.key).and_then(|item| {
                item.as_str()
                    .map(str::to_owned)
                    .or_else(|| item.as_integer().map(|number| number.to_string()))
            }))
        } else {
            let doc: Value = serde_json::from_str(content)?;
            Ok(doc["env"][field.key].as_str().map(str::to_owned))
        }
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
        if self.model == "codex" {
            let mut doc = content
                .parse::<DocumentMut>()
                .map_err(|_| anyhow::anyhow!("TOML 格式错误"))?;
            if input.is_empty() {
                doc.remove(field.key);
            } else if id == "effort" {
                doc[field.key] = value(input)
            } else {
                let tokens = input.parse::<i64>().context("请填写正整数")?;
                ensure!(tokens > 0, "请填写正整数");
                doc[field.key] = value(tokens);
            }
            if let (Some(window), Some(limit)) = (
                doc.get("model_context_window")
                    .and_then(|item| item.as_integer()),
                doc.get("model_auto_compact_token_limit")
                    .and_then(|item| item.as_integer()),
            ) {
                ensure!(limit <= window, "自动压缩阈值不能超过上下文窗口");
            }
            Ok(doc.to_string())
        } else {
            let mut doc: Value = if content.trim().is_empty() {
                json!({})
            } else {
                serde_json::from_str(content)?
            };
            let env = object(&mut doc, "env")?;
            if input.is_empty() {
                env.as_object_mut()
                    .context("env 不是对象")?
                    .remove(field.key);
            } else {
                env[field.key] = json!(input)
            }
            Ok(serde_json::to_string_pretty(&doc)?)
        }
    }
}
