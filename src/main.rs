use anyhow::{Context, Result};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use pica::{Store, home, local, plugins, valid};
use std::io::{self, IsTerminal, Write};
mod tui;

fn args(english: bool) -> Args {
    if !english {
        return Args::parse();
    }
    let mut command = Args::command().about("Pica · Direct Magpie access without a local proxy");
    for (id, description) in [
        (
            "find-skills",
            "Search skills.sh or a GitHub/GitLab repository",
        ),
        (
            "install-skill",
            "Import a repository skill into the library",
        ),
        ("search", "Search models by multiple keywords"),
        ("agents", "Show agent capabilities and configuration paths"),
        ("providers", "List API templates and default endpoints"),
        ("sources", "List saved sources without keys"),
        ("favorite", "Favorite a model or use --remove to unpin"),
        (
            "copy-skill",
            "Copy a local skill without uploading or overwriting it",
        ),
        ("refresh", "Refresh a single source"),
        (
            "probe",
            "Check resource support; opt in with --mcp or --library",
        ),
        (
            "test",
            "Send one short inference request (may incur charges)",
        ),
        (
            "connection",
            "Show direct connection details without credentials",
        ),
        ("remove", "Forget a source without deleting agent files"),
        (
            "set",
            "Set an agent option; pass an empty value to remove it",
        ),
        (
            "restore",
            "Restore the last backup and back up the current file",
        ),
        ("edit", "Edit with EDITOR and validate before saving"),
        ("add", "Connect Magpie or an API using a prompt or PICA_KEY"),
        ("sync", "Sync enabled providers"),
        ("update", "Update Pica or configure automatic checks"),
        ("list", "List resources and local skills"),
        (
            "status",
            "Check skill and MCP assignments without changing files",
        ),
        (
            "apply",
            "Apply a resource and back up existing settings as .pica.bak",
        ),
    ] {
        command = command.mut_subcommand(id, |sub| sub.about(description))
    }
    Args::from_arg_matches(&command.get_matches()).unwrap_or_else(|err| err.exit())
}

#[derive(Parser)]
#[command(version, about = "Pica · 直连远程 Magpie，无需本地代理")]
struct Args {
    #[command(subcommand)]
    command: Option<Action>,
}
#[derive(Subcommand)]
enum Action {
    #[command(about = "更新 Pica，或设置更新代理和启动检查")]
    Update {
        #[arg(long, help = "Check only / 仅检查")]
        check: bool,
        #[arg(long, help = "Save proxy URL, empty to reset / 保存代理，空字符串重置")]
        proxy: Option<String>,
        #[arg(long, value_parser=["on","off","install"], help="Check at startup / 启动检查")]
        auto: Option<String>,
    },
    #[command(about = "按关键词或仓库查找技能")]
    FindSkills { query: String },
    #[command(about = "将仓库中的技能加入资源库")]
    InstallSkill { source: String, id: String },
    #[command(about = "搜索模型，可组合多个关键词")]
    Search {
        #[arg(long)]
        favorites: bool,
        #[arg(default_value = "")]
        query: String,
        #[arg(long, default_value = "")]
        vendor: String,
        #[arg(long, default_value = "")]
        source: String,
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long, default_value_t = 0)]
        offset: usize,
    },
    #[command(about = "查看 Agent 能力及配置路径")]
    Agents,
    #[command(about = "显示手动配置的地址和模型，不输出密钥")]
    Connection {
        source: String,
        agent: String,
        model: String,
    },
    #[command(about = "发送一次短推理请求，可能产生费用")]
    Test {
        source: String,
        model: String,
        #[arg(long, value_parser = ["openai", "chat", "anthropic", "gemini"])]
        protocol: Option<String>,
    },
    #[command(about = "查看提供商和默认 API 地址")]
    Providers,
    #[command(about = "列出本地来源及模型数量，不显示密钥")]
    Sources,
    #[command(about = "收藏模型；--remove 取消收藏")]
    Favorite {
        source: String,
        id: String,
        #[arg(long)]
        remove: bool,
    },
    #[command(about = "在两个 Agent 之间复制本地技能，不上传、不覆盖")]
    CopySkill {
        from: String,
        to: String,
        id: String,
    },
    #[command(about = "刷新指定来源的模型或 Magpie 资源库")]
    Refresh { name: String },
    #[command(about = "探测来源资源；用 --mcp 或 --library 启用同步")]
    Probe {
        name: String,
        #[arg(long)]
        mcp: bool,
        #[arg(long)]
        library: bool,
        #[arg(long, conflicts_with_all = ["mcp", "library"])]
        disable: bool,
    },
    #[command(about = "移除本地来源，不删除 Agent 配置")]
    Remove { name: String },
    #[command(about = "修改 Agent 选项，传空字符串移除选项")]
    Set {
        agent: String,
        option: String,
        value: String,
    },
    #[command(about = "恢复上次备份，同时备份当前文件")]
    Restore {
        agent: String,
        #[arg(default_value_t = 0)]
        file: usize,
    },
    #[command(about = "在 EDITOR 中编辑配置，校验后保存")]
    Edit {
        agent: String,
        #[arg(default_value_t = 0)]
        file: usize,
    },
    #[command(about = "连接 Magpie 或添加自定义 API，密钥从终端或 PICA_KEY 读取")]
    Add {
        name: String,
        address: Option<String>,
        #[arg(long, default_value = "magpie")]
        kind: String,
        #[arg(long, default_value = "")]
        model: String,
        #[arg(long)]
        no_mcp: bool,
        #[arg(long)]
        no_library: bool,
        #[arg(long)]
        replace: bool,
        #[arg(long)]
        fetch_icon: bool,
    },
    #[command(about = "同步已启用的提供商")]
    Sync,
    #[command(about = "查看资源和本地技能")]
    List,
    #[command(about = "检查 Agent 的技能和 MCP 分配情况，不写入文件")]
    Status { agent: String },
    #[command(about = "写入 Agent，保留上一次配置为 .pica.bak")]
    Apply {
        source: String,
        agent: String,
        kind: String,
        id: String,
    },
}
fn ask(label: &str) -> Result<String> {
    print!("{label}: ");
    io::stdout().flush()?;
    let mut line = String::new();
    anyhow::ensure!(io::stdin().read_line(&mut line)? > 0, "输入已结束");
    Ok(line.trim().into())
}
fn main() -> Result<()> {
    let root = home()?;
    let english = std::env::var("PICA_LANG")
        .map(|locale| locale.starts_with("en"))
        .unwrap_or_else(|_| pica::Preferences::load(&root).unwrap_or_default().english);
    let tr = |zh: &'static str, en: &'static str| if english { en } else { zh };
    let warn_codex = |agent: &str| {
        if agent == "codex" && plugins::codex::StaleCatalog::detect(&root).is_some() {
            eprintln!(
                "{}",
                tr(
                    "Codex 后台可能仍在使用旧列表。用 codex --no-daemon 启动并输入 /model 查看。重启共享后台可能中断其他任务，请等任务结束后再运行 codex app-server daemon restart。",
                    "Codex may still have the old list. Start codex --no-daemon and check /model. Restarting the shared daemon can interrupt other tasks; wait for them to finish before running codex app-server daemon restart.",
                )
            );
        }
    };
    let action = match args(english).command {
        Some(action) => action,
        None if io::stdin().is_terminal() && io::stdout().is_terminal() => {
            return tui::run(&root, english);
        }
        None => match ask(tr(
            "1 添加提供商   2 同步   3 查看资源   4 分配资源   5 搜索模型   6 编辑 Agent",
            "1 Add provider   2 Sync   3 List   4 Apply   5 Search   6 Edit agent",
        ))?
        .as_str()
        {
            "1" => Action::Add {
                name: ask(tr("名称", "Name"))?,
                address: None,
                kind: ask(tr(
                    "提供商 ID（magpie / openai / chat / anthropic / gemini）",
                    "Provider ID (magpie / openai / chat / anthropic / gemini)",
                ))?,
                model: String::new(),
                no_mcp: false,
                no_library: false,
                replace: false,
                fetch_icon: false,
            },
            "2" => Action::Sync,
            "3" => Action::List,
            "5" => Action::Search {
                favorites: false,
                query: ask(tr("模型关键词", "Model keywords"))?,
                vendor: String::new(),
                source: String::new(),
                limit: 20,
                offset: 0,
            },
            "6" => Action::Edit {
                agent: ask("Agent ID")?,
                file: 0,
            },
            "4" => Action::Apply {
                source: ask(tr("来源", "Source"))?,
                agent: ask(tr(
                    "Agent ID（运行 pica agents 查看能力）",
                    "Agent ID (see pica agents)",
                ))?,
                kind: ask(
                    "model / skill / update-skill / remove-skill / mcp / remove-mcp / prompt",
                )?,
                id: ask(tr("资源 ID", "Resource ID"))?,
            },
            _ => return Ok(()),
        },
    };
    let message = match action {
        Action::Update { check, proxy, auto } => {
            use pica::updates::{self, Edition};
            let mut settings = updates::Settings::load(&root)?;
            if proxy.is_some() || auto.is_some() {
                if let Some(value) = proxy {
                    settings.proxy = value.trim().into();
                }
                if let Some(value) = auto {
                    settings.automatic = value != "off";
                    settings.install = value == "install";
                }
                settings.save(&root)?;
                if !check {
                    println!("{}", tr("已保存更新设置", "Update settings saved"));
                    return Ok(());
                }
            }
            if let Some(package) = updates::owner(&std::env::current_exe()?) {
                format!(
                    "{} {package}",
                    tr(
                        "请通过软件包管理器更新",
                        "Update using your package manager"
                    )
                )
            } else if let Some(release) =
                updates::check(&settings, Edition::Terminal, env!("CARGO_PKG_VERSION"))?
            {
                let version = release.version().to_owned();
                if check {
                    format!("Pica {version} · pica update")
                } else {
                    release.install(&settings)?;
                    format!("{} Pica {version}", tr("已更新到", "Updated to"))
                }
            } else {
                tr("已是最新版本", "Already up to date").into()
            }
        }
        Action::Connection {
            source,
            agent,
            model,
        } => {
            let store = Store::load(&root)?;
            let provider = store.sources.get(&source).context("找不到提供商")?;
            let plugin = pica::agents::get(&agent)?;
            anyhow::ensure!(provider.models.contains_key(&model), "找不到模型");
            for protocol in provider.protocols() {
                println!("{protocol}: {}", provider.connection_url(protocol)?);
            }
            format!("{} · {model}", plugin.title)
        }
        Action::Test {
            source,
            model,
            protocol,
        } => {
            let store = Store::load(&root)?;
            let provider = store.sources.get(&source).context("找不到提供商")?;
            provider.test_model(
                &model,
                protocol.as_deref().unwrap_or(provider.protocols()[0]),
            )?
        }
        Action::Search {
            favorites,
            query,
            vendor,
            source,
            limit,
            offset,
        } => {
            let rows = pica::search::index(&Store::load(&root)?);
            let mut hits = pica::search::find(&rows, &query, &vendor, &source);
            if favorites {
                hits.retain(|index| rows[*index].favorite)
            }
            for index in hits.iter().skip(offset).take(limit) {
                let row = &rows[*index];
                println!(
                    "{}  {:?}  {:?}  {:?}",
                    row.source, row.vendor, row.id, row.label
                )
            }
            if english {
                format!("{} results; use --offset for more", hits.len())
            } else {
                format!("共 {} 项，使用 --offset 翻页", hits.len())
            }
        }
        Action::Probe {
            name,
            mcp,
            library,
            disable,
        } => {
            let probe = |store: &mut Store| -> Result<String> {
                let source = store.sources.get_mut(&name).context("找不到来源")?;
                if disable {
                    source.configure_resources(
                        source.capabilities.unwrap_or_default(),
                        false,
                        false,
                    )?;
                    return Ok(tr("已关闭资源同步", "Resource sync disabled").into());
                }
                let caps = source.probe_resources()?;
                if mcp || library {
                    source.configure_resources(caps, mcp, library)?;
                }
                Ok(format!(
                    "{name} · MCP: {} · Skills + prompts: {}",
                    caps.mcp, caps.library
                ))
            };
            if mcp || library || disable {
                Store::change(&root, probe)?
            } else {
                probe(&mut Store::load(&root)?)?
            }
        }
        Action::Agents => {
            for plugin in pica::agents::all()? {
                println!(
                    "{}  {}  {}:{} MCP:{} {}:{} {}:{}",
                    plugin.id,
                    plugin.title,
                    tr("模型", "Models"),
                    !plugin.model.is_empty(),
                    !plugin.mcp.is_empty(),
                    tr("技能", "Skills"),
                    plugin.skills,
                    tr("提示词", "Prompts"),
                    plugin.instructions().is_some()
                );
                for field in plugin.options() {
                    println!("  {}  {}", field.id, field.choices.join(" / "))
                }
                for index in 0..plugin.files.len() {
                    println!("  {index}  {}", plugin.path(&root, index)?.display())
                }
            }
            return Ok(());
        }
        Action::CopySkill { from, to, id } => pica::copy_skill(&root, &from, &to, &id)?,
        Action::Favorite { source, id, remove } => {
            Store::change(&root, |store| store.favorite(&source, &id, !remove))?
        }
        Action::Sources => {
            for (name, source) in Store::load(&root)?.sources {
                println!(
                    "{name}  {}  {}  {}",
                    source.kind,
                    source.url,
                    source.models.len()
                )
            }
            return Ok(());
        }
        Action::Remove { name } => Store::change(&root, |store| store.remove(&name))?,
        Action::Refresh { name } => Store::change(&root, |store| store.refresh_source(&name))?,
        Action::Providers => {
            for page in plugins::pages()? {
                println!("{}  {}  {}  {}", page.id, page.title, page.url, page.model)
            }
            return Ok(());
        }
        Action::Set {
            agent,
            option,
            value,
        } => {
            let result = pica::agents::get(&agent)?.save_option(&root, &option, &value)?;
            if matches!(option.as_str(), "effort" | "context" | "verbosity") {
                warn_codex(&agent);
            }
            result
        }
        Action::Restore { agent, file } => {
            let path = pica::agents::get(&agent)?.path(&root, file)?;
            let original = pica::read(&path)?;
            let backup = path.with_added_extension("pica.bak");
            anyhow::ensure!(!backup.is_symlink(), "拒绝从符号链接恢复");
            pica::agents::save(&path, &original, &std::fs::read(backup)?)?
        }
        Action::Edit { agent, file } => {
            let path = pica::agents::get(&agent)?.path(&root, file)?;
            let original = pica::read(&path)?;
            let dir = tempfile::tempdir()?;
            let draft = dir.path().join(path.file_name().context("无效路径")?);
            std::fs::write(&draft, &original)?;
            let editor = std::env::var_os("EDITOR").unwrap_or_else(|| {
                if cfg!(windows) {
                    "notepad".into()
                } else {
                    "vi".into()
                }
            });
            anyhow::ensure!(
                std::process::Command::new(editor)
                    .arg(&draft)
                    .status()?
                    .success(),
                "编辑器未正常退出"
            );
            pica::agents::save(&path, &original, &std::fs::read(draft)?)?
        }
        Action::Add {
            name,
            address,
            kind,
            model,
            no_mcp,
            no_library,
            replace,
            fetch_icon,
        } => {
            valid(&name)?;
            let page = plugins::pages()?
                .into_iter()
                .find(|page| page.id == kind)
                .context("运行 pica providers 查看提供商")?;
            let address = match address {
                Some(address) => address,
                None if !page.url.is_empty() => page.url.into(),
                None => ask(tr(page.address, "API base URL"))?,
            };
            if !address.starts_with("https://") {
                eprintln!(
                    "{}",
                    tr(
                        "HTTP 会明文传输密钥，仅用于可信网络。",
                        "HTTP sends credentials in clear text. Use trusted networks only."
                    )
                )
            }
            let key = match std::env::var("PICA_KEY") {
                Ok(key) => key,
                Err(_) => rpassword::prompt_password(tr("API 密钥：", "API key: "))?,
            };
            let capabilities = if kind == "magpie" && !(no_library && no_mcp) {
                Some(page.probe(&Store::default(), "", &address, key.clone())?)
            } else {
                None
            };
            let input = plugins::Connection {
                capabilities,
                name,
                address,
                key,
                fetch_icon,
                model: if model.is_empty() {
                    page.model.into()
                } else {
                    model
                },
                skip_mcp: no_mcp,
                skip_library: no_library,
            };
            Store::change(&root, |store| page.save(store, input, replace))?
        }
        Action::FindSkills { query } => {
            for hit in pica::online::find(&query)? {
                if hit.description.is_empty() {
                    println!("{}  {}", hit.source, hit.id);
                } else {
                    println!("{}  {}  {}", hit.source, hit.id, hit.description);
                }
            }
            return Ok(());
        }
        Action::InstallSkill { source, id } => pica::online::install(
            &root,
            &pica::online::Hit {
                source,
                id,
                description: String::new(),
            },
        )?,
        Action::Sync => Store::sync_at(&root, None, english, || Ok(()))?,
        Action::Status { agent } => {
            let plugin = pica::agents::get(&agent)?;
            let store = Store::load(&root)?;
            for (name, source) in store.sources.into_iter().chain(store.library) {
                let show = |kind: &str, id: &str| -> Result<()> {
                    let label = match source.assignment(&root, &agent, kind, id)? {
                        pica::Assignment::Available => tr("可分配", "Available"),
                        pica::Assignment::Assigned => tr("已分配", "Assigned"),
                        pica::Assignment::UpdateAvailable => tr("可更新", "Update available"),
                        pica::Assignment::Local => tr("本地同名，已保留", "Local copy protected"),
                    };
                    println!("{name}  {kind}  {id:?}  {label}");
                    Ok(())
                };
                if plugin.skills {
                    for id in source.skills.keys() {
                        show("skill", id)?;
                    }
                }
                if !plugin.mcp.is_empty() {
                    for id in source.mcp.keys() {
                        show("mcp", id)?;
                    }
                }
            }
            if plugin.skills {
                println!(
                    "{}: {:?}",
                    tr("本地技能", "Local skills"),
                    local(&root, &agent)?
                );
            }
            String::new()
        }
        Action::List => {
            let store = Store::load(&root)?;
            for (name, source) in store.sources.into_iter().chain(store.library) {
                println!("{name}  {}", source.url);
                for (id, vendor) in &source.models {
                    println!("  model {id:?}  {vendor:?}")
                }
                for id in source.skills.keys() {
                    let description = pica::online::description(&source, id);
                    if description.is_empty() {
                        println!("  skill {id:?}")
                    } else {
                        println!("  skill {id:?}  {description}")
                    }
                }
                for id in source.mcp.keys() {
                    println!("  mcp   {id:?}")
                }
                for id in source.prompts.keys() {
                    println!("  prompt {id:?}")
                }
            }
            for agent in pica::agents::all()?
                .iter()
                .filter(|agent| agent.skills)
                .map(|agent| agent.id)
            {
                println!(
                    "{agent} {}: {:?}",
                    tr("本地技能", "Local skills"),
                    local(&root, agent)?
                )
            }
            tr(
                "本地技能不上传，同步不会覆盖同名目录。",
                "Local skills are never uploaded or overwritten.",
            )
            .into()
        }
        Action::Apply {
            source,
            agent,
            kind,
            id,
        } => {
            let message = Store::load(&root)?
                .source(&source)
                .context("来源不存在")?
                .apply(&root, &agent, &kind, &id)?;
            if kind == "model" {
                warn_codex(&agent);
            }
            message
        }
    };
    println!("{message}");
    Ok(())
}
