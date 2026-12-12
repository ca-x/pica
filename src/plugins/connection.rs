use super::Page;
use crate::{Source, Store, valid};
use anyhow::{Context, Result, ensure};

#[derive(Clone, Copy, PartialEq)]
pub enum Field {
    Model,
    Icon,
    Mcp,
    Library,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Form {
    pub fields: &'static [Field],
    pub submit: &'static str,
    pub sync: bool,
}

impl Form {
    pub const API: Self = Self {
        fields: &[Field::Model, Field::Icon],
        submit: "source.save",
        sync: false,
    };
}

#[derive(Default)]
pub struct Connection {
    pub name: String,
    pub address: String,
    pub key: String,
    pub model: String,
    pub fetch_icon: bool,
    pub skip_mcp: bool,
    pub skip_library: bool,
}

impl Page {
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
        ensure!(
            !input.skip_mcp || fields.contains(&Field::Mcp),
            "此插件没有 MCP 同步选项"
        );
        ensure!(
            !input.skip_library || fields.contains(&Field::Library),
            "此插件没有资源库同步选项"
        );
        let mut source = Source::new(self, &input.address, key, &input.model)?;
        source.skip_mcp = input.skip_mcp;
        source.skip_library = input.skip_library;
        if let Some(old) = same {
            source.favicon.clone_from(&old.favicon);
        }
        let status = if self.form.sync {
            source.refresh()?
        } else if input.fetch_icon && source.fetch_icon().is_err() {
            "已保存提供商，未获取到图标".into()
        } else {
            format!("{} · {} 个模型", input.name, source.models.len())
        };
        store
            .favorites
            .retain(|(name, model)| name != &input.name || source.models.contains_key(model));
        store.sources.insert(input.name, source);
        Ok(status)
    }
}
