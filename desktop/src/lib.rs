mod catalog;
mod settings;
mod ui;
use anyhow::{Context, Result};
use nsh_base::theme;
use nsh_core::{
    desktop::WindowAttributes,
    element::{ImageSrc, desktop::*},
    prelude::*,
};
#[cfg(not(test))]
use pica::home;
use pica::{
    Source, Store,
    plugins::{self, Field, Page},
};
use std::{rc::Rc, time::Duration};
use ui::*;
#[cfg(test)]
static TEST_ROOT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
#[cfg(test)]
fn home() -> Result<std::path::PathBuf> {
    TEST_ROOT.get().cloned().context("missing test home")
}

pub fn root() -> nsh_core::element::Root {
    let translations = nsh_core::i18n::Translations::from_json(concat!(
        "{\"en\":",
        include_str!("../locales/en.json"),
        ",\"zh-CN\":",
        include_str!("../locales/zh-CN.json"),
        "}"
    ))
    .expect("Pica translations");
    nsh_core::element::Root::of::<App>().translations(translations)
}

#[native_module("pica/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

#[derive(Clone, Copy)]
struct Session {
    owner: nsh_core::element::Owner,
    model_query: Signal<String>,
    model_provider: Signal<String>,
    model_vendor: Signal<String>,
    favorites: Signal<bool>,
    prefs: Signal<pica::Preferences>,
    draft: Signal<Option<Rc<catalog::Draft>>>,
    data: Signal<Rc<Store>>,
    status: Signal<String>,
    busy: Signal<bool>,
    section: Signal<&'static str>,
    agent: Signal<&'static str>,
}
impl Session {
    fn task(self, future: impl Future<Output = ()> + 'static) {
        self.owner.run(|| {
            spawn(future);
        });
    }
    fn run(self, job: impl FnOnce() -> Result<String> + Send + 'static) {
        if self.busy.get_untracked() {
            return;
        }
        self.busy.set(true);
        self.status.set(t!("app.busy"));
        self.task(async move {
            let result = blocking(move || -> Result<_> {
                let message = job()?;
                Ok((message, Store::load(&home()?)?))
            })
            .await;
            match result {
                Ok(Ok((message, data))) => {
                    self.data.set(Rc::new(data));
                    self.status.set(message)
                }
                Ok(Err(err)) => self.status.set(format!("{err:#}")),
                Err(err) => self.status.set(err.to_string()),
            }
            self.busy.set(false);
        });
    }
    fn sync(self) {
        self.run(|| Store::change(&home()?, Store::sync))
    }
}

fn connection(session: Session, page: Page, existing: Option<(&str, &Source)>) -> AnyElement {
    let replace = existing.is_some();
    let name = signal(existing.map_or(page.id, |(name, _)| name).to_owned());
    let address = signal(
        existing
            .map_or(page.url, |(_, source)| &source.url)
            .to_owned(),
    );
    let key = signal(String::new());
    let model = signal(existing.map_or_else(
        || page.model.to_owned(),
        |(_, source)| {
            if !page.form.sync && source.models.len() == 1 {
                source.models.keys().next().cloned().unwrap_or_default()
            } else {
                String::new()
            }
        },
    ));
    let icon = signal(false);
    let mcp = signal(existing.is_none_or(|(_, source)| !source.skip_mcp));
    let library = signal(existing.is_none_or(|(_, source)| !source.skip_library));
    let mut form = view()
        .gap_3()
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(mark(page.id, &[]))
                .child(heading(page.title)),
        )
        .child(if replace {
            text(name.get_untracked()).into_element()
        } else {
            field(t!("source.name"), name, false)
        })
        .child(field(
            t!(&format!("source.{}", page.protocol)),
            address,
            false,
        ))
        .child(field(
            if replace {
                t!("source.reuse")
            } else {
                t!("source.key")
            },
            key,
            true,
        ));
    for item in page.form.fields {
        form = form.child(match item {
            Field::Mcp => toggle(t!("source.mcp"), mcp),
            Field::Library => toggle(t!("source.library"), library),
            Field::Model => field(t!("source.model"), model, false),
            Field::Icon => toggle(t!("source.icon"), icon),
        });
    }
    form.child(text(t!("source.warning")).text_sm())
        .child(action(t!(page.form.submit), true, move || {
            let input = plugins::Connection {
                name: name.get(),
                address: address.get(),
                key: key.get(),
                model: model.get(),
                fetch_icon: icon.get(),
                skip_mcp: !mcp.get(),
                skip_library: !library.get(),
            };
            session.run(move || Store::change(&home()?, |store| page.save(store, input, replace)));
        }))
        .into_element()
}

fn sources(session: Session, pages: Signal<Vec<Page>>) -> AnyElement {
    let pending = signal(String::new());
    let editing = signal(String::new());
    scroll()
        .flex_1()
        .child(dynamic(move || {
            let mut list = view().gap_3().child(heading(t!("nav.sources")));
            let selected = editing.get();
            if !selected.is_empty() {
                let snapshot = session.data.get_untracked();
                if let Some(source) = snapshot.sources.get(&selected)
                    && let Some(page) = pages.get().into_iter().find(|page| page.id == source.icon)
                {
                    return list
                        .child(action(t!("source.back"), false, move || {
                            editing.set(String::new())
                        }))
                        .child(connection(session, page, Some((&selected, source))));
                }
            }
            let data = session.data.get();
            if data.sources.is_empty() {
                return list.child(text(t!("source.none")));
            }
            for (name, source) in &data.sources {
                let mut row = view()
                    .flex_row()
                    .gap_2()
                    .items_center()
                    .child(mark(&source.icon, &source.favicon))
                    .child(
                        view().flex_1().child(text(name.clone())).child(
                            text(format!(
                                "{} · {} · {}",
                                source.kind,
                                source.models.len(),
                                source.url
                            ))
                            .truncate()
                            .text_sm(),
                        ),
                    );
                let selected = name.clone();
                if pending.get() == *name {
                    row = row
                        .child(action(t!("editor.cancel"), false, move || {
                            pending.set(String::new())
                        }))
                        .child(action(t!("source.confirm"), true, move || {
                            let name = selected.clone();
                            pending.set(String::new());
                            session
                                .run(move || Store::change(&home()?, |store| store.remove(&name)))
                        }));
                    list = list.child(text(t!("source.keep")).text_sm());
                } else {
                    let refresh = name.clone();
                    let edit = name.clone();
                    if pages.get().iter().any(|page| page.id == source.icon) {
                        row = row.child(action(t!("source.edit"), false, move || {
                            editing.set(edit.clone())
                        }));
                    }
                    row = row
                        .child(action(t!("source.refresh"), false, move || {
                            let name = refresh.clone();
                            session.run(move || {
                                Store::change(&home()?, |store| store.refresh_source(&name))
                            })
                        }))
                        .child(action(t!("source.remove"), false, move || {
                            pending.set(selected.clone())
                        }));
                }
                list = list.child(row);
            }
            list
        }))
        .into_element()
}

fn library(session: Session, kind: &'static str) -> AnyElement {
    let query = signal(String::new());
    let offset = signal(0usize);
    effect(move || {
        query.get();
        offset.set(0)
    });
    let compatible = |plugin: &pica::agents::Agent| match kind {
        "skill" => plugin.skills,
        "mcp" => !plugin.mcp.is_empty(),
        _ => plugin.instructions().is_some(),
    };
    if !pica::agents::get(session.agent.get_untracked())
        .as_ref()
        .is_ok_and(compatible)
    {
        session.agent.set("codex")
    }
    let agents = catalog::choose_agent(session, kind);
    let origin = signal(String::new());
    let selected = signal(String::new());
    let local_revision = signal(0usize);
    let rows = dynamic(move || {
        let data = session.data.get();
        let agent = session.agent.get();
        let filter = query.get().to_lowercase();
        let mut items = vec![];
        for (name, source) in &data.sources {
            let ids: Vec<_> = match kind {
                "model" => source.models.keys().collect(),
                "skill" => source.skills.keys().collect(),
                "mcp" => source.mcp.keys().collect(),
                _ => source.prompts.keys().collect(),
            };
            for id in ids {
                let label = format!("{name}   /   {id}");
                if label.to_lowercase().contains(&filter) {
                    items.push((name.clone(), id.clone(), label))
                }
            }
        }
        let total = items.len();
        let start = offset.get().min(total.saturating_sub(1) / 20 * 20);
        let mut list = view().gap_2().child(text(t!(
            "resource.range",
            total = total,
            first = (start + 1).min(total),
            last = (start + 20).min(total)
        )));
        if kind == "skill" {
            local_revision.get();
            list = list.child(
                text(match home().and_then(|root| pica::local(&root, agent)) {
                    Ok(names) => t!(
                        "resource.local",
                        count = names.len(),
                        names = names.join(", ")
                    ),
                    Err(err) => err.to_string(),
                })
                .text_sm(),
            )
        }
        if total == 0 {
            list = list.child(text(t!("resource.none")))
        }
        for (name, id, label) in items.into_iter().skip(start).take(20) {
            if kind == "prompt" {
                list = list.child(text(data.sources[&name].prompts[&id].clone()));
            }
            let title = if kind != "skill" {
                t!("resource.preview", agent = agent)
            } else {
                t!("resource.assign", agent = agent)
            };
            let mut row = view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(text(label).flex_1());
            if matches!(kind, "skill" | "mcp") {
                match home()
                    .and_then(|root| data.sources[&name].assignment(&root, agent, kind, &id))
                {
                    Ok(pica::Assignment::Available) => (),
                    Ok(pica::Assignment::Assigned) => {
                        row = row.child(text(t!("resource.assigned")).text_sm());
                        list = list.child(row.child(action(
                            t!("resource.detach"),
                            false,
                            move || session.preview(name.clone(), "remove-mcp", id.clone()),
                        )));
                        continue;
                    }
                    Ok(pica::Assignment::Local) => {
                        list = list.child(row.child(text(t!("resource.protected")).text_sm()));
                        continue;
                    }
                    Err(error) => {
                        list = list.child(row.child(text(error.to_string()).text_sm()));
                        continue;
                    }
                }
            }
            list = list.child(row.child(action(title, false, move || {
                let (name, id) = (name.clone(), id.clone());
                if kind != "skill" {
                    return session.preview(name, kind, id);
                }
                session.run(move || {
                    let root = home()?;
                    Store::load(&root)?
                        .sources
                        .get(&name)
                        .context("来源已移除")?
                        .apply(&root, agent, kind, &id)
                })
            })));
        }
        if start > 0 {
            list = list.child(action(t!("resource.previous"), false, move || {
                offset.set(start.saturating_sub(20))
            }))
        }
        if start + 20 < total {
            list = list.child(action(t!("resource.next"), false, move || {
                offset.set(start + 20)
            }))
        }
        list
    });
    let mut pane = view().gap_3().child(heading(match kind {
        "skill" => t!("nav.skills"),
        "mcp" => t!("resource.mcp"),
        _ => t!("nav.prompts"),
    }));
    pane = pane
        .child(agents)
        .child(text(t!("resource.trust")).text_sm());
    if kind == "skill" {
        effect(move || {
            origin.get();
            selected.set(String::new())
        });
        effect(move || {
            if !session.busy.get() {
                local_revision.update(|revision| *revision += 1)
            }
        });
        pane = pane.child(text(t!("resource.localHint")).text_sm()).child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(picker(t!("resource.from"), origin, move || {
                    pica::agents::all()
                        .unwrap_or_default()
                        .iter()
                        .filter(|plugin| plugin.skills && plugin.id != session.agent.get())
                        .map(|plugin| plugin.id.into())
                        .collect()
                }))
                .child(picker(t!("resource.skill"), selected, move || {
                    let from = origin.get();
                    if from.is_empty() {
                        return Vec::new();
                    }
                    home()
                        .and_then(|root| pica::local(&root, &from))
                        .unwrap_or_default()
                }))
                .child(action(t!("resource.copy"), false, move || {
                    let (from, to, id) = (origin.get(), session.agent.get(), selected.get());
                    if from.is_empty() || id.is_empty() || to == from {
                        session.status.set(t!("resource.localHint"));
                        return;
                    }
                    session.run(move || pica::copy_skill(&home()?, &from, to, &id));
                })),
        );
    }
    pane.child(field(t!("resource.filter"), query, false))
        .child(rows)
        .into_element()
}

fn show() {
    let main = main_window();
    main.show();
    main.restore();
    main.focus()
}
fn launch() -> Result<String> {
    let path = std::env::current_exe()?;
    let entry = auto_launch::AutoLaunchBuilder::new()
        .set_app_name("Pica")
        .set_app_path(path.to_str().context("路径无效")?)
        .build()?;
    if entry.is_enabled()? {
        entry.disable()?;
        Ok("已关闭开机启动".into())
    } else {
        entry.enable()?;
        Ok("已开启开机启动".into())
    }
}

#[component]
pub fn App() -> impl IntoElement {
    let mut attrs = WindowAttributes::default();
    attrs.close_on_press = Some(false);
    nsh_core::element::desktop::window()
        .id("main")
        .attributes(attrs)
        .on_close_press(|_| main_window().hide())
        .content(|| {
            let logo = ::image::load_from_memory(include_bytes!("../pica.png"))
                .expect("Pica PNG")
                .thumbnail(96, 96)
                .into_rgba8();
            let icon = ImageSrc::rgba(logo.width(), logo.height(), logo.into_raw());
            let prefs = if cfg!(test) {
                Default::default()
            } else {
                home()
                    .and_then(|root| pica::Preferences::load(&root))
                    .unwrap_or_default()
            };
            settings::appearance(prefs);
            let session = Session {
                owner: nsh_core::element::Owner::current(),
                model_query: signal(String::new()),
                model_provider: signal(String::new()),
                model_vendor: signal(String::new()),
                favorites: signal(false),
                prefs: signal(prefs),
                draft: signal(None),
                data: signal(Rc::new(Store::default())),
                status: signal(t!("app.loading")),
                busy: signal(false),
                section: signal("magpie"),
                agent: signal("codex"),
            };
            if !cfg!(test) {
                session.update(true)
            }
            let tray_icon = icon.clone();
            effect(move || {
                set_tray(
                    tray()
                        .icon(tray_icon.clone())
                        .tooltip("Pica")
                        .on_click(|_| show())
                        .menu([
                            MenuItem::new(t!("app.show")).on_select(show),
                            MenuItem::new(t!("app.sync")).on_select(move || session.sync()),
                            MenuItem::new(t!("app.quit")).on_select(quit),
                        ]),
                )
            });
            let pages = signal(Vec::<Page>::new());
            spawn(async move {
                match blocking(|| -> Result<_> { Ok((plugins::pages()?, Store::load(&home()?)?)) })
                    .await
                {
                    Ok(Ok((loaded, store))) => {
                        pages.set(loaded);
                        let sync = store.sources.values().any(|source| source.kind == "magpie");
                        if !store.sources.is_empty() {
                            session.section.set("model")
                        };
                        session.data.set(Rc::new(store));
                        session.status.set(t!("app.ready"));
                        if sync {
                            session.sync()
                        }
                    }
                    Ok(Err(err)) => session.status.set(err.to_string()),
                    Err(err) => session.status.set(err.to_string()),
                }
            });
            set_interval(Duration::from_secs(300), move || {
                if session
                    .data
                    .get_untracked()
                    .sources
                    .values()
                    .any(|source| source.kind == "magpie")
                {
                    session.sync()
                }
            });
            let template = signal("openai");
            let nav = dynamic(move || {
                let mut sidebar = view().gap_2();
                for (id, title) in [
                    ("model", t!("nav.models")),
                    ("agents", t!("nav.agents")),
                    ("magpie", "Magpie".into()),
                    ("providers", t!("nav.providers")),
                    ("sources", t!("nav.sources")),
                    ("skill", t!("nav.skills")),
                    ("mcp", "MCP".into()),
                    ("prompt", t!("nav.prompts")),
                    ("settings", t!("nav.settings")),
                ] {
                    sidebar = sidebar.child(action(title, session.section.get() == id, move || {
                        session.section.set(id)
                    }))
                }
                sidebar
            });
            view()
                .flex_1()
                .flex_row()
                .bg(|| theme().background)
                .text_color(|| theme().foreground)
                .child(
                    scroll().w(px(224.)).child(
                        view()
                            .p_4()
                            .gap_3()
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .child(image(icon).w_12().h_12())
                                    .child(heading("Pica")),
                            )
                            .child(nav)
                            .child(dynamic(move || {
                                action(t!("app.hide"), false, || main_window().hide())
                            }))
                            .child(dynamic(move || action(t!("app.quit"), false, quit))),
                    ),
                )
                .child(
                    view()
                        .flex_1()
                        .p_6()
                        .gap_4()
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap_3()
                                .child(text(move || session.status.get()).flex_1())
                                .child(dynamic(move || {
                                    action(t!("app.sync"), true, move || session.sync())
                                })),
                        )
                        .child(dynamic(move || {
                            if let Some(file) = session.draft.get() {
                                return catalog::editor(session, file);
                            }
                            let section = session.section.get();
                            if section == "sources" {
                                return sources(session, pages);
                            }
                            if section == "settings" {
                                return settings::page(session);
                            }
                            if matches!(section, "model" | "agents") {
                                return catalog::models(session, section == "agents");
                            }
                            if section == "providers" {
                                let templates = pages.get();
                                let choices = templates
                                    .iter()
                                    .filter(|page| !page.form.sync)
                                    .map(|page| {
                                        nsh_longbridge::SelectItem::new(page.id, page.title)
                                    })
                                    .collect::<Vec<_>>();
                                let select = nsh_longbridge::select()
                                    .items(choices)
                                    .searchable(true)
                                    .accessibility_label(t!("provider.choose"))
                                    .value(move || Some(SharedString::from(template.get())))
                                    .on_change(move |value: &Option<SharedString>| {
                                        if let Some(value) = value
                                            && let Some(page) = pages
                                                .get()
                                                .iter()
                                                .find(|page| page.id == value.as_str())
                                        {
                                            template.set(page.id)
                                        }
                                    });
                                let mut form = view()
                                    .gap_3()
                                    .child(text(t!("provider.choose")))
                                    .child(select);
                                if let Some(page) =
                                    templates.into_iter().find(|page| page.id == template.get())
                                {
                                    form = form.child(connection(session, page, None))
                                }
                                return scroll().flex_1().child(form).into_element();
                            }
                            scroll()
                                .flex_1()
                                .child(
                                    if let Some(page) =
                                        pages.get().into_iter().find(|page| page.id == section)
                                    {
                                        connection(session, page, None)
                                    } else if section == "magpie" {
                                        text(t!("source.loading")).into_element()
                                    } else {
                                        library(session, section)
                                    },
                                )
                                .into_element()
                        })),
                )
        })
}

#[test]
fn browse() -> Result<(), String> {
    use nsh_engine::EngineConfig;
    let temp = tempfile::tempdir().map_err(|err| err.to_string())?;
    TEST_ROOT.set(temp.path().to_owned()).unwrap();
    let config = temp.path().join(".codex/config.toml");
    pica::agents::save(&config, b"", b"model = 'before'\n").map_err(|err| err.to_string())?;
    Store::change(temp.path(), |store| {
        let mut source = Source::new(
            plugins::pages()?[1],
            "https://example.org/v1",
            "mock".into(),
            "demo-0000",
        )?;
        for index in 1..1400 {
            source
                .models
                .insert(format!("demo-{index:04}"), "example".into());
        }
        store.sources.insert("test".into(), source);
        Ok(String::new())
    })
    .map_err(|err| err.to_string())?;
    let mut app =
        nsh_testing::Headless::start(EngineConfig::new(root())).map_err(|err| err.to_string())?;
    app.wait_for("模型与提供商")?;
    app.type_text("搜索模型、别名或提供商，空格分隔关键词", "demo-1399")?;
    app.wait_for("匹配 1 / 1400 个模型")?;
    app.press("配置 Agent")?;
    app.wait_for("预览配置")?;
    app.press("预览配置")?;
    app.wait_for("校验并保存")?;
    app.press("校验并保存")?;
    assert!(
        std::fs::read_to_string(&config)
            .unwrap()
            .contains("demo-1399")
    );
    app.press("编辑 config.toml")?;
    app.wait_for("预览上次备份")?;
    app.press("预览上次备份")?;
    app.press("校验并保存")?;
    assert_eq!(
        std::fs::read_to_string(&config).unwrap(),
        "model = 'before'\n"
    );
    app.press("Magpie")?;
    app.wait_for("连接并同步")?;
    app.press("同步 MCP 服务器")?;
    app.press("同步技能和提示词")?;
    app.press("设置")?;
    app.press("English")?;
    app.wait_for("Appearance")?;
    app.wait_for("Preferences saved")?;
    app.press("Dark")?;
    app.press("System")?;
    app.press("简体中文")?;
    app.wait_for("主题")?;
    app.press("添加提供商")?;
    app.wait_for("保存提供商")?;
    app.press("已保存来源")?;
    app.press("编辑来源")?;
    app.wait_for("API 密钥（地址不变时可留空沿用）")?;
    app.press("返回来源列表")?;
    app.press("移除")?;
    app.press("确认移除")?;
    app.wait_for("暂无来源，请连接 Magpie 或添加提供商。")?;
    app.press("模型")?;
    app.wait_for("模型与提供商")?;
    app.press("Agent 配置")?;
    app.wait_for("编辑 config.toml")?;
    app.press("MCP")?;
    app.wait_for("MCP 服务器")
}
