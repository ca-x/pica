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
        let fields = self.form.fields;
        let (mut source, same) = self.prepare(store, &input, replace)?;
        if source.discovered {
            source.discover(self.title)?;
        }
        let caps = input.capabilities.unwrap_or_default();
        if same.is_some_and(|old| old.sync_enabled()) && input.capabilities.is_none() && replace {
            anyhow::bail!("请先重新检测同步能力，避免丢失已同步的资源");
        }
        source.capabilities = Some(caps);
        source.skip_mcp = input.skip_mcp || !caps.mcp;
        source.skip_library = input.skip_library || !caps.library;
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

    fn prepare<'a>(
        self,
        store: &'a Store,
        input: &Connection,
        replace: bool,
    ) -> Result<(Source, Option<&'a Source>)> {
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
            input.key.clone()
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
        let mut source = Source::local(self, &input.address, key, &input.model)?;
        if let Some(old) = same {
            source.favicon.clone_from(&old.favicon);
        }
        Ok((source, same))
    }

    pub fn save_local(
        self,
        store: &mut Store,
        input: Connection,
        replace: bool,
        auto: bool,
    ) -> Result<()> {
        let (mut source, same) = self.prepare(store, &input, replace)?;
        source.auto_resources = auto;
        source.skip_mcp = !auto;
        source.skip_library = !auto;
        source.capabilities = Some(Capabilities::default());
        if let Some(old) = same.filter(|old| old.key == source.key) {
            if source.kind == "magpie" || source.discovered && old.discovered {
                source.models.clone_from(&old.models);
                source.labels.clone_from(&old.labels);
            }
            if auto {
                source.capabilities = old.capabilities;
                source.mcp.clone_from(&old.mcp);
                source.skills.clone_from(&old.skills);
                source.prompts.clone_from(&old.prompts);
                source.tag.clone_from(&old.tag);
            }
        }
        store
            .favorites
            .retain(|(name, model)| name != &input.name || source.models.contains_key(model));
        store.sources.insert(input.name, source);
        Ok(())
    }

    pub fn initialize(self, source: &mut Source) -> Result<()> {
        std::thread::scope(|scope| {
            let mut icon = Source {
                url: source.url.clone(),
                ..Default::default()
            };
            let fetch = scope.spawn(move || icon.fetch_icon().map(|()| icon.favicon));
            let mut models = Source::credentials(self, &source.url, source.key.clone())?;
            let discover = source.discovered;
            let catalog = scope.spawn(move || -> Result<_> {
                if models.kind == "magpie" {
                    return models
                        .magpie_catalog(&Source::resource_client(20)?)
                        .map(Some);
                }
                if discover {
                    models.discover(self.title)?;
                    return Ok(Some((models.models, models.labels)));
                }
                Ok(None)
            });
            if source.auto_resources {
                source.sync_available()?;
            }
            if let Ok(bytes) = fetch.join().unwrap() {
                source.favicon = bytes;
            }
            if let Some((models, labels)) = catalog.join().unwrap()? {
                source.models = models;
                source.labels = labels;
            }
            Ok(())
        })
    }
}
