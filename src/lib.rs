pub mod agents;
mod apply;
pub mod search;
pub mod updates;
#[derive(Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}
#[derive(Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum CloseAction {
    #[default]
    Ask,
    Tray,
    Quit,
}
#[derive(Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub close_action: CloseAction,
    pub english: bool,
    pub theme: Theme,
}
impl Preferences {
    pub fn load(root: &Path) -> Result<Self> {
        let data = read(&root.join(".pica/preferences.json"))?;
        if data.is_empty() {
            return Ok(Self::default());
        }
        Ok(serde_json::from_slice(&data)?)
    }
    pub fn save(self, root: &Path) -> Result<()> {
        write(
            &root.join(".pica/preferences.json"),
            &serde_json::to_vec(&self)?,
        )
    }
}
pub mod plugins;
use anyhow::{Context, Result, ensure};
pub use apply::{Assignment, copy_skill, local};
use reqwest::{
    Url,
    blocking::Client,
    header::{ETAG, IF_NONE_MATCH},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Default, Serialize, Deserialize, PartialEq)]
pub struct Store {
    pub sources: BTreeMap<String, Source>,
    #[serde(default)]
    pub favorites: std::collections::BTreeSet<(String, String)>,
}
#[derive(Default, Serialize, Deserialize, PartialEq)]
pub struct Source {
    #[serde(default)]
    pub favicon: Vec<u8>,
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    #[serde(default)]
    pub icon: String,
    pub kind: String,
    pub url: String,
    key: String,
    pub models: BTreeMap<String, String>,
    pub mcp: BTreeMap<String, String>,
    pub skills: BTreeMap<String, BTreeMap<String, String>>,
    pub prompts: BTreeMap<String, String>,
    tag: String,
    pub skip_mcp: bool,
    pub skip_library: bool,
}
pub fn home() -> Result<PathBuf> {
    dirs::home_dir().context("找不到用户目录")
}
fn state(root: &Path) -> PathBuf {
    root.join(".pica/state.json")
}
pub fn read(path: &Path) -> Result<Vec<u8>> {
    match fs::read(path) {
        Ok(data) => Ok(data),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(err) => Err(err.into()),
    }
}
fn write(path: &Path, data: &[u8]) -> Result<()> {
    let parent = path.parent().context("路径无效")?;
    fs::create_dir_all(parent)?;
    ensure!(!path.is_symlink(), "拒绝替换符号链接 {}", path.display());
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(data)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}
pub fn valid(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty()
            && name.len() <= 150
            && !name.starts_with('.')
            && !name.ends_with('.')
            && name
                .chars()
                .all(|ch| ch.is_alphanumeric() || "-_ .".contains(ch))
            && name.trim() == name,
        "不安全的名称：{name:?}"
    );
    Ok(())
}
impl Store {
    pub fn load(root: &Path) -> Result<Self> {
        let path = state(root);
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        Ok(serde_json::from_slice(&fs::read(path)?)?)
    }
    pub fn change(
        root: &Path,
        operation: impl FnOnce(&mut Store) -> Result<String>,
    ) -> Result<String> {
        let dir = root.join(".pica");
        fs::create_dir_all(&dir)?;
        let lock = fs::File::create(dir.join("sync.lock"))?;
        lock.try_lock().context("另一个 Pica 正在同步")?;
        let mut store = Self::load(root)?;
        let message = operation(&mut store)?;
        write(&state(root), &serde_json::to_vec(&store)?)?;
        Ok(message)
    }
    pub fn favorite(&mut self, name: &str, id: &str, enabled: bool) -> Result<String> {
        let pair = (name.to_owned(), id.to_owned());
        if enabled {
            ensure!(
                self.sources
                    .get(name)
                    .is_some_and(|source| source.models.contains_key(id)),
                "模型不存在"
            );
            self.favorites.insert(pair);
        } else {
            self.favorites.remove(&pair);
        }
        Ok(format!("{name} / {id}"))
    }
    pub fn remove(&mut self, name: &str) -> Result<String> {
        self.sources.remove(name).context("来源不存在")?;
        self.favorites.retain(|(source, _)| source != name);
        Ok(format!("已移除 {name}，已写入 Agent 的配置不变"))
    }
    pub fn refresh_source(&mut self, name: &str) -> Result<String> {
        let source = self.sources.get_mut(name).context("来源不存在")?;
        if source.kind == "magpie" {
            return source.refresh();
        }
        let title = source
            .models
            .values()
            .next()
            .cloned()
            .unwrap_or_else(|| name.into());
        source.discover(&title)?;
        Ok(format!("{name}：已获取 {} 个模型", source.models.len()))
    }
    pub fn sync(&mut self) -> Result<String> {
        let mut results = vec![];
        let mut succeeded = false;
        for (name, source) in &mut self.sources {
            if source.kind == "magpie" {
                match source.refresh() {
                    Ok(message) => {
                        succeeded = true;
                        results.push(format!("{name}：{message}"))
                    }
                    Err(err) => results.push(format!("{name} 同步失败，保留缓存：{err:#}")),
                }
            }
        }
        ensure!(!results.is_empty(), "请先连接 Magpie");
        ensure!(succeeded, "{}", results.join("\n"));
        Ok(results.join("\n"))
    }
}
impl Source {
    pub fn fetch_icon(&mut self) -> Result<()> {
        let url = Url::parse(&self.url)?.join("/favicon.ico")?;
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(5))
            .build()?;
        let mut bytes = vec![];
        client
            .get(url)
            .send()?
            .error_for_status()?
            .take(262145)
            .read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() <= 262144
                && (bytes.starts_with(b"\x89PNG") || bytes.starts_with(&[0, 0, 1, 0])),
            "仅支持不超过 256 KiB 的 PNG 或 ICO"
        );
        self.favicon = bytes;
        Ok(())
    }
    pub fn new(page: plugins::Page, address: &str, key: String, model: &str) -> Result<Self> {
        let address = address.trim();
        let url = if address.contains("://") {
            Url::parse(address)?
        } else {
            Url::parse(&format!("http://{address}"))?
        };
        ensure!(
            matches!(url.scheme(), "http" | "https")
                && url.host().is_some()
                && !url
                    .as_str()
                    .split('/')
                    .nth(2)
                    .unwrap_or_default()
                    .contains('@')
                && url.query().is_none()
                && url.fragment().is_none(),
            "请填写 HTTP(S) 地址，不要包含凭据或查询参数"
        );
        ensure!(
            !key.trim().is_empty() && !key.chars().any(char::is_control),
            "密钥无效"
        );
        let mut source = Self {
            kind: page.protocol.into(),
            icon: page.id.into(),
            url: url.as_str().trim_end_matches('/').to_string(),
            key,
            ..Default::default()
        };
        if !page.form.sync {
            if model.trim().is_empty() {
                source.discover(page.title)?
            } else {
                source.models.insert(model.trim().into(), page.title.into());
            }
        } else if let Some(root) = source.url.strip_suffix("/v1") {
            source.url = root.into()
        }
        Ok(source)
    }
    fn discover(&mut self, title: &str) -> Result<()> {
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(20))
            .build()?;
        let req = if self.kind == "anthropic" {
            client
                .get(format!("{}/v1/models", self.url))
                .header("x-api-key", &self.key)
                .header("anthropic-version", "2023-06-01")
        } else {
            client
                .get(format!("{}/models", self.url))
                .bearer_auth(&self.key)
        };
        let mut bytes = vec![];
        req.send()?
            .error_for_status()?
            .take(8 << 20)
            .read_to_end(&mut bytes)?;
        let body: Value = serde_json::from_slice(&bytes)?;
        let mut models = BTreeMap::new();
        let mut labels = BTreeMap::new();
        for entry in body["data"].as_array().context("无法获取模型，请手填 ID")? {
            if let Some(id) = entry["id"].as_str().filter(|id| !id.is_empty()) {
                models.insert(id.into(), title.into());
                if let Some(label) = entry["display_name"].as_str() {
                    labels.insert(id.into(), label.into());
                }
            }
        }
        ensure!(!models.is_empty(), "没有可用模型，请手填 ID");
        self.models = models;
        self.labels = labels;
        Ok(())
    }
    pub fn refresh(&mut self) -> Result<String> {
        ensure!(self.kind == "magpie", "仅 Magpie 支持同步");
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(90))
            .build()?;
        let get = |path: &str, tag: &str| -> Result<Option<(Value, String)>> {
            let mut req = client
                .get(format!("{}/v1/{path}", self.url))
                .bearer_auth(&self.key);
            if !tag.is_empty() {
                req = req.header(IF_NONE_MATCH, tag)
            }
            let response = req.send()?;
            if response.status() == 304 && !tag.is_empty() {
                return Ok(None);
            }
            ensure!(
                response.status().is_success(),
                "{path}：HTTP {}，请检查密钥权限和地址",
                response.status()
            );
            let etag = response
                .headers()
                .get(ETAG)
                .and_then(|value| value.to_str().ok())
                .unwrap_or("")
                .to_string();
            let mut data = vec![];
            response.take((48 << 20) + 1).read_to_end(&mut data)?;
            ensure!(data.len() <= 48 << 20, "响应过大");
            Ok(Some((serde_json::from_slice(&data)?, etag)))
        };
        let (models, _) = get("models", "")?.context("模型列表为空")?;
        let mut catalog = BTreeMap::new();
        let mut labels = BTreeMap::new();
        for item in models["data"].as_array().context("模型列表格式错误")? {
            let id = item["id"].as_str().context("缺少模型 ID")?;
            if let Some(label) = item["display_name"].as_str() {
                labels.insert(id.to_owned(), label.to_owned());
            }
            catalog.insert(
                id.to_owned(),
                item["owned_by"]
                    .as_str()
                    .filter(|owner| !owner.is_empty())
                    .or_else(|| id.split_once('/').map(|pair| pair.0))
                    .unwrap_or("Magpie")
                    .to_owned(),
            );
        }
        let mut servers = BTreeMap::new();
        if !self.skip_mcp {
            let (body, _) = get("magpie/mcp", "")?.context("MCP 格式错误")?;
            ensure!(body.get("servers").is_some(), "缺少 servers");
            for group in ["servers", "signedIn"] {
                ensure!(
                    body[group].is_null() || body[group].is_array(),
                    "MCP 列表格式错误"
                );
                for entry in body[group].as_array().into_iter().flatten() {
                    let name = entry["name"].as_str().context("缺少 MCP 名称")?;
                    let path = entry["path"].as_str().context("缺少 MCP 路径")?;
                    ensure!(
                        path.starts_with("/mcp/") && !path.contains("..") && !path.contains('\\'),
                        "MCP 路径无效"
                    );
                    servers.insert(name.into(), format!("{}{path}", self.url));
                }
            }
        }
        if !self.skip_library
            && let Some((bundle, tag)) = get("magpie/library", &self.tag)?
        {
            ensure!(
                bundle
                    .get("skills")
                    .is_some_and(|skills| skills.is_array() || skills.is_null()),
                "技能列表格式错误"
            );
            let mut skills = BTreeMap::new();
            for entry in bundle["skills"].as_array().into_iter().flatten() {
                let name = entry["name"].as_str().context("缺少技能名")?;
                if entry["files"].is_object() {
                    skills.insert(name.into(), serde_json::from_value(entry["files"].clone())?);
                }
            }
            self.prompts =
                serde_json::from_value::<Option<_>>(bundle["texts"].clone())?.unwrap_or_default();
            self.skills = skills;
            self.tag = tag;
        }
        self.models = catalog;
        self.labels = labels;
        self.mcp = servers;
        Ok(format!(
            "已同步 {} 个模型、{} 个技能、{} 个 MCP、{} 组提示词",
            self.models.len(),
            self.skills.len(),
            self.mcp.len(),
            self.prompts.len()
        ))
    }
}
