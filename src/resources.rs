use super::*;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub mcp: bool,
    pub library: bool,
}

#[derive(Default)]
struct Library {
    skills: BTreeMap<String, BTreeMap<String, String>>,
    prompts: BTreeMap<String, String>,
    tag: String,
}

impl Source {
    pub fn sync_enabled(&self) -> bool {
        let caps = self.capabilities.unwrap_or(Capabilities {
            mcp: self.kind == "magpie",
            library: self.kind == "magpie",
        });
        self.auto_resources || caps.mcp && !self.skip_mcp || caps.library && !self.skip_library
    }

    fn resource_root(&self) -> &str {
        self.url.strip_suffix("/v1").unwrap_or(&self.url)
    }

    pub(super) fn resource_client(seconds: u64) -> Result<Client> {
        Ok(Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(seconds))
            .build()?)
    }

    pub(super) fn resource(
        &self,
        client: &Client,
        path: &str,
        tag: &str,
    ) -> Result<Option<(Value, String)>> {
        let mut request = client
            .get(format!("{}/v1/{path}", self.resource_root()))
            .bearer_auth(&self.key);
        if !tag.is_empty() {
            request = request.header(IF_NONE_MATCH, tag);
        }
        let response = request.send()?;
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
            .unwrap_or_default()
            .to_owned();
        let mut bytes = Vec::new();
        response.take((48 << 20) + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 48 << 20, "响应过大");
        Ok(Some((serde_json::from_slice(&bytes)?, etag)))
    }

    fn servers(&self, client: &Client) -> Result<BTreeMap<String, String>> {
        let (body, _) = self
            .resource(client, "magpie/mcp", "")?
            .context("缺少 MCP 列表")?;
        ensure!(body.get("servers").is_some(), "缺少 servers");
        let mut servers = BTreeMap::new();
        for group in ["servers", "signedIn"] {
            ensure!(
                body[group].is_null() || body[group].is_array(),
                "MCP 列表格式错误"
            );
            for entry in body[group].as_array().into_iter().flatten() {
                let name = entry["name"].as_str().context("缺少 MCP 名称")?;
                let path = entry["path"].as_str().context("缺少 MCP 路径")?;
                ensure!(
                    path.starts_with("/mcp/")
                        && !path.contains("..")
                        && !path.contains(['\\', '?', '#'])
                        && !path.to_ascii_lowercase().contains("%2e"),
                    "MCP 路径无效"
                );
                servers.insert(name.into(), format!("{}{path}", self.resource_root()));
            }
        }
        Ok(servers)
    }

    fn library(&self, client: &Client, tag: &str) -> Result<Option<Library>> {
        let Some((bundle, tag)) = self.resource(client, "magpie/library", tag)? else {
            return Ok(None);
        };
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
        let prompts =
            serde_json::from_value::<Option<_>>(bundle["texts"].clone())?.unwrap_or_default();
        Ok(Some(Library {
            skills,
            prompts,
            tag,
        }))
    }

    pub fn probe_resources(&self) -> Result<Capabilities> {
        let client = Self::resource_client(15)?;
        let mcp = self.servers(&client);
        let library = self.library(&client, "");
        if let (Err(first), Err(second)) = (&mcp, &library) {
            anyhow::bail!("MCP: {first} · Skills: {second}");
        }
        Ok(Capabilities {
            mcp: mcp.is_ok(),
            library: library.is_ok(),
        })
    }

    pub fn configure_resources(
        &mut self,
        caps: Capabilities,
        mcp: bool,
        library: bool,
    ) -> Result<()> {
        ensure!(!mcp || caps.mcp, "来源未提供 MCP");
        ensure!(!library || caps.library, "来源未提供技能库");
        let client = Self::resource_client(90)?;
        let auto = std::mem::take(&mut self.auto_resources);
        let previous = (self.capabilities, self.skip_mcp, self.skip_library);
        self.capabilities = Some(caps);
        self.skip_mcp = !mcp;
        self.skip_library = !library;
        if let Err(error) = self.refresh_resources(&client) {
            self.auto_resources = auto;
            (self.capabilities, self.skip_mcp, self.skip_library) = previous;
            return Err(error);
        }
        Ok(())
    }

    pub(super) fn refresh_resources(&mut self, client: &Client) -> Result<()> {
        if self.auto_resources {
            return self.sync_available();
        }
        let servers = if self.skip_mcp {
            BTreeMap::new()
        } else {
            self.servers(client)?
        };
        let library = if self.skip_library {
            Some(Library::default())
        } else {
            self.library(client, &self.tag)?
        };
        if let Some(library) = library {
            self.prompts = library.prompts;
            self.skills = library.skills;
            self.tag = library.tag;
        }
        self.mcp = servers;
        Ok(())
    }

    pub(super) fn sync_available(&mut self) -> Result<()> {
        let client = Self::resource_client(15)?;
        let mut caps = self.capabilities.unwrap_or_default();
        // Optional endpoints are independent. Keep the previous cache on errors.
        let (servers, bundle) = std::thread::scope(|scope| {
            let servers = scope.spawn(|| self.servers(&client));
            let library = self.library(&client, &self.tag);
            (servers.join().unwrap(), library)
        });
        if let Ok(servers) = servers {
            self.mcp = servers;
            caps.mcp = true;
        }
        if let Ok(bundle) = bundle {
            caps.library = true;
            if let Some(library) = bundle {
                self.skills = library.skills;
                self.prompts = library.prompts;
                self.tag = library.tag;
            }
        }
        self.capabilities = Some(caps);
        Ok(())
    }
}
