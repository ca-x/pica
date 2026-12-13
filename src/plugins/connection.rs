use super::Page;
use crate::{Capabilities, Source, Store, valid};
use anyhow::{Context, Result, ensure};

#[derive(Clone, Copy, PartialEq)]
pub enum Field {
    Model,
    Icon,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Form {
    pub fields: &'static [Field],
}

impl Form {
    pub const API: Self = Self {
        fields: &[Field::Model, Field::Icon],
    };
}

#[derive(Default)]
pub struct Connection {
    pub capabilities: Option<Capabilities>,
    pub name: String,
    pub address: String,
    pub key: String,
    pub model: String,
    pub fetch_icon: bool,
    pub skip_mcp: bool,
    pub skip_library: bool,
}

impl Page {
    pub fn probe(
        self,
        store: &Store,
        name: &str,
        address: &str,
        key: String,
    ) -> Result<Capabilities> {
        let key = if key.is_empty() {
            store
                .sources
                .get(name)
                .filter(|source| {
                    source.url == address.trim()
                        && source.icon == self.id
                        && source.kind == self.protocol
                })
                .context("请先输入 API 密钥")?
                .key
                .clone()
        } else {
            key
        };
        Source::credentials(self, address, key)?.probe_resources()
    }

    pub fn save(self, store: &mut Store, input: Connection, replace: bool) -> Result<String> {
        valid(&input.name)?;
        let previous = store.sources.get(&input.name);
        ensure!(
            replace || previous.is_none(),
            "来源已存在，请编辑来源或使用 --replace"
        );
        let same = previous.filter(|source| {
            source.url == input.address.trim()
                && source.icon == self.id
                && source.kind == self.protocol
        });
        let key = if input.key.is_empty() && replace {
            same.context("地址或插件已变更，请重新输入密钥")?
                .key
                .clone()
        } else {
            input.key
        };
        let fields = self.form.fields;
        ensure!(
            input.model.is_empty() || fields.contains(&Field::Model),
            "此插件不接受手动模型"
        );
        ensure!(
            !input.fetch_icon || fields.contains(&Field::Icon),
            "此插件不支持获取图标"
        );
        let mut source = Source::new(self, &input.address, key, &input.model)?;
        let caps = input.capabilities.unwrap_or_default();
        if same.is_some_and(|old| old.sync_enabled()) && input.capabilities.is_none() && replace {
            anyhow::bail!("请先重新检测同步能力，避免丢失已同步的资源");
        }
        source.capabilities = Some(caps);
        source.skip_mcp = input.skip_mcp || !caps.mcp;
        source.skip_library = input.skip_library || !caps.library;
        if let Some(old) = same {
            source.favicon.clone_from(&old.favicon);
        }
        let status = if !fields.contains(&Field::Model) || source.sync_enabled() {
            source.refresh()?
        } else {
            format!("{} · {} 个模型", input.name, source.models.len())
        };
        let status = if input.fetch_icon && source.fetch_icon().is_err() {
            format!("{status}，未获取到图标")
        } else {
            status
        };
        store
            .favorites
            .retain(|(name, model)| name != &input.name || source.models.contains_key(model));
        store.sources.insert(input.name, source);
        Ok(status)
    }
}
