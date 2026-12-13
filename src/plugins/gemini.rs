use super::{Form, Page};
use crate::Source;
use anyhow::{Context, Result, ensure};
use reqwest::blocking::Client;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
};

pub const PAGE: Page = Page {
    id: "gemini",
    title: "Google Gemini · GenerateContent",
    address: "Gemini API 根地址，不含 /v1beta",
    protocol: "gemini",
    url: "https://generativelanguage.googleapis.com",
    model: "",
    form: Form::API,
};

impl Source {
    pub(crate) fn discover_gemini(&mut self, client: &Client, title: &str) -> Result<()> {
        let mut models = BTreeMap::new();
        let mut labels = BTreeMap::new();
        let mut tokens = BTreeSet::new();
        let mut token = String::new();
        let mut remaining = 8 << 20;
        loop {
            let mut request = client
                .get(format!("{}/v1beta/models", self.url))
                .header("x-goog-api-key", &self.key);
            if !token.is_empty() {
                request = request.query(&[("pageToken", &token)]);
            }
            let mut bytes = Vec::new();
            request
                .send()?
                .error_for_status()?
                .take(remaining + 1)
                .read_to_end(&mut bytes)?;
            remaining = remaining
                .checked_sub(bytes.len() as u64)
                .context("模型列表过大")?;
            let body: Value = serde_json::from_slice(&bytes)?;
            for entry in body["models"]
                .as_array()
                .context("Gemini 模型列表格式错误")?
            {
                if let Some(methods) = entry["supportedGenerationMethods"].as_array()
                    && !methods.iter().any(|method| {
                        method == "generateContent" || method == "streamGenerateContent"
                    })
                {
                    continue;
                }
                let name = entry["name"].as_str().context("缺少 Gemini 模型名")?;
                let id = name.strip_prefix("models/").unwrap_or(name);
                if !id.is_empty() {
                    models.insert(id.to_owned(), title.to_owned());
                    if let Some(label) = entry["displayName"].as_str() {
                        labels.insert(id.to_owned(), label.to_owned());
                    }
                }
            }
            token = body["nextPageToken"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            if token.is_empty() {
                break;
            }
            ensure!(
                tokens.len() < 100 && tokens.insert(token.clone()),
                "Gemini 分页异常"
            );
        }
        ensure!(
            !models.is_empty(),
            "没有可生成内容的 Gemini 模型，请手填 ID"
        );
        self.models = models;
        self.labels = labels;
        Ok(())
    }
}
