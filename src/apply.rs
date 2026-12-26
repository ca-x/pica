use super::*;
use serde_json::json;
use toml_edit::{DocumentMut, Item, Table, value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assignment {
    Available,
    Assigned,
    UpdateAvailable,
    Local,
}

#[derive(Debug)]
struct ExistingServer;
impl std::fmt::Display for ExistingServer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("已保留同名 MCP")
    }
}
impl std::error::Error for ExistingServer {}

pub(crate) fn object<'data>(data: &'data mut Value, key: &str) -> Result<&'data mut Value> {
    ensure!(data.is_object(), "配置不是 JSON 对象");
    if data.get(key).is_none() {
        data[key] = json!({})
    }
    ensure!(data[key].is_object(), "{key} 不是对象");
    Ok(&mut data[key])
}
fn table<'data>(doc: &'data mut DocumentMut, key: &str) -> Result<&'data mut Table> {
    doc.as_table_mut()
        .entry(key)
        .or_insert(Item::Table(Table::new()))
        .as_table_mut()
        .context("配置表格式不兼容")
}
pub(crate) fn folder(agent: &str) -> Result<&'static str> {
    let plugin = agents::get(agent)?;
    ensure!(plugin.skills, "此 Agent 未适配技能目录");
    Ok(match plugin.id {
        "craftagents" | "tuanjie-cowork" | "openbot" | "bub" | "goose" => ".agents",
        _ => plugin.dir,
    })
}
pub fn local(root: &Path, agent: &str) -> Result<Vec<String>> {
    let dir = root.join(folder(agent)?).join("skills");
    if !dir.try_exists()? {
        return Ok(vec![]);
    }
    let mut names = vec![];
    for item in fs::read_dir(dir)? {
        let item = item?;
        if item.path().join("SKILL.md").is_file() {
            names.push(item.file_name().to_string_lossy().into_owned())
        }
    }
    names.sort();
    Ok(names)
}
pub fn copy_skill(root: &Path, from: &str, to: &str, id: &str) -> Result<String> {
    valid(id)?;
    let source = root.join(folder(from)?).join("skills").join(id);
    let base = root.join(folder(to)?).join("skills");
    let target = base.join(id);
    ensure!(
        source.is_dir() && !source.is_symlink() && source.join("SKILL.md").is_file(),
        "请选择包含 SKILL.md 的本地目录"
    );
    ensure!(
        !target.try_exists()? && !target.is_symlink(),
        "已保留目标 Agent 的同名技能"
    );
    fs::create_dir_all(&base)?;
    let staging = tempfile::tempdir_in(&base)?;
    let mut pending = vec![(source, staging.path().to_path_buf())];
    let mut remaining = 64_u64 << 20;
    let mut entries = 0;
    while let Some((input, output)) = pending.pop() {
        for item in fs::read_dir(input)? {
            let item = item?;
            entries += 1;
            ensure!(entries <= 4096, "技能文件过多");
            let dest = output.join(item.file_name());
            let kind = item.file_type()?;
            if kind.is_dir() {
                fs::create_dir(&dest)?;
                pending.push((item.path(), dest));
            } else {
                ensure!(kind.is_file(), "不复制符号链接或特殊文件");
                remaining = remaining
                    .checked_sub(item.metadata()?.len())
                    .context("技能超过 64 MiB")?;
                fs::copy(item.path(), dest)?;
            }
        }
    }
    fs::rename(staging.path(), &target)?;
    Ok(format!("已复制 {id} 到 {to}，不会上传或同步覆盖"))
}
/// Whether a skill install writes a private copy or a shared symbolic link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LinkMode {
    Copy,
    Link,
}

fn valid_model_id(id: &str) -> bool {
    !id.is_empty() && id.trim() == id && !id.contains(char::is_control)
}

impl Source {
    fn catalog_name<'a>(&'a self, id: &'a str) -> &'a str {
        self.labels
            .get(id)
            .map(|label| label.trim())
            .filter(|name| !name.is_empty() && !name.contains(char::is_control))
            .unwrap_or(id)
    }

    /// Only the active source is reachable through the credentials written to the agent.
    pub(crate) fn catalog(&self) -> impl Iterator<Item = (&str, &str)> {
        self.models
            .keys()
            .map(String::as_str)
            .filter(|id| valid_model_id(id))
            .map(|id| (id, self.catalog_name(id)))
    }

    pub(crate) fn selected_first<'a>(
        &'a self,
        selected: &'a str,
    ) -> impl Iterator<Item = (&'a str, &'a str)> {
        std::iter::once((selected, self.catalog_name(selected)))
            .chain(self.catalog().filter(move |(id, _)| *id != selected))
    }

    pub(crate) fn sync_model_map(&self, provider: &mut Value, named: bool) -> Result<()> {
        let models = object(provider, "models")?;
        models
            .as_object_mut()
            .context("models 不是对象")?
            .retain(|key, _| self.models.contains_key(key) && valid_model_id(key));
        for (slug, name) in self.catalog() {
            let model = object(models, slug)?;
            if named && (model.get("name").is_none() || model["name"] == slug) {
                model["name"] = json!(name);
            }
        }
        Ok(())
    }

    pub(crate) fn opencode_sdk(&self) -> &'static str {
        match self.kind.as_str() {
            "chat" => "@ai-sdk/openai-compatible",
            "anthropic" => "@ai-sdk/anthropic",
            "gemini" => "@ai-sdk/google",
            _ => "@ai-sdk/openai",
        }
    }

    pub fn assignment(&self, root: &Path, agent: &str, kind: &str, id: &str) -> Result<Assignment> {
        valid(id)?;
        if kind == "skill" {
            return self.skill_status(root, agent, id);
        }
        ensure!(kind == "mcp", "请选择 skill 或 mcp");
        match self.preview(root, agent, "mcp", id) {
            Ok(_) => Ok(Assignment::Available),
            Err(error) if error.is::<ExistingServer>() => {
                Ok(if self.preview(root, agent, "remove-mcp", id).is_ok() {
                    Assignment::Assigned
                } else {
                    Assignment::Local
                })
            }
            Err(error) => Err(error),
        }
    }
    pub fn apply(&self, root: &Path, agent: &str, kind: &str, id: &str) -> Result<String> {
        if matches!(
            kind,
            "skill"
                | "update-skill"
                | "remove-skill"
                | "adopt-skill"
                | "replace-skill"
                | "delete-local-skill"
        ) {
            let mode = if matches!(kind, "skill" | "update-skill" | "replace-skill")
                && crate::Preferences::load(root)?.link_skills
                && crate::symlinks_available(root)
            {
                LinkMode::Link
            } else {
                LinkMode::Copy
            };
            return self.manage_skill(root, agent, id, kind, mode);
        }
        agents::save_all(&self.changes(root, agent, kind, id)?)
    }

    pub(crate) fn apply_skill(
        &self,
        root: &Path,
        agent: &str,
        id: &str,
        kind: &str,
        mode: LinkMode,
    ) -> Result<String> {
        self.manage_skill(root, agent, id, kind, mode)
    }
    pub fn changes(
        &self,
        root: &Path,
        agent: &str,
        kind: &str,
        id: &str,
    ) -> Result<Vec<agents::Change>> {
        if kind == "model" {
            return self.model_changes(root, agent, id, None);
        }
        Ok(vec![self.preview(root, agent, kind, id)?])
    }

    /// A form edits the options before generating dependent files. Keep even an
    /// unchanged catalog in its snapshot so a later selection can safely update it.
    pub fn model_changes(
        &self,
        root: &Path,
        agent: &str,
        id: &str,
        edit_options: Option<&agents::OptionsEdit<'_>>,
    ) -> Result<Vec<agents::Change>> {
        let plugin = agents::get(agent)?;
        let mut changes = vec![self.preview(root, agent, "model", id)?];
        plugins::profiles::companions(&mut changes, plugin, root, self, id)?;
        if let Some(extra) = plugins::defaults::companion(plugin, root, id, self)? {
            changes.push(extra);
        }
        if let Some(edit) = edit_options {
            let path = plugin.path(root, plugin.option_file())?;
            let index = changes
                .iter()
                .position(|file| file.0 == path)
                .context("没有模型设置文件")?;
            changes.swap(0, index);
            changes[0].2 = edit(std::str::from_utf8(&changes[0].2)?)?.into_bytes();
        }
        if let Some(extra) =
            plugins::codex::catalog_change(plugin, self, id, &changes[0].0, &changes[0].2)?
            && (edit_options.is_some() || extra.1 != extra.2)
        {
            changes.push(extra);
        }
        Ok(changes)
    }
    pub fn preview(
        &self,
        root: &Path,
        agent: &str,
        kind: &str,
        id: &str,
    ) -> Result<(PathBuf, Vec<u8>, Vec<u8>)> {
        let plugin = agents::get(agent)?;
        let detach = kind == "remove-mcp";
        if kind == "prompt" {
            let file = plugin.instructions().context("该 Agent 不支持全局提示词")?;
            let path = root.join(plugin.dir).join(file);
            let original = read(&path)?;
            let mut content = std::str::from_utf8(&original)?.to_owned();
            let prompt = self.prompts.get(id).context("提示词不存在")?.trim();
            ensure!(
                !prompt.is_empty() && !prompt.contains('\0'),
                "提示词为空或含无效字符"
            );
            if !content.trim_end().ends_with(prompt) {
                if !content.is_empty() {
                    content.push_str("\n\n")
                }
                content.push_str(prompt);
                content.push('\n');
            }
            return Ok((path, original, content.into_bytes()));
        }
        let model = kind == "model";
        let endpoint = if model {
            ensure!(self.models.contains_key(id), "找不到模型");
            ensure!(valid_model_id(id), "无效的模型 ID");
            plugin.model_endpoint(self)?
        } else {
            ensure!(
                kind == "mcp" || detach,
                "请选择 model、skill、prompt、mcp 或 remove-mcp"
            );
            ensure!(!plugin.mcp.is_empty(), "未适配此 Agent 的 MCP 自动写入");
            valid(id)?;
            self.mcp.get(id).context("找不到 MCP")?.clone()
        };
        if model && plugin.model == "gemini" {
            let path = plugin.path(root, 1)?;
            let original = read(&path)?;
            let updated = plugins::defaults::patch_env(
                std::str::from_utf8(&original)?,
                &[
                    ("GOOGLE_GEMINI_BASE_URL", &self.url),
                    ("GEMINI_API_KEY", &self.key),
                    ("GEMINI_MODEL", id),
                ],
            )?;
            return Ok((path, original, updated.into_bytes()));
        }
        let path = if model {
            plugin.path(root, 0)?
        } else {
            plugin.mcp_path(root)?
        };
        if plugin.model == "opencode" && plugin.path(root, 1)?.exists() {
            anyhow::bail!(
                "已有 {}，请在 Agent 页手动编辑，避免覆盖注释",
                plugin.files[1]
            )
        }
        let original = read(&path)?;
        if model && plugin.model == "dsh" {
            let updated = plugins::profiles::dsh(&original, &endpoint, self, id)?;
            return Ok((path, original, updated));
        }
        let name = format!("pica-{id}");
        let auth = format!("Bearer {}", self.key);
        let updated = if model && plugin.model == "vscode" {
            let mut groups: Vec<Value> = if original.is_empty() {
                vec![]
            } else {
                serde_json::from_slice(&original)
                    .context("存在 JSONC 注释，请手动编辑以保留注释")?
            };
            let group = json!({"name":"Pica","vendor":"customendpoint","apiType":"chat-completions","models":[{"id":id,"name":id,"url":format!("{endpoint}/chat/completions"),"toolCalling":true,"contextWindow":128000,"maxOutputTokens":8192,"requestHeaders":{"Authorization":auth}}]});
            if let Some(existing) = groups.iter_mut().find(|item| item["name"] == "Pica") {
                ensure!(
                    existing["vendor"] == "customendpoint"
                        && existing["apiType"] == "chat-completions",
                    "已有不同类型的 Pica 模型组，请手动编辑"
                );
                let models = existing["models"]
                    .as_array_mut()
                    .context("Pica 模型组格式错误")?;
                let next = &group["models"][0];
                if let Some(current) = models.iter_mut().find(|model| model["id"] == id) {
                    current["url"] = next["url"].clone();
                    object(current, "requestHeaders")?["Authorization"] =
                        next["requestHeaders"]["Authorization"].clone();
                } else {
                    models.push(next.clone());
                }
            } else {
                groups.push(group)
            }
            serde_json::to_vec_pretty(&groups)?
        } else if path.extension().is_some_and(|ext| ext == "toml") {
            let mut doc = std::str::from_utf8(&original)?
                .parse::<DocumentMut>()
                .map_err(|_| anyhow::anyhow!("无法解析 TOML"))?;
            if model {
                plugins::toml_models::merge(
                    &mut doc,
                    plugin.model,
                    id,
                    &endpoint,
                    &self.key,
                    &self.kind,
                    path.parent().context("配置路径无效")?,
                )?;
            } else {
                let servers = table(&mut doc, "mcp_servers")?;
                let mut server = Table::new();
                server["url"] = value(endpoint);
                let mut headers = Table::new();
                headers["Authorization"] = value(auth);
                server[if plugin.mcp == "grok" {
                    "headers"
                } else {
                    "http_headers"
                }] = Item::Table(headers);
                if detach {
                    let current = servers
                        .get(&name)
                        .and_then(Item::as_table)
                        .context("未分配该 MCP")?;
                    let header = if plugin.mcp == "grok" {
                        "headers"
                    } else {
                        "http_headers"
                    };
                    ensure!(
                        current.len() == 2
                            && current.get("url").and_then(Item::as_str) == server["url"].as_str()
                            && current.get(header).and_then(Item::as_table).is_some_and(
                                |headers| headers.len() == 1
                                    && headers.get("Authorization").and_then(Item::as_str)
                                        == server[header]["Authorization"].as_str()
                            ),
                        "MCP 配置与来源不一致，已保留"
                    );
                    servers.remove(&name);
                } else {
                    ensure!(!servers.contains_key(&name), ExistingServer);
                    servers[&name] = Item::Table(server);
                }
            }
            doc.to_string().into_bytes()
        } else {
            let yaml = path
                .extension()
                .is_some_and(|ext| ext == "yaml" || ext == "yml");
            let mut doc = if original.is_empty() {
                json!({})
            } else if yaml {
                serde_yaml::from_slice(&original).map_err(|_| anyhow::anyhow!("无法解析 YAML"))?
            } else {
                serde_json::from_slice(&original)?
            };
            ensure!(
                doc.is_object() || model && plugin.model == "buddy" && doc.is_array(),
                "配置根节点必须是对象"
            );
            if model && !matches!(plugin.model, "opencode" | "claude") {
                plugins::models::merge(&mut doc, plugin, &endpoint, self, id)?;
            } else if !model {
                let servers = match plugin.mcp {
                    "zcode" | "openclaw" => object(object(&mut doc, "mcp")?, "servers")?,
                    "zed" => object(&mut doc, "context_servers")?,
                    "goose" => object(&mut doc, "extensions")?,
                    "vscode" => object(&mut doc, "servers")?,
                    "remote" | "crush" => object(&mut doc, "mcp")?,
                    "hermes" => object(&mut doc, "mcp_servers")?,
                    _ => object(&mut doc, "mcpServers")?,
                };
                let mut server = match plugin.mcp {
                    "cline" => json!({"transport":{"type":"streamableHttp","url":endpoint}}),
                    "antigravity" => json!({"serverUrl":endpoint}),
                    "gemini" => json!({"httpUrl":endpoint}),
                    "hermes" | "url" | "zed" => json!({"url":endpoint}),
                    "openclaw" => json!({"url":endpoint,"transport":"streamable-http"}),
                    "goose" => {
                        json!({"uri":endpoint,"enabled":true,"name":name,"type":"streamable_http"})
                    }
                    "commandcode" => json!({"url":endpoint,"enabled":true,"transport":"http"}),
                    "remote" => json!({"type":"remote","url":endpoint}),
                    "transport" => json!({"transport":"http","url":endpoint}),
                    _ => json!({"type":"http","url":endpoint}),
                };
                let connection = if plugin.mcp == "cline" {
                    &mut server["transport"]
                } else {
                    &mut server
                };
                connection["headers"] = json!({"Authorization":auth});
                if detach {
                    ensure!(
                        servers.get(&name) == Some(&server),
                        "MCP 未分配或已修改，已保留"
                    );
                    servers
                        .as_object_mut()
                        .context("无效的 MCP 配置")?
                        .remove(&name);
                } else {
                    ensure!(servers.get(&name).is_none(), ExistingServer);
                    servers[name] = server;
                }
            } else if plugin.model == "opencode" {
                let npm = self.opencode_sdk();
                let provider = object(object(&mut doc, "provider")?, "pica")?;
                if provider["options"]["baseURL"] != endpoint || provider["npm"] != npm {
                    provider["models"] = json!({})
                }
                provider["npm"] = json!(npm);
                provider["name"] = json!("Pica");
                let options = object(provider, "options")?;
                options["baseURL"] = json!(endpoint);
                options["apiKey"] = json!(self.key);
                self.sync_model_map(provider, true)?;
                doc["model"] = json!(format!("pica/{id}"));
            } else {
                let env = object(&mut doc, "env")?;
                env["ANTHROPIC_BASE_URL"] = json!(endpoint);
                env["ANTHROPIC_AUTH_TOKEN"] = json!(self.key);
                env["ANTHROPIC_MODEL"] = json!(id);
                env.as_object_mut()
                    .context("env 不是对象")?
                    .remove("ANTHROPIC_API_KEY");
                doc["model"] = json!(id);
            }
            if yaml {
                serde_yaml::to_string(&doc)?.into_bytes()
            } else {
                serde_json::to_vec_pretty(&doc)?
            }
        };
        Ok((path, original, updated))
    }
}
