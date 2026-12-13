use crate::Source;
use aimux_provider::{
    error::{AiMuxError, SourceError},
    language_model_message::{LanguageModelMessage, TextPart, UserPart},
    options::CallOptions,
    provider::Provider,
    result::GenerateContent,
    types::FinishReasonUnified,
};
use aimux_provider_utils::{Fetch, FetchError, FetchRequest, FetchResponse};
use aimux_providers::{
    anthropic::{AnthropicProviderSettings, create_anthropic},
    google::{GoogleProviderSettings, create_google},
    openai::{OpenAIProviderSettings, create_openai},
    openai_compatible::{OpenAICompatibleProviderSettings, create_openai_compatible},
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

struct Direct(reqwest::Client);

#[async_trait::async_trait]
impl Fetch for Direct {
    async fn fetch(&self, request: FetchRequest) -> Result<FetchResponse, FetchError> {
        let transport = |error: reqwest::Error| FetchError::Io(SourceError::new(&error));
        let mut response = self
            .0
            .request(request.method, request.url.clone())
            .headers(request.headers)
            .body(request.body)
            .send()
            .await
            .map_err(transport)?;
        if response.status().is_redirection() {
            return Err(FetchError::Aborted);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(transport)? {
            if bytes.len() + chunk.len() > 8 << 20 {
                return Err(FetchError::Aborted);
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(FetchResponse::from_bytes(
            response.status(),
            response.headers().clone(),
            request.url,
            bytes.into(),
        ))
    }
}

fn execute<T>(future: impl Future<Output = Result<T>>) -> Result<T> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            tokio::time::timeout(Duration::from_secs(30), future)
                .await
                .context("API timeout")?
        })
}

fn api_error(error: AiMuxError) -> anyhow::Error {
    match error.status_code() {
        Some(status) => anyhow::anyhow!("API: HTTP {status}"),
        None => anyhow::anyhow!("API request failed: check URL, protocol and response format"),
    }
}

impl Source {
    pub fn connection_url(&self, protocol: &str) -> Result<String> {
        ensure!(self.protocols().contains(&protocol), "不兼容的协议");
        Ok(
            if self.kind == "magpie" && matches!(protocol, "openai" | "chat") {
                format!("{}/v1", self.url)
            } else {
                self.url.clone()
            },
        )
    }

    pub fn protocols(&self) -> Vec<&str> {
        if self.kind == "magpie" {
            vec!["openai", "chat", "anthropic", "gemini"]
        } else {
            vec![self.kind.as_str()]
        }
    }

    fn provider(&self, protocol: &str) -> Result<Box<dyn Provider>> {
        let root = self.connection_url(protocol)?;
        let api_key = Some(self.key.clone());
        let fetch = Some(Arc::new(Direct(
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
        )) as Arc<dyn Fetch>);
        let base = match protocol {
            "gemini" => format!("{}/v1beta", self.url),
            "anthropic" => format!("{}/v1", self.url),
            _ => root,
        };
        Ok(match protocol {
            "openai" => Box::new(
                create_openai(OpenAIProviderSettings {
                    base_url: Some(base),
                    api_key,
                    fetch,
                    ..Default::default()
                })
                .map_err(api_error)?,
            ),
            "chat" => Box::new(
                create_openai_compatible(OpenAICompatibleProviderSettings {
                    name: "pica".into(),
                    base_url: base,
                    api_key,
                    fetch,
                    ..Default::default()
                })
                .map_err(api_error)?,
            ),
            "anthropic" => Box::new(
                create_anthropic(AnthropicProviderSettings {
                    base_url: Some(base),
                    api_key,
                    fetch,
                    ..Default::default()
                })
                .map_err(api_error)?,
            ),
            "gemini" => Box::new(
                create_google(GoogleProviderSettings {
                    base_url: Some(base),
                    api_key,
                    fetch,
                    ..Default::default()
                })
                .map_err(api_error)?,
            ),
            _ => anyhow::bail!("不支持的协议"),
        })
    }

    pub(crate) fn discover_api(&mut self, title: &str) -> Result<()> {
        let rows = execute(async {
            self.provider(&self.kind)?
                .discovery()
                .context("请手动填写模型 ID")?
                .list_models()
                .await
                .map_err(api_error)
        })?;
        let mut models = BTreeMap::new();
        let mut labels = BTreeMap::new();
        for row in rows.into_iter().filter(|row| !row.id.trim().is_empty()) {
            if self.kind == "anthropic"
                && let Some(label) = row.owned_by
            {
                labels.insert(row.id.clone(), label);
            }
            models.insert(row.id, title.to_owned());
        }
        ensure!(!models.is_empty(), "没有可用模型，请手填 ID");
        self.models = models;
        self.labels = labels;
        Ok(())
    }

    pub fn test_model(&self, id: &str, protocol: &str) -> Result<String> {
        ensure!(self.models.contains_key(id), "找不到模型");
        let start = Instant::now();
        execute(async {
            let model = self
                .provider(protocol)?
                .language_model(id)
                .map_err(api_error)?;
            let mut options = CallOptions::new(vec![LanguageModelMessage::User {
                content: vec![UserPart::Text(TextPart {
                    text: "Reply with OK.".into(),
                    provider_options: None,
                })],
                provider_options: None,
            }]);
            options.max_output_tokens = Some(32);
            let result = model.do_generate(&options).await.map_err(api_error)?;
            ensure!(matches!(result.finish_reason.unified, FinishReasonUnified::Stop | FinishReasonUnified::Length)
                && result.content.iter().any(|item| matches!(item, GenerateContent::Text {text, ..} if !text.trim().is_empty())), "No text returned · {:?}", result.finish_reason.unified);
            Ok(format!(
                "✓ {protocol} · {id} · {} ms",
                start.elapsed().as_millis()
            ))
        })
    }
}
