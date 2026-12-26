use super::*;
use rutis::{Ctx, Plugin, host::CtxHost};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq)]
pub struct Agent {
    pub id: &'static str,
    pub title: &'static str,
    pub dir: &'static str,
    pub files: &'static [&'static str],
    pub model: &'static str,
    pub mcp: &'static str,
    pub skills: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelAction {
    Switch,
    Add,
    Export,
    Manual,
}

impl Agent {
    pub fn model_action(self) -> ModelAction {
        match (self.id, self.model) {
            (_, "") => ModelAction::Manual,
            ("infinitary" | "zoo-code", _) => ModelAction::Export,
            (_, "vscode" | "jetbrains" | "zcode" | "tuanjie" | "raycast" | "liveagent")
            | ("workbuddy" | "workbuddy-ai" | "pencil" | "openpencil", _) => ModelAction::Add,
            _ => ModelAction::Switch,
        }
    }
    pub fn skill_dir(self) -> Result<&'static str> {
        crate::apply::folder(self.id)
    }
    pub fn mcp_path(self, root: &Path) -> Result<PathBuf> {
        ensure!(!self.mcp.is_empty(), "未适配此 Agent 的 MCP 自动写入");
        let separate = self.files.len() > 1 && !matches!(self.mcp, "codex" | "remote" | "gemini");
        self.path(root, usize::from(separate))
    }

    pub fn model_endpoint(self, source: &Source) -> Result<String> {
        ensure!(self.accepts(&source.kind), "模型协议不匹配");
        match (self.model, source.kind.as_str()) {
            ("opencode", "anthropic") => return Ok(format!("{}/v1", source.url)),
            ("opencode", "gemini") => return Ok(format!("{}/v1beta", source.url)),
            ("agy", _) => {
                return Ok(source
                    .url
                    .strip_suffix("/v1")
                    .unwrap_or(&source.url)
                    .to_owned());
            }
            _ => {}
        }
        if source.kind == "magpie"
            && !matches!(
                self.model,
                "claude" | "claude-desktop" | "cc-haha" | "mcode" | "zcode" | "gemini" | "agy"
            )
        {
            Ok(format!("{}/v1", source.url))
        } else {
            Ok(source.url.clone())
        }
    }
    pub fn instructions(self) -> Option<&'static str> {
        match self.id {
            "claude" => Some("CLAUDE.md"),
            "copilot" => Some("copilot-instructions.md"),
            "gemini" | "agy" | "antigravity" => Some("GEMINI.md"),
            "dsh" | "ds-bot" | "qoder" | "qoder-cn" => Some("AGENTS.md"),
            "qwen" => Some("QWEN.md"),
            "crush" => Some("CRUSH.md"),
            "hermes" => Some("SOUL.md"),
            "codex" | "opencode" | "mimocode" | "deveco" | "grokbuild" | "kigi" | "pi" | "mu"
            | "droid" | "primeagent" | "omo" | "feynman" | "devin" | "commandcode" => {
                Some("AGENTS.md")
            }
            "atomcode" => Some("ATOMCODE.md"),
            "jcode" => Some("prompt-overlay.md"),
            "kiro" => Some("steering/AGENTS.md"),
            "vibe" | "oi" | "fx" => Some("AGENTS.md"),
            _ => None,
        }
    }
    pub fn path(self, root: &Path, index: usize) -> Result<PathBuf> {
        let file = self.files.get(index).context("该插件没有这个配置文件")?;
        if let Some(relative) = file.strip_prefix("~/") {
            return Ok(root.join(relative));
        }
        let base = if file.starts_with("@/") || self.dir.starts_with("@/") {
            root.join(if cfg!(windows) {
                "AppData/Roaming"
            } else if cfg!(target_os = "macos") {
                "Library/Application Support"
            } else {
                ".config"
            })
            .join(self.dir.strip_prefix("@/").unwrap_or_default())
        } else {
            root.join(self.dir)
        };
        Ok(base.join(file.strip_prefix("@/").unwrap_or(file)))
    }
    pub fn accepts(self, protocol: &str) -> bool {
        match self.model {
            "codex" | "morph" => matches!(protocol, "magpie" | "openai"),
            "jcode" | "miniq" | "ocr" | "nextai" | "openpencil" | "paimon" => {
                matches!(protocol, "magpie" | "chat" | "openai")
            }
            "opencode" | "openclaw" | "pi" | "omp" | "dsh" => {
                matches!(
                    protocol,
                    "magpie" | "openai" | "anthropic" | "chat" | "gemini"
                )
            }
            "qwen" | "buddy" | "vscode" | "nanobot" | "crush" | "jetbrains" | "qoder"
            | "atomcode" | "mothx" => matches!(protocol, "magpie" | "chat"),
            "claude" | "claude-desktop" | "cc-haha" | "zcode" | "mcode" => {
                matches!(protocol, "magpie" | "anthropic")
            }
            "raycast" | "cline" | "snow" | "zoo-code" | "liveagent" => {
                matches!(protocol, "magpie" | "chat")
            }
            "penguin" | "tuanjie" => matches!(protocol, "magpie" | "chat" | "openai"),
            "gemini" => matches!(protocol, "magpie" | "gemini"),
            "agy" => matches!(protocol, "magpie" | "gemini" | "chat"),
            "kimi" if self.id == "kimi" => matches!(
                protocol,
                "magpie" | "openai" | "chat" | "anthropic" | "gemini"
            ),
            "kimi" | "bub" => protocol == "magpie",
            "droid" | "hermes" | "grok" | "copilot" => {
                matches!(protocol, "magpie" | "openai" | "anthropic" | "chat")
            }
            _ => false,
        }
    }
}
struct Adapter<const INDEX: usize>(Agent);
struct Binding<const INDEX: usize>(Agent);
impl<const INDEX: usize> Plugin for Adapter<INDEX> {
    type Deps = ();
    async fn apply(&self, ctx: &Ctx, (): ()) -> rutis::Result {
        ctx.provide(Binding::<INDEX>(self.0))?;
        Ok(())
    }
}
fn load() -> Result<Vec<Agent>> {
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async{
        let ctx=Ctx::root().map_err(|err|anyhow::anyhow!("{err}"))?;
        let mut agents=vec![];
        macro_rules! register {($num:literal,$id:literal,$title:literal,$dir:expr,[$($file:literal),*],$model:literal,$mcp:literal,$skills:literal)=>{{
            let plugin=ctx.plugin(Adapter::<$num>(Agent{id:$id,title:$title,dir:$dir,files:&[$($file),*],model:$model,mcp:$mcp,skills:$skills}));
            (&plugin).await.map_err(|err|anyhow::anyhow!("{err}"))?;
            agents.push(ctx.get::<Binding<$num>>().context("Agent 加载失败")?.0);
        }}}
        register!(0,"codex","Codex",".codex",["config.toml","auth.json"],"codex","codex",true);
        register!(1,"claude","Claude Code",".claude",["settings.json","~/.claude.json"],"claude","http",true);
        register!(2,"opencode","OpenCode",".config/opencode",["opencode.json","opencode.jsonc"],"opencode","remote",true);
        register!(3,"gemini","Gemini CLI",".gemini",["settings.json",".env"],"gemini","gemini",true);
        register!(4,"claude-desktop","Claude Desktop","@/",["Claude-3p/configLibrary/4ca02fbc-add6-4ded-b0c2-68b484edbe35.json","Claude-3p/configLibrary/_meta.json","Claude-3p/claude_desktop_config.json","Claude/claude_desktop_config.json"],"claude-desktop","",false);
        register!(5,"grokbuild","Grok Build",".grok",["config.toml"],"grok","grok",true);
        register!(6,"openclaw","OpenClaw",".openclaw",["openclaw.json"],"openclaw","openclaw",true);
        register!(7,"hermes","Hermes",if cfg!(windows){"AppData/Local/hermes"}else{".hermes"},["config.yaml"],"hermes","hermes",true);
        register!(8,"pi","Pi",".pi/agent",["models.json","mcp.json","settings.json"],"pi","url",true);
        register!(9,"mcode","MiniMax Code",".minimax",["config.yaml","mcp.json"],"mcode","http",true);
        register!(10,"kimi","Kimi Code",".kimi-code",["config.toml","mcp.json"],"kimi","transport",true);
        register!(11,"dsh","DeepSeek Harness",".dsh",["profiles/web/cordis.patch.yml","cordis.patch.yml",".credentials.yaml","profiles/desktop/cordis.patch.yml","profiles/headless/cordis.patch.yml","profiles/acp/cordis.patch.yml",".env"],"dsh","",true);
        register!(12,"agy","Antigravity CLI",".gemini/config",["config.json","mcp_config.json","~/.gemini/antigravity-cli/settings.json"],"agy","antigravity",true);
        register!(13,"omp","Oh My Pi",".omp/agent",["models.yml","mcp.json","config.yml"],"omp","http",true);
        register!(14,"copilot","GitHub Copilot CLI",".copilot",["providers.json","mcp-config.json","settings.json"],"copilot","http",true);
        register!(15,"workbuddy","WorkBuddy",".workbuddy",["models.json","mcp.json"],"buddy","http",true);
        register!(16,"codebuddy","CodeBuddy CLI / IDE",".codebuddy",["models.json",".mcp.json","settings.json","mcp.json"],"buddy","http",true);
        register!(17,"zcode","ZCode 3.14+",".zcode",["v2/provider_config.json","cli/config.json","v2/config.json"],"zcode","zcode",true);
        register!(18,"qoder","Qoder",".qoder",["settings.json"],"qoder","http",true);
        register!(19,"qoder-cn","Qoder 国内版",".qoder-cn",["settings.json"],"qoder","http",true);
        register!(20,"vscode","VS Code","@/Code/User",["chatLanguageModels.json","mcp.json","settings.json"],"vscode","vscode",false);
        register!(21,"vscode-insiders","VS Code Insiders","@/Code - Insiders/User",["chatLanguageModels.json","mcp.json","settings.json"],"vscode","vscode",false);
        register!(22,"vscodium","VSCodium","@/VSCodium/User",["chatLanguageModels.json","mcp.json","settings.json"],"vscode","vscode",false);
        register!(23,"cursor","Cursor",".cursor",["cli-config.json","mcp.json"],"","http",true);
        register!(24,"zed","Zed",if cfg!(windows){"@/Zed"}else{".config/zed"},["settings.json"],"","zed",false);
        register!(25,"air","JetBrains Air","@/JetBrains/Air",["acp.json"],"","",false);
        register!(26,"air-ide","JetBrains AI Assistant",".jetbrains",["acp.json"],"","",false);
        register!(27,"copilot-jetbrains","Copilot for JetBrains",if cfg!(windows){"AppData/Local/github-copilot"}else{".config/github-copilot"},["byok.json"],"jetbrains","",false);
        register!(28,"qwen","Qwen Code 1.x",".qwen",["settings.json"],"qwen","gemini",true);
        register!(29,"droid","Factory Droid",".factory",["settings.json","mcp.json"],"droid","http",true);
        register!(30,"nanobot","NanoBot",".nanobot",["config.json"],"nanobot","",false);
        register!(31,"crush","Crush",if cfg!(windows){"AppData/Local/crush"}else{".config/crush"},["crush.json"],"crush","crush",true);
        register!(32,"goose","Goose",".config/goose",["config.yaml"],"","goose",true);
        register!(33,"devin","Devin",if cfg!(windows){"AppData/Roaming/devin"}else{".config/devin"},["config.json","mcp_config.json"],"","url",true);
        register!(34,"fx","FX",".fx",["settings.json","mcp.json"],"","",true);
        register!(35,"commandcode","Command Code",".commandcode",["settings.json","mcp.json","providers.json"],"","commandcode",true);
        register!(36,"workbuddy-ai","WorkBuddy AI",".workbuddy-ai",["models.json","mcp.json"],"buddy","http",true);
        register!(37,"kigi","Kigi",".kigi",["config.toml"],"grok","grok",true);
        register!(38,"mimocode","MiMo Code",".config/mimocode",["mimocode.json","mimocode.jsonc"],"opencode","remote",true);
        register!(39,"deveco","DevEco Code",".config/deveco",["deveco.json","deveco.jsonc"],"opencode","remote",true);
        register!(40,"mu","mu",".mu/agent",["models.json","mcp.json","settings.json"],"pi","url",true);
        register!(41,"primeagent","Prime Agent",".prime/agent",["models.json","settings.json"],"pi","",false);
        register!(42,"stepcode","StepCode",".stepcode",["models.json","config.toml"],"pi","",false);
        register!(43,"kimi-legacy","Kimi CLI (Python)",".kimi",["config.toml","mcp.json"],"kimi","transport",true);
        register!(44,"omo","OmO",".omo/agent",["models.json","mcp.json","settings.json"],"pi","url",true);
        register!(45,"feynman","Feynman",".feynman/agent",["models.json","mcp.json","settings.json"],"pi","url",true);
        register!(46,"atomcode","AtomCode",".atomcode",["config.toml","mcp.json"],"atomcode","http",true);
        register!(47,"mothx","MothX",if cfg!(windows){"AppData/Roaming/mothx"}else{".mothx"},["settings.json"],"mothx","",false);
        register!(48,"pencil","Pencil",".pencil",["models.json"],"pi","",false);
        register!(49,"openpencil","OpenPencil","@/openpencil",["settings.json"],"openpencil","",false);
        register!(50,"jcode","JCode",".jcode",["config.toml"],"jcode","",false);
        register!(51,"miniq","miniQ",if cfg!(windows){"AppData/Local/miniq"}else{".local/share/miniq"},["settings.json"],"miniq","",false);
        register!(52,"ocr","Open Code Review",".opencodereview",["config.json"],"ocr","",false);
        register!(53,"nextai","NextAI Translator","@/xyz.yetone.apps.openai-translator",["config.json"],"nextai","",false);
        register!(54,"paimon","Paimon",".config/paimon",["config.json"],"paimon","",false);
        register!(55,"bub","Bub",".bub",["config.yml"],"bub","",true);
        register!(56,"morph","Mister Morph",".morph",["config.yaml"],"morph","",false);
        register!(57,"kiro","Kiro CLI / IDE",".kiro",["settings/mcp.json"],"","url",true);
        register!(58,"kirocrew","Kiro Crew",".kiro/crew",["config.json","config.local.json"],"","",false);
        register!(59,"vibe","Mistral Vibe",".vibe",["config.toml"],"","",true);
        register!(60,"oi","oi",".config/oi",["config.json","mcp.json"],"","",true);
        register!(61,"reasonix","Reasonix Studio / CLI",if cfg!(windows){"AppData/Roaming/reasonix"}else{".reasonix"},["config.toml",".env"],"","",false);
        register!(62,"paseo","Paseo",".paseo",["config.json"],"","",false);
        register!(63,"empryo","Empryo",".empryo",["config.json"],"","",false);
        register!(64,"t3code","T3 Code",".t3/userdata",["settings.json"],"","",false);
        register!(65,"astrbot","AstrBot",".astrbot/data",["cmd_config.json"],"","",false);
        register!(66,"craftagents","Craft Agents",".craft-agent",["config.json"],"","",true);
        register!(67,"avibe","AVibe",".avibe/config",["config.json"],"","",false);
        register!(68,"kun","Kun",".kun/data",["model-connections.v2.json"],"","",false);
        register!(69,"muse","Muse",".config/muse",["settings.json"],"","",false);
        register!(70,"trae-cn","TRAE CN",".trae-cn",["@/Trae CN/User/mcp.json"],"","url",true);
        register!(71,"juggler","Juggler",if cfg!(target_os="linux"){".config/juggler"}else{".juggler"},["accounts.json","mcp.json"],"","transport",true);
        register!(72,"cc-haha","CC Haha",".claude",["cc-haha/providers.json","~/.claude.json"],"cc-haha","http",true);
        register!(73,"antigravity","Antigravity",".gemini/config",["config.json","mcp_config.json","~/.antigravity/settings.json"],"agy","antigravity",true);
        register!(74,"openchamber","OpenChamber",".config/openchamber",["preferences.json","~/.config/opencode/opencode.json"],"","",false);
        register!(75,"penguin","PenguinHarness",".penguin/data/default_project",[".project_config.toml"],"penguin","",false);
        register!(76,"aside","Aside",".aside/u/0",["settings.json","models.json"],"","",false);
        register!(77,"zoo-code","Zoo Code",".pica/import",["zoo-code.json","@/Code/User/settings.json"],"zoo-code","",false);
        register!(78,"ds-bot","DS Bot",".ds-bot",["profiles/ds-bot/cordis.patch.yml"],"","",true);
        register!(79,"ante","Ante",".ante",["catalog.json"],"","",false);
        register!(80,"qwenpaw","QwenPaw",".qwenpaw",["workspaces/default/agent.json","config.json"],"","",false);
        register!(81,"cline","Cline CLI",".cline",["data/settings/providers.json","data/settings/cline_mcp_settings.json","data/settings/models.json"],"cline","cline",true);
        register!(82,"grok-app","Grok App",if cfg!(windows){"AppData/Roaming/grokapp/grok-app/data/agent-home"}else if cfg!(target_os="macos"){"Library/Application Support/com.grokapp.grok-app/agent-home"}else{".local/share/grok-app/agent-home"},["config.toml"],"grok","grok",true);
        register!(83,"openbot","OpenBot","@/OpenBot",["openbot-custom-providers-v1.json"],"","",true);
        register!(84,"obsidian","Obsidian Copilot","@/obsidian",["obsidian.json"],"","",false);
        register!(85,"tuanjie-cowork","Tuanjie Cowork",".codely",["settings.json"],"tuanjie","",true);
        register!(86,"liveagent","LiveAgent",".liveagent",["config.json"],"liveagent","",true);
        register!(87,"raycast","Raycast AI",".config/raycast/ai",["providers.yaml"],"raycast","",false);
        register!(88,"openmausbot","OpenMausBot",".openmausbot",["config.json"],"","",false);
        register!(89,"hanako","OpenHanako",".hanako",["user/preferences.json"],"","",true);
        register!(90,"snow","Snow CLI",".snow",["profiles/pica.json","active-profile.json","config.json"],"snow","",false);
        register!(91,"claude-science","Claude Science","",[],"","",false);
        register!(92,"dim","Dim",".agents",[],"","",true);
        register!(93,"cursor-local","Cursor Private Inference","",[],"","",false);
        register!(94,"copilot-app","GitHub Copilot App","",[],"","",false);
        register!(95,"infinitary","Infinitary",".pica/import/infinitary",["models.json"],"pi","",false);
        register!(96,"newmax","NewMax","",[],"","",false);
        register!(97,"popagent","PopAgent","",[],"","",false);
        register!(98,"pi-desktop","PI-Desktop",".agents",[],"","",true);
        register!(99,"tinycast","Tinycast","",[],"","",false);
        register!(100,"wox","Wox","",[],"","",false);
        register!(101,"orca","Orca","",[],"","",false);
        register!(102,"nowledge-mem","Nowledge Mem","",[],"","",false);
        register!(103,"alma","Alma",".config/alma",[],"","",true);
        register!(104,"shelley","Shelley","",[],"","",false);
        register!(105,"cindy","Cindy",".agents",[],"","",true);
        register!(106,"aionui","AionUi","",[],"","",false);
        register!(107,"cherrystudio","Cherry Studio","",[],"","",false);
        register!(108,"lody","Lody","",[],"","",false);
        ctx.shutdown().await.map_err(|err|anyhow::anyhow!("{err}"))?;Ok(agents)
    })
}
pub fn all() -> Result<&'static [Agent]> {
    static REGISTRY: OnceLock<Result<Vec<Agent>, String>> = OnceLock::new();
    REGISTRY
        .get_or_init(|| {
            std::thread::spawn(load)
                .join()
                .map_err(|_| "Agent 插件线程失败".to_string())
                .and_then(|result| result.map_err(|err| err.to_string()))
        })
        .as_deref()
        .map_err(|err| anyhow::anyhow!("{err}"))
}
pub fn get(id: &str) -> Result<Agent> {
    let id = match id {
        "prime-agent" => "primeagent",
        "grok" => "grokbuild",
        "minimax-code" => "mcode",
        "craft-agents" => "craftagents",
        "nextai-translator" => "nextai",
        "open-code-review" => "ocr",
        _ => id,
    };
    all()?
        .iter()
        .find(|agent| agent.id == id)
        .copied()
        .context("未知 Agent")
}

fn validate(path: &Path, original: &[u8], updated: &[u8]) -> Result<()> {
    let content = std::str::from_utf8(updated)?;
    match path.extension().and_then(|ext| ext.to_str()) {
        _ if path.ends_with(".env") => {
            for line in content
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with('#'))
            {
                let (name, _) = line
                    .strip_prefix("export ")
                    .unwrap_or(line)
                    .split_once('=')
                    .context(".env 缺少等号")?;
                ensure!(
                    !name.trim().is_empty()
                        && name
                            .trim()
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_'),
                    ".env 变量名无效"
                );
            }
        }
        Some("md") => ensure!(!content.contains('\0'), "Markdown 内容无效"),
        Some("toml") => {
            content
                .parse::<toml_edit::DocumentMut>()
                .map_err(|_| anyhow::anyhow!("TOML 格式错误"))?;
        }
        Some("yaml" | "yml") => {
            serde_yaml::from_str::<Value>(content).map_err(|_| anyhow::anyhow!("YAML 格式错误"))?;
        }
        _ if path.ends_with("openclaw.json")
            || path.extension().is_some_and(|ext| ext == "jsonc")
            || path.ends_with("settings.json")
                && path.parent().is_some_and(|dir| {
                    dir.ends_with("User") || dir.ends_with("zed") || dir.ends_with("Zed")
                }) =>
        {
            json5::from_str::<Value>(content)
                .map_err(|_| anyhow::anyhow!("JSONC / JSON5 格式错误"))?;
        }
        _ if path.ends_with(plugins::codex::CATALOG_FILENAME) => {
            // Validate the generated JSON without materializing thousands of entries again.
            serde_json::from_slice::<serde::de::IgnoredAny>(updated)?;
        }
        _ => {
            serde_json::from_slice::<Value>(updated)?;
        }
    }
    ensure!(
        !path.is_symlink() && read(path)? == original,
        "文件已被修改或是符号链接，请重新打开"
    );
    Ok(())
}
pub fn save(path: &Path, original: &[u8], updated: &[u8]) -> Result<String> {
    validate(path, original, updated)?;
    if updated != original {
        if !original.is_empty() {
            write(&path.with_added_extension("pica.bak"), original)?
        }
        write(path, updated)?;
    }
    Ok(format!("已保存 {}", path.display()))
}

pub type Change = (PathBuf, Vec<u8>, Vec<u8>);
pub type OptionsEdit<'a> = dyn Fn(&str) -> Result<String> + 'a;

pub fn save_all(files: &[Change]) -> Result<String> {
    let mut existed = vec![];
    for (path, before, after) in files {
        validate(path, before, after)?;
        existed.push(path.try_exists()?);
    }
    for (index, (path, before, after)) in files.iter().enumerate() {
        if let Err(err) = save(path, before, after) {
            for ((old, previous, expected), exists) in files[..index].iter().zip(&existed).rev() {
                if previous == expected {
                    continue;
                }
                ensure!(
                    read(old)? == *expected,
                    "保存失败，回滚时发现外部修改：{}",
                    old.display()
                );
                if *exists {
                    write(old, previous)?
                } else {
                    fs::remove_file(old)?
                }
            }
            return Err(err);
        }
    }
    Ok(format!(
        "已保存 {}",
        files
            .iter()
            .map(|change| change.0.display().to_string())
            .collect::<Vec<_>>()
            .join("、")
    ))
}

/// Carries the exact files touched by a model switch so undo can reject later edits.
#[derive(Clone, PartialEq)]
pub struct ModelUndo {
    files: Vec<(Change, bool)>,
}
impl ModelUndo {
    /// Save the complete model configuration and record the files eligible for undo.
    pub fn save(files: Vec<Change>) -> Result<Self> {
        let existed = files
            .iter()
            .map(|(path, _, _)| path.try_exists())
            .collect::<std::io::Result<Vec<_>>>()?;
        save_all(&files)?;
        Ok(Self {
            files: files
                .into_iter()
                .zip(existed)
                .filter(|((_, before, after), _)| before != after)
                .collect(),
        })
    }

    /// Restore the previous backups if both the files and backups still match this switch.
    pub fn restore(&self) -> Result<()> {
        for ((path, before, after), _) in &self.files {
            ensure!(
                !path.is_symlink() && read(path)? == *after,
                "File changed after switching models: {}",
                path.display()
            );
            if !before.is_empty() {
                let backup = path.with_added_extension("pica.bak");
                ensure!(
                    !backup.is_symlink() && read(&backup)? == *before,
                    "Backup changed after switching models: {}",
                    backup.display()
                );
            }
        }
        for (index, ((path, before, _), existed)) in self.files.iter().enumerate() {
            let result = if *existed {
                write(path, before)
            } else {
                fs::remove_file(path).map_err(Into::into)
            };
            if let Err(error) = result {
                for ((path, before, after), _) in self.files[..index].iter().rev() {
                    ensure!(
                        read(path)? == *before,
                        "Undo could not roll back a later edit: {}",
                        path.display()
                    );
                    write(path, after)?;
                }
                return Err(error);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod undo_tests {
    use super::*;

    #[test]
    fn model_undo_restores_existing_files_and_respects_later_edits() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let config = temp.path().join("config.toml");
        let added = temp.path().join("added.toml");
        let before = b"model = 'original'\n".to_vec();
        let after = b"model = 'switched'\n".to_vec();
        write(&config, &before)?;
        let undo = ModelUndo::save(vec![
            (config.clone(), before.clone(), after.clone()),
            (added.clone(), Vec::new(), after.clone()),
        ])?;
        write(&added, b"model = 'external'\n")?;
        assert!(undo.restore().is_err());
        assert_eq!(read(&config)?, after);
        write(&added, &after)?;
        undo.restore()?;
        assert_eq!(read(&config)?, before);
        assert!(!added.exists());
        Ok(())
    }
}
