pub mod agents;
mod api;
mod apply;
pub mod management;
pub mod online;
mod resources;
pub mod search;
mod skills;
pub use resources::Capabilities;
pub use skills::{SkillBatch, SkillOperation, symlinks_available};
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
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub sync_minutes: u16,
    pub link_skills: bool,
    pub auto_update_skills: bool,
    pub close_action: CloseAction,
    pub english: bool,
    pub theme: Theme,
    pub omarchy: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            sync_minutes: 5,
            link_skills: false,
            auto_update_skills: false,
            close_action: CloseAction::default(),
            english: false,
            theme: Theme::default(),
            omarchy: false,
        }
    }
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
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub library: BTreeMap<String, Source>,
    pub sources: BTreeMap<String, Source>,
    #[serde(default)]
    pub favorites: std::collections::BTreeSet<(String, String)>,
}
#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Source {
    #[serde(default)]
    pub auto_resources: bool,
    #[serde(default)]
    pub discovered: bool,
    #[serde(default)]
    pub capabilities: Option<Capabilities>,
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
pub(crate) fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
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
        lock.lock().context("无法获取提供商配置写锁")?;
        let mut store = Self::load(root)?;
        let message = operation(&mut store)?;
        write(&state(root), &serde_json::to_vec(&store)?)?;
        Ok(message)
    }
    /// Refresh a snapshot, then merge results only for providers that have not changed.
    pub fn sync_at(
        root: &Path,
        name: Option<&str>,
        english: bool,
        before_write: impl FnOnce() -> Result<()>,
    ) -> Result<String> {
        let original = Self::load(root)?;
        let mut updated = Self {
            sources: original.sources.clone(),
            ..Self::default()
        };
        let message = match name {
            Some(name) => updated.refresh_source_lang(name, english)?,
            None => updated.sync_lang(english)?,
        };
        let message = Self::change(root, |current| {
            before_write()?;
            for (name, provider) in updated.sources {
                if current.sources.get(&name) == original.sources.get(&name)
                    && current.sources.contains_key(&name)
                {
                    current.sources.insert(name, provider);
                }
            }
            Ok(message)
        })?;
        if name.is_some() {
            return Ok(message);
        }
        let updated = Self::load(root)?.auto_update_skills(root, english)?;
        if updated.is_empty() {
            Ok(message)
        } else {
            Ok(format!("{message} · {updated}"))
        }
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
        self.refresh_source_lang(name, false)
    }
    pub fn refresh_source_lang(&mut self, name: &str, english: bool) -> Result<String> {
        let source = self.sources.get_mut(name).context("来源不存在")?;
        if source.kind == "magpie" {
            return source.refresh_lang(english);
        }
        source.refresh_catalog(name)?;
        if english {
            Ok(format!("{name}: fetched {} models", source.models.len()))
        } else {
            Ok(format!("{name}：已获取 {} 个模型", source.models.len()))
        }
    }
    pub fn sync(&mut self) -> Result<String> {
        self.sync_lang(false)
    }
    pub fn sync_lang(&mut self, english: bool) -> Result<String> {
        let mut results = vec![];
        let mut succeeded = false;
        for (name, source) in &mut self.sources {
            if source.can_sync() {
                let result = if source.discovered && source.kind != "magpie" {
                    source
                        .refresh_catalog(name)
                        .map(|()| source.sync_report(english))
                } else {
                    source.refresh_lang(english)
                };
                match result {
                    Ok(message) => {
                        succeeded = true;
                        results.push(if english {
                            format!("{name}: {message}")
                        } else {
                            format!("{name}：{message}")
                        })
                    }
                    Err(err) if english => {
                        results.push(format!("{name}: sync failed, cache retained: {err}"))
                    }
                    Err(err) => results.push(format!("{name} 同步失败，保留缓存：{err:#}")),
                }
            }
        }
        ensure!(
            !results.is_empty(),
            if english {
                "No sources enabled for sync"
            } else {
                "尚未启用来源同步"
            }
        );
        ensure!(succeeded, "{}", results.join("\n"));
        Ok(results.join("\n"))
    }
}
impl Source {
    pub fn can_sync(&self) -> bool {
        self.kind == "magpie" || self.discovered || self.sync_enabled()
    }
    fn refresh_catalog(&mut self, name: &str) -> Result<()> {
        let models = std::mem::take(&mut self.models);
        let labels = std::mem::take(&mut self.labels);
        let title = models.values().next().map_or(name, String::as_str);
        let result = self.discover(title).and_then(|()| {
            if self.sync_enabled() {
                self.refresh_resources(&Self::resource_client(90)?)?;
            }
            Ok(())
        });
        if let Err(error) = result {
            self.models = models;
            self.labels = labels;
            return Err(error);
        }
        self.discovered = true;
        Ok(())
    }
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
        let mut source = Self::local(page, address, key, model)?;
        if source.discovered {
            source.discover(page.title)?;
        }
        Ok(source)
    }
    fn local(page: plugins::Page, address: &str, key: String, model: &str) -> Result<Self> {
        let mut source = Self::credentials(page, address, key)?;
        if page.form.fields.contains(&plugins::Field::Model) {
            if model.trim().is_empty() {
                source.discovered = true;
            } else {
                let mut id = model.trim();
                if page.protocol == "gemini" {
                    id = id.strip_prefix("models/").unwrap_or(id);
                }
                ensure!(
                    !id.is_empty() && !id.chars().any(char::is_control),
                    "模型 ID 无效"
                );
                source.models.insert(id.into(), page.title.into());
            }
        }
        Ok(source)
    }
    pub(crate) fn credentials(page: plugins::Page, address: &str, key: String) -> Result<Self> {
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
        if page.protocol == "gemini"
            && let Some(root) = source
                .url
                .strip_suffix("/v1beta")
                .or_else(|| source.url.strip_suffix("/v1"))
        {
            source.url = root.into()
        } else if page.protocol == "magpie"
            && let Some(root) = source.url.strip_suffix("/v1")
        {
            source.url = root.into()
        }
        Ok(source)
    }
    fn discover(&mut self, title: &str) -> Result<()> {
        if self.kind == "gemini" {
            return self.discover_gemini(&Self::resource_client(20)?, title);
        }
        self.discover_api(title)
    }
    pub fn refresh(&mut self) -> Result<String> {
        self.refresh_lang(false)
    }
    fn refresh_lang(&mut self, english: bool) -> Result<String> {
        let client = Self::resource_client(90)?;
        if self.kind != "magpie" {
            ensure!(self.sync_enabled(), "请先探测并启用资源同步");
            self.refresh_resources(&client)?;
            return Ok(self.sync_report(english));
        }
        let (catalog, labels) = self.magpie_catalog(&client)?;
        self.refresh_resources(&client)?;
        self.models = catalog;
        self.labels = labels;
        Ok(self.sync_report(english))
    }
    fn magpie_catalog(
        &self,
        client: &Client,
    ) -> Result<(BTreeMap<String, String>, BTreeMap<String, String>)> {
        let (models, _) = self
            .resource(client, "models", "")?
            .context("模型列表为空")?;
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
        Ok((catalog, labels))
    }
    fn sync_report(&self, english: bool) -> String {
        if english {
            return format!(
                "Synced {} models, {} skills, {} MCP servers, {} prompts",
                self.models.len(),
                self.skills.len(),
                self.mcp.len(),
                self.prompts.len()
            );
        }
        format!(
            "已同步 {} 个模型、{} 个技能、{} 个 MCP、{} 组提示词",
            self.models.len(),
            self.skills.len(),
            self.mcp.len(),
            self.prompts.len()
        )
    }
}
