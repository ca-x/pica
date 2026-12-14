mod catalog;
mod settings;
mod skills;
mod ui;
use anyhow::{Context, Result};
use nsh_base::theme;
use nsh_core::{
    desktop::WindowAttributes,
    element::{ImageSrc, desktop::*},
    prelude::*,
};
use nsh_icon_lucide::{Icon, Lucide};
use nsh_longbridge as lb;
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
    folded_paths: Signal<std::collections::BTreeSet<(String, String)>>,
    model_provider: Signal<String>,
    model_vendor: Signal<String>,
    agent_query: Signal<String>,
    agent_provider: Signal<String>,
    agent_vendor: Signal<String>,
    agent_favorites: Signal<bool>,
    config_revision: Signal<u64>,
    favorites: Signal<bool>,
    prefs: Signal<pica::Preferences>,
    startup: Signal<settings::Startup>,
    draft: Signal<Option<Rc<catalog::Draft>>>,
    data: Signal<Rc<Store>>,
    status: Signal<String>,
    busy: Signal<bool>,
    checking: Signal<bool>,
    section: Signal<&'static str>,
    agent: Signal<&'static str>,
}
impl Session {
    fn navigate(self, section: &'static str) {
        if self.draft.get_untracked().is_some() {
            self.status.set(t!("editor.pending"));
            return;
        }
        if !self.busy.get_untracked() {
            self.status.set(String::new());
        }
        self.section.set(section);
        if section == "settings" {
            self.refresh_startup(None);
        }
    }
    fn browse_source(self, name: String) {
        self.model_provider.set(name);
        self.model_vendor.set(String::new());
        self.model_query.set(String::new());
        self.favorites.set(false);
        self.section.set("model");
    }
    fn task(self, future: impl Future<Output = ()> + 'static) {
        self.owner.run(|| {
            spawn(future);
        });
    }
    fn run(self, job: impl FnOnce() -> Result<String> + Send + 'static) {
        self.run_then(job, || {});
    }
    fn run_then(
        self,
        job: impl FnOnce() -> Result<String> + Send + 'static,
        done: impl FnOnce() + 'static,
    ) {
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
                    self.status.set(message);
                    done();
                }
                Ok(Err(err)) => self.status.set(format!("{err:#}")),
                Err(err) => self.status.set(err.to_string()),
            }
            if matches!(self.section.get_untracked(), "skill" | "agent-skills") {
                self.config_revision.update(|revision| *revision += 1);
            }
            self.busy.set(false);
        });
    }
    fn initialize_source(self, page: Page, name: String) {
        let Some(expected) = self.data.get_untracked().sources.get(&name).cloned() else {
            return;
        };
        self.task(async move {
            let result = blocking(move || -> Result<_> {
                let mut updated = expected.clone();
                let outcome = page.initialize(&mut updated);
                let root = home()?;
                // Only hold the store lock while committing a still-current result.
                let mut applied = false;
                Store::change(&root, |store| {
                    if store.sources.get(&name) == Some(&expected) {
                        store.favorites.retain(|(provider, model)| {
                            provider != &name || updated.models.contains_key(model)
                        });
                        store.sources.insert(name, updated);
                        applied = true;
                    }
                    Ok(String::new())
                })?;
                Ok((Store::load(&root)?, applied, outcome))
            })
            .await;
            match result {
                Ok(Ok((data, true, outcome))) => {
                    self.data.set(Rc::new(data));
                    if !self.busy.get_untracked() {
                        self.status.set(match outcome {
                            Ok(()) => t!("source.ready"),
                            Err(error) => format!("{} {error:#}", t!("source.failed")),
                        });
                    }
                }
                Ok(Ok(_)) => {}
                Ok(Err(error)) => self.status.set(format!("{error:#}")),
                Err(error) => self.status.set(error.to_string()),
            }
        });
    }
    fn sync(self) {
        if self
            .data
            .get_untracked()
            .sources
            .values()
            .any(Source::can_sync)
        {
            self.run(|| Store::change(&home()?, Store::sync))
        }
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
            if page.form.fields.contains(&Field::Model)
                && !source.discovered
                && source.models.len() == 1
            {
                source.models.keys().next().cloned().unwrap_or_default()
            } else {
                String::new()
            }
        },
    ));
    let auto = signal(existing.is_none_or(|(_, source)| source.sync_enabled()));
    let mut form = view()
        .gap_3()
        .child(if replace {
            toolbar()
                .child(mark(page.id, &[]))
                .child(text(name.get_untracked()))
                .into_element()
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
    if page.form.fields.contains(&Field::Model) {
        form = form.child(field(t!("source.model"), model, false));
    }
    form.child(toggle(t!("source.auto"), auto))
        .child(
            toolbar()
                .child(action(t!("source.save"), true, move || {
                    let enabled = auto.get();
                    let input = plugins::Connection {
                        name: name.get(),
                        address: address.get(),
                        key: key.get(),
                        model: model.get(),
                        ..Default::default()
                    };
                    let saved = input.name.clone();
                    let origin = session.section.get_untracked();
                    let status = t!("source.saved");
                    session.run_then(
                        move || {
                            Store::change(&home()?, |store| {
                                page.save_local(store, input, replace, enabled)?;
                                Ok(status)
                            })
                        },
                        move || {
                            session.initialize_source(page, saved.clone());
                            if session.section.get_untracked() == origin
                                && session.draft.get_untracked().is_none()
                            {
                                session.browse_source(saved);
                            }
                        },
                    );
                }))
                .child(dynamic(move || {
                    let value = address.get();
                    let value = value.trim();
                    if !value.is_empty() && !value.to_ascii_lowercase().starts_with("https://") {
                        text(t!("source.warning")).text_sm().into_element()
                    } else {
                        view().into_element()
                    }
                })),
        )
        .into_element()
}

fn add_source(session: Session) -> AnyElement {
    toolbar()
        .child(action(t!("nav.providers"), true, move || {
            session.navigate("providers")
        }))
        .into_element()
}

fn sources(session: Session, pages: Signal<Vec<Page>>) -> AnyElement {
    let pending = signal(String::new());
    let editing = signal(String::new());
    scroll()
        .flex_1()
        .child(dynamic(move || {
            let mut list = view().gap_3();
            let selected = editing.get();
            if !selected.is_empty() {
                let snapshot = session.data.get_untracked();
                if let Some(source) = snapshot.sources.get(&selected)
                    && let Some(page) = pages.get().into_iter().find(|page| page.id == source.icon)
                {
                    return list
                        .child(toolbar().child(icon_action(
                            Lucide::ArrowLeft,
                            t!("source.back"),
                            lb::ButtonVariant::Outline,
                            move || editing.set(String::new()),
                        )))
                        .child(connection(session, page, Some((&selected, source))));
                }
            }
            let data = session.data.get();
            list = list.child(add_source(session));
            if data.sources.is_empty() {
                return list;
            }
            for (name, source) in &data.sources {
                let confirming = pending.get() == *name;
                let detail = if confirming {
                    t!("source.keep")
                } else {
                    format!("{} · {} · {}", source.kind, source.models.len(), source.url)
                };
                let mut row = view()
                    .flex_row()
                    .gap_2()
                    .items_center()
                    .child(mark(&source.icon, &source.favicon))
                    .child(view().flex_1().child(text(name.clone()).truncate()).child(
                        if confirming {
                            text(detail).text_sm().into_element()
                        } else {
                            text(detail).truncate().text_sm().into_element()
                        },
                    ));
                let selected = name.clone();
                if confirming {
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
                } else {
                    let refresh = name.clone();
                    let edit = name.clone();
                    if pages.get().iter().any(|page| page.id == source.icon) {
                        row = row.child(icon_action(
                            Lucide::Pencil,
                            t!("source.edit"),
                            lb::ButtonVariant::Outline,
                            move || editing.set(edit.clone()),
                        ));
                    }
                    row = row
                        .child(icon_action(
                            Lucide::RefreshCw,
                            t!("source.refresh"),
                            lb::ButtonVariant::Outline,
                            move || {
                                let name = refresh.clone();
                                session.run(move || {
                                    Store::change(&home()?, |store| store.refresh_source(&name))
                                })
                            },
                        ))
                        .child(icon_action(
                            Lucide::Trash,
                            t!("source.remove"),
                            lb::ButtonVariant::Outline,
                            move || pending.set(selected.clone()),
                        ));
                }
                list = list.child(row);
            }
            list
        }))
        .into_element()
}

fn skill_action_spec(kind: &'static str) -> (String, &'static str, Icon, lb::ButtonVariant) {
    match kind {
        "adopt-skill" => (
            t!("resource.adopt"),
            "resource.adoptHint",
            Lucide::Link2,
            lb::ButtonVariant::Outline,
        ),
        "replace-skill" => (
            t!("resource.replace"),
            "resource.replaceHint",
            Lucide::RefreshCw,
            lb::ButtonVariant::Outline,
        ),
        "archive-local" => (
            t!("resource.deleteLocal"),
            "skills.localDeleteHint",
            Lucide::Trash,
            lb::ButtonVariant::Destructive,
        ),
        "delete-local-skill" => (
            t!("resource.deleteLocal"),
            "resource.deleteHint",
            Lucide::Trash,
            lb::ButtonVariant::Destructive,
        ),
        "update-skill" => (
            t!("resource.update"),
            "resource.backup",
            Lucide::RefreshCw,
            lb::ButtonVariant::Outline,
        ),
        _ => (
            t!("resource.removeSkill"),
            "resource.backup",
            Lucide::Unlink,
            lb::ButtonVariant::Destructive,
        ),
    }
}

fn run_skill_action(
    session: Session,
    name: String,
    agent: &'static str,
    id: String,
    kind: &'static str,
    label: String,
    hint: &'static str,
) {
    let folder = pica::agents::get(agent)
        .and_then(|a| a.skill_dir())
        .unwrap_or(agent);
    let answer = nsh_base::alert_dialog()
        .title(format!("{label} · {id}"))
        .description(t!(
            hint,
            agent = format!("{agent} (~/{folder}/skills/{id})"),
            source = name.clone()
        ))
        .action("confirm", label.clone())
        .cancel("cancel", t!("editor.cancel"))
        .close_on_escape(true)
        .show();
    session.task(async move {
        if answer
            .await
            .is_ok_and(|reply| reply.action.as_deref() == Some("confirm"))
        {
            session.run(move || {
                let root = home()?;
                let store = Store::load(&root)?;
                if kind == "archive-local" {
                    return store.archive_local_skill(&root, agent, &id);
                }
                store
                    .source(&name)
                    .context("来源已移除")?
                    .apply(&root, agent, kind, &id)
            });
        }
    });
}

fn skill_action(
    session: Session,
    name: String,
    agent: &'static str,
    id: String,
    kind: &'static str,
) -> AnyElement {
    let (label, hint, _, _) = skill_action_spec(kind);
    let shown = label.clone();
    action(label, false, move || {
        run_skill_action(
            session,
            name.clone(),
            agent,
            id.clone(),
            kind,
            shown.clone(),
            hint,
        )
    })
}

fn skill_action_icon(
    session: Session,
    name: String,
    agent: &'static str,
    id: String,
    kind: &'static str,
) -> AnyElement {
    let (label, hint, glyph, variant) = skill_action_spec(kind);
    let shown = label.clone();
    icon_action(glyph, label, variant, move || {
        run_skill_action(
            session,
            name.clone(),
            agent,
            id.clone(),
            kind,
            shown.clone(),
            hint,
        )
    })
}

fn library(session: Session, kind: &'static str) -> AnyElement {
    let query = signal(String::new());
    let offset = signal(0usize);
    effect(move || {
        query.get();
        offset.set(0)
    });
    let compatible = |plugin: &pica::agents::Agent| match kind {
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
    let rows = dynamic(move || {
        let data = session.data.get();
        let agent = session.agent.get();
        let filter = query.get().to_lowercase();
        let mut items = vec![];
        for (name, source) in &data.sources {
            let ids: Vec<_> = match kind {
                "model" => source.models.keys().collect(),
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
        let mut list = view().gap_2();
        if total > 20 {
            list = list.child(text(t!(
                "resource.range",
                total = total,
                first = (start + 1).min(total),
                last = (start + 20).min(total)
            )));
        }
        if total == 0 {
            list = list.child(text(t!("resource.none")))
        }
        for (name, id, label) in items.into_iter().skip(start).take(20) {
            if kind == "prompt" {
                list = list.child(text(data.sources[&name].prompts[&id].clone()));
            }
            let title = t!("resource.preview", agent = agent);
            let mut row = view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(text(label).flex_1());
            if kind == "mcp" {
                match home()
                    .and_then(|root| data.sources[&name].assignment(&root, agent, kind, &id))
                {
                    Ok(pica::Assignment::Available) => (),
                    Ok(pica::Assignment::Assigned | pica::Assignment::UpdateAvailable) => {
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
                session.preview(name, kind, id)
            })));
        }
        if start > 0 {
            list = list.child(icon_action(
                Lucide::ChevronLeft,
                t!("resource.previous"),
                lb::ButtonVariant::Outline,
                move || offset.set(start.saturating_sub(20)),
            ))
        }
        if start + 20 < total {
            list = list.child(icon_action(
                Lucide::ChevronRight,
                t!("resource.next"),
                lb::ButtonVariant::Outline,
                move || offset.set(start + 20),
            ))
        }
        list
    });
    let pane = view().gap_3().child(
        toolbar()
            .child(agents)
            .child(text(t!("resource.trust")).text_sm()),
    );
    pane.child(search_box(t!("resource.filter"), query))
        .child(rows)
        .into_element()
}

fn local_skills(session: Session) -> AnyElement {
    let origin = signal(String::new());
    let selected = signal(String::new());
    effect(move || {
        origin.get();
        selected.set(String::new())
    });
    view()
        .gap_2()
        .child(catalog::choose_agent(session, "skill"))
        .child(dynamic(move || {
            session.data.get();
            let names = home()
                .and_then(|root| pica::local(&root, session.agent.get()))
                .unwrap_or_default();
            text(t!(
                "resource.local",
                count = names.len(),
                names = names.join(", ")
            ))
            .text_sm()
        }))
        .child(
            toolbar()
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
                .child(icon_action(
                    Lucide::Copy,
                    t!("resource.copy"),
                    lb::ButtonVariant::Outline,
                    move || {
                        let (from, to, id) = (origin.get(), session.agent.get(), selected.get());
                        if from.is_empty() || id.is_empty() || to == from {
                            session.status.set(t!("resource.localHint"));
                            return;
                        }
                        session.run(move || pica::copy_skill(&home()?, &from, to, &id));
                    },
                )),
        )
        .into_element()
}

fn show(main: &WindowRef) {
    main.show();
    main.restore();
    main.focus()
}

#[component]
pub fn App() -> impl IntoElement {
    let mut attrs = WindowAttributes::default();
    attrs.close_on_press = Some(false);
    nsh_core::element::desktop::window()
        .id("main")
        .attributes(attrs)
        .content(|| {
            let logo = ::image::load_from_memory(include_bytes!("../pica.png"))
                .expect("Pica PNG")
                .thumbnail(96, 96)
                .into_rgba8();
            let icon = ImageSrc::rgba(logo.width(), logo.height(), logo.into_raw());
            let prefs = home()
                .and_then(|root| pica::Preferences::load(&root))
                .unwrap_or_default();
            settings::appearance(prefs);
            let session = Session {
                owner: nsh_core::element::Owner::current(),
                model_query: signal(String::new()),
                folded_paths: signal(Default::default()),
                model_provider: signal(String::new()),
                model_vendor: signal(String::new()),
                agent_query: signal(String::new()),
                agent_provider: signal(String::new()),
                agent_vendor: signal(String::new()),
                agent_favorites: signal(false),
                config_revision: signal(0),
                favorites: signal(false),
                prefs: signal(prefs),
                startup: signal(settings::Startup::Unknown),
                draft: signal(None),
                data: signal(Rc::new(Store::default())),
                status: signal(t!("app.loading")),
                busy: signal(false),
                checking: signal(false),
                section: signal("sources"),
                agent: signal("codex"),
            };
            session.install_close_handler();
            if !cfg!(test) {
                session.update(true)
            }
            let tray_icon = icon.clone();
            let app_window = current_window();
            let reopen_window = app_window.clone();
            on_reopen(move || show(&reopen_window));
            app_window.on_focus_change(move |focused| {
                if focused {
                    match session.section.get_untracked() {
                        "agents" | "skill" | "agent-skills" => {
                            session.config_revision.update(|revision| *revision += 1)
                        }
                        "settings" => session.refresh_startup(None),
                        _ => {}
                    }
                }
            });
            effect(move || {
                let menu_window = app_window.clone();
                let click_window = app_window.clone();
                let mut items =
                    vec![MenuItem::new(t!("app.show")).on_select(move || show(&menu_window))];
                if session.data.get().sources.values().any(Source::can_sync) {
                    items.push(MenuItem::new(t!("app.sync")).on_select(move || session.sync()));
                }
                items.push(MenuItem::new(t!("app.quit")).on_select(quit));
                set_tray(
                    tray()
                        .icon(tray_icon.clone())
                        .tooltip("Pica")
                        .on_click(move |_| show(&click_window))
                        .menu(items),
                )
            });
            let pages = signal(Vec::<Page>::new());
            spawn(async move {
                match blocking(|| -> Result<_> { Ok((plugins::pages()?, Store::load(&home()?)?)) })
                    .await
                {
                    Ok(Ok((loaded, store))) => {
                        pages.set(loaded);
                        let has_sources = !store.sources.is_empty();
                        session.data.set(Rc::new(store));
                        if has_sources && session.section.get_untracked() == "sources" {
                            session.section.set("model")
                        };
                        session.status.set(String::new());
                        if session.prefs.get_untracked().sync_minutes != 0 {
                            session.sync()
                        }
                    }
                    Ok(Err(err)) => session.status.set(err.to_string()),
                    Err(err) => session.status.set(err.to_string()),
                }
            });
            let interval = computed(move || session.prefs.get().sync_minutes);
            let timer = std::cell::Cell::new(None::<nsh_core::element::Spawned<()>>);
            effect(move || {
                let minutes = interval.get();
                if let Some(previous) = timer.take() {
                    previous.cancel();
                }
                if minutes != 0 {
                    let period = Duration::from_secs(u64::from(minutes) * 60);
                    timer.set(Some(set_interval(period, move || session.sync())));
                }
            });
            let template = signal("magpie");
            let collapsed = signal(false);
            let about_icon = icon.clone();
            let narrow = signal(false);
            let narrow_expanded = signal(false);
            let nav = dynamic(move || {
                let compact = if narrow.get() {
                    !narrow_expanded.get()
                } else {
                    collapsed.get()
                };
                let toggle = nav_button(
                    if compact {
                        t!("nav.expand")
                    } else {
                        t!("nav.collapse")
                    },
                    if compact {
                        Lucide::PanelLeftOpen
                    } else {
                        Lucide::PanelLeftClose
                    },
                    true,
                    false,
                    move || {
                        if narrow.get_untracked() {
                            narrow_expanded.set(compact);
                        } else {
                            collapsed.set(!compact);
                        }
                    },
                );
                let mut header = view().items_center().gap_2();
                if !compact {
                    header = header
                        .flex_row()
                        .child(image(icon.clone()).w_10().h_10())
                        .child(view().flex_1().child(heading("Pica")));
                }
                let mut sidebar = view()
                    .gap_1()
                    .p_3()
                    .child(header.child(toggle))
                    .child(view().h_3());
                if compact {
                    sidebar = sidebar.items_center();
                }
                let current = match session.section.get() {
                    "providers" => "sources",
                    other => other,
                };
                for (id, title, glyph) in [
                    ("model", t!("nav.models"), Lucide::Boxes),
                    ("agents", t!("nav.agents"), Lucide::Bot),
                    ("sources", t!("nav.sources"), Lucide::Database),
                    ("skill", t!("nav.skills"), Lucide::Puzzle),
                    ("mcp", "MCP".into(), Lucide::Plug),
                    ("prompt", t!("nav.prompts"), Lucide::MessageSquare),
                    ("settings", t!("nav.settings"), Lucide::Settings),
                    ("about", t!("nav.about"), Lucide::Info),
                ] {
                    if matches!(id, "skill" | "settings") {
                        sidebar = sidebar.child(view().h_3());
                    }
                    sidebar = sidebar.child(nav_button(
                        title,
                        glyph,
                        compact,
                        current == id || (current == "agent-skills" && id == "agents"),
                        move || {
                            narrow_expanded.set(false);
                            session.navigate(id);
                        },
                    ))
                }
                scroll()
                    .w(px(if compact { 68. } else { 224. }))
                    .child(sidebar)
            });
            view()
                .flex_1()
                .flex_row()
                .bg(|| theme().background)
                .text_color(|| theme().foreground)
                .on_layout(move |bounds: &nsh_core::Bounds<nsh_core::Points>| {
                    narrow.set(bounds.size.width < px(800.));
                })
                .child(nav)
                .child(
                    view()
                        .flex_1()
                        .p_6()
                        .gap_4()
                        .child(dynamic(move || {
                            let title = if let Some(file) = session.draft.get() {
                                t!(if file.form {
                                    "form.settings"
                                } else {
                                    "editor.title"
                                })
                            } else {
                                match session.section.get() {
                                    "model" => t!("models.title"),
                                    "agents" => t!("nav.agents"),
                                    "agent-skills" => t!(
                                        "skills.agentTitle",
                                        agent = pica::agents::get(session.agent.get())
                                            .map_or("", |a| a.title)
                                    ),
                                    "sources" => t!("nav.sources"),
                                    "providers" => t!("nav.providers"),
                                    "skill" => t!("nav.skills"),
                                    "prompt" => t!("nav.prompts"),
                                    "mcp" => t!("resource.mcp"),
                                    "settings" => t!("prefs.title"),
                                    "about" => t!("about.title"),
                                    _ => "Magpie".into(),
                                }
                            };
                            let header = view()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap_3()
                                .child(heading(title))
                                .child(
                                    text(session.status.get()).text_sm().min_w(px(96.)).flex_1(),
                                );
                            if session.draft.get().is_none()
                                && session.section.get() != "about"
                                && session.data.get().sources.values().any(Source::can_sync)
                            {
                                header.child(icon_action(
                                    Lucide::RefreshCw,
                                    t!("app.sync"),
                                    lb::ButtonVariant::Outline,
                                    move || session.sync(),
                                ))
                            } else {
                                header
                            }
                        }))
                        .child(dynamic(move || {
                            if let Some(file) = session.draft.get() {
                                return catalog::editor(session, file);
                            }
                            let section = session.section.get();
                            if section == "agent-skills" {
                                return skills::agent_page(session);
                            }
                            if section == "skill" {
                                return skills::page(session);
                            }
                            if section == "sources" {
                                return sources(session, pages);
                            }
                            if section == "settings" {
                                return settings::page(session);
                            }
                            if section == "about" {
                                return settings::about(session, about_icon.clone());
                            }
                            if matches!(section, "model" | "agents") {
                                return catalog::models(session, section == "agents");
                            }
                            if section == "providers" {
                                let templates = pages.get();
                                let choices = templates
                                    .iter()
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
                                let mut form = view().gap_3().child(
                                    toolbar().child(mark(template.get(), &[])).child(select),
                                );
                                if let Some(page) =
                                    templates.into_iter().find(|page| page.id == template.get())
                                {
                                    form = form.child(connection(session, page, None))
                                }
                                return scroll().flex_1().child(form).into_element();
                            }
                            scroll()
                                .flex_1()
                                .child(library(session, section))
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
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/v1", listener.local_addr().unwrap());
    Store::change(temp.path(), |store| {
        let mut source = Source::new(plugins::pages()?[1], &address, "mock".into(), "demo-0000")?;
        for model in ["agy-cli/claude", "agy-cli/gemini"] {
            source.models.insert(model.into(), "agy-cli".into());
        }
        for index in 3..1400 {
            source
                .models
                .insert(format!("demo-{index:04}"), "example".into());
        }
        source
            .skills
            .insert("review".into(), [("SKILL.md".into(), "aGk=".into())].into());
        store.sources.insert("test".into(), source);
        Ok(String::new())
    })
    .map_err(|err| err.to_string())?;
    let mut config_ui = EngineConfig::new(root());
    config_ui.environment.os = nsh_core::platform::Os::Linux;
    config_ui.viewport = nsh_core::Size::new(px(960.), px(720.));
    let mut app = nsh_testing::Headless::start(config_ui).map_err(|err| err.to_string())?;
    app.wait_for("模型与提供商")?;
    app.answer_dialogs_myself();
    app.press_window_close("main")?;
    assert_eq!(
        app.pending_dialog()
            .and_then(|dialog| dialog.title.as_deref()),
        Some("关闭窗口时如何处理？")
    );
    app.answer_dialog(nsh_testing::DialogAnswer::Press("取消".into()))?;
    app.wait_for("agy-cli/claude")?;
    app.press("▾  agy-cli   2")?;
    app.wait_for_gone("agy-cli/claude", Duration::from_secs(2))?;
    app.type_text("搜索模型、别名或提供商", "agy-cli/claude")?;
    app.wait_for("agy-cli/claude")?;
    app.clear("搜索模型、别名或提供商")?;
    app.wait_for("▸  agy-cli   2")?;
    app.press("展开全部路径")?;
    app.wait_for("agy-cli/gemini")?;
    app.type_text("搜索模型、别名或提供商", "demo-1399")?;
    app.wait_for("匹配 1 / 1400 个模型")?;
    app.press("测试")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press("取消".into()))?;
    let model_listener = listener.try_clone().unwrap();
    let model_server = std::thread::spawn(move || {
        use std::io::{BufRead, BufReader, Read, Write};
        let (mut stream, _) = model_listener.accept().unwrap();
        let mut reader = BufReader::new(&stream);
        let headers = reader
            .by_ref()
            .lines()
            .map(Result::unwrap)
            .take_while(|line| !line.is_empty())
            .collect::<Vec<_>>();
        assert!(headers[0].starts_with("POST /v1/responses "));
        let length = headers
            .iter()
            .find_map(|line| {
                line.to_lowercase()
                    .strip_prefix("content-length: ")?
                    .parse()
                    .ok()
            })
            .unwrap();
        let mut request = vec![0; length];
        reader.read_exact(&mut request).unwrap();
        assert!(String::from_utf8(request).unwrap().contains("demo-1399"));
        let body = r#"{"id":"resp_1","object":"response","created_at":1,"model":"demo-1399","status":"completed","output":[{"type":"message","id":"msg_1","status":"completed","role":"assistant","content":[{"type":"output_text","text":"OK","annotations":[]}]}],"usage":{"input_tokens":3,"output_tokens":1,"total_tokens":4}}"#;
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    });
    app.press("测试")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press("Responses".into()))?;
    app.wait_until("model test result", Duration::from_secs(5), |screen| {
        screen
            .texts()
            .iter()
            .any(|text| text.starts_with("✓ openai · demo-1399 · "))
    })?;
    model_server.join().unwrap();
    app.press("收起侧栏")?;
    app.press("展开侧栏")?;
    app.wait_for("匹配 1 / 1400 个模型")?;
    app.press("配置 Agent")?;
    app.wait_for("当前模型：before")?;
    app.press("已安装技能 · 0")?;
    app.wait_for("Codex 的技能")?;
    app.press("可安装 · 1")?;
    app.press("启用")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press(
        "分配 1 个技能给 1 个 Agent".into(),
    ))?;
    app.wait_for("已安装技能 · 1")?;
    app.press("已安装技能 · 1")?;
    app.wait_for("review")?;
    app.press("移除技能")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press("移除技能".into()))?;
    app.wait_for("已安装技能 · 0")?;
    app.press("返回 Agent 配置")?;
    app.wait_for("当前模型：before")?;
    app.press("配置")?;
    app.wait_for("主模型")?;
    app.wait_for("推理强度")?;
    app.wait_for("复制地址")?;
    assert!(!app.shows("mock"));
    app.press("返回模型列表")?;
    app.wait_for("当前模型：before")?;
    app.press("切换")?;
    app.wait_for("使用中")?;
    assert!(
        std::fs::read_to_string(&config)
            .unwrap()
            .contains("demo-1399")
    );
    app.press("高级配置")?;
    app.press("编辑 config.toml")?;
    app.wait_for("预览上次备份")?;
    app.press("预览上次备份")?;
    app.press("校验并保存")?;
    assert_eq!(
        std::fs::read_to_string(&config).unwrap(),
        "model = 'before'\n"
    );
    app.press("模型设置")?;
    app.wait_for("推理强度")?;
    app.type_text("上下文窗口", "12345")?;
    app.press("取消")?;
    assert_eq!(
        std::fs::read_to_string(&config).unwrap(),
        "model = 'before'\n"
    );
    app.press("模型设置")?;
    app.wait_for("保存设置")?;
    app.type_text("上下文窗口", "12345")?;
    app.press("保存设置")?;
    app.wait_for("设置已保存")?;
    assert!(
        std::fs::read_to_string(&config)
            .unwrap()
            .contains("model_context_window = 12345")
    );
    app.press("Claude Code")?;
    app.press("模型设置")?;
    app.wait_for("Haiku 模型")?;
    app.wait_for("Sonnet 模型")?;
    app.wait_for("Opus 模型")?;
    app.wait_for("Fable 模型")?;
    app.type_text("Sonnet 模型", "custom-sonnet")?;
    app.type_text("Opus 模型", "custom-opus")?;
    app.press("保存设置")?;
    app.wait_for("模型设置")?;
    let claude = std::fs::read_to_string(temp.path().join(".claude/settings.json")).unwrap();
    assert!(claude.contains("custom-sonnet") && claude.contains("custom-opus"));
    app.press("Codex")?;
    app.press("配置")?;
    app.wait_for("保存并切换")?;
    app.type_text("自动压缩阈值", "10000")?;
    app.press("保存并切换")?;
    app.wait_for("使用中")?;
    let saved = std::fs::read_to_string(&config).unwrap();
    assert!(
        saved.contains("demo-1399") && saved.contains("model_auto_compact_token_limit = 10000")
    );
    app.press("编辑当前配置")?;
    app.wait_for("保存并切换")?;
    let external = format!("{saved}\n# external\n");
    std::fs::write(&config, &external).unwrap();
    app.press("保存并切换")?;
    app.wait_for("配置已被其他程序修改。请返回模型列表，重新打开配置。")?;
    app.wait_for("推理强度")?;
    app.press("返回模型列表")?;
    assert_eq!(std::fs::read_to_string(&config).unwrap(), external);
    app.press("Gemini CLI")?;
    app.press("模型设置")?;
    app.wait_for("启用会话恢复点")?;
    app.wait_for("显示内存占用")?;
    app.type_text("会话轮数上限（-1 不限）", "8")?;
    app.press("保存设置")?;
    app.wait_for("设置已保存")?;
    let settings = std::fs::read_to_string(temp.path().join(".gemini/settings.json")).unwrap();
    assert!(settings.contains("\"maxSessionTurns\": 8"));
    app.press("更多 Agent")?;
    app.type_text("搜索", "OpenClaw")?;
    app.press("OpenClaw")?;
    app.press("配置")?;
    app.wait_for("最大并发数")?;
    app.type_text("最大并发数", "3")?;
    app.type_text("超时时间（秒）", "0")?;
    app.press("保存并切换")?;
    app.wait_for("超时时间（秒）: 请填写正整数")?;
    let claw = temp.path().join(".openclaw/openclaw.json");
    assert!(!claw.exists());
    app.type_text("超时时间（秒）", "60")?;
    app.press("保存并切换")?;
    app.wait_for("使用中")?;
    let settings = std::fs::read_to_string(claw).unwrap();
    assert!(
        settings.contains("\"maxConcurrent\": 3") && settings.contains("\"timeoutSeconds\": 60")
    );
    app.press("更多 Agent")?;
    app.type_text("搜索", "Cherry Studio")?;
    app.press("Cherry Studio")?;
    app.press("连接信息")?;
    app.wait_for("复制模型 ID")?;
    app.wait_for("复制地址")?;
    app.press("返回模型列表")?;
    app.press("Codex")?;
    app.press("提供商")?;
    app.press("添加提供商")?;
    app.wait_for("自动同步可用的 MCP、技能和提示词")?;
    assert!(!app.shows("检测同步能力"));
    assert!(!app.shows("获取网站图标"));
    app.press("技能")?;
    app.wait_for("review")?;
    app.press("选择")?;
    app.wait_for("已选 0 个")?;
    app.press("全部 1")?;
    app.wait_for("已选 1 个")?;
    app.press("按 Agent")?;
    app.wait_for("Claude Code")?;
    app.press("Claude Code")?;
    app.press("启用")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press("取消".into()))?;
    assert!(!temp.path().join(".claude/skills/review").exists());
    app.press("启用")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press(
        "分配 1 个技能给 1 个 Agent".into(),
    ))?;
    app.wait_for("已安装 1 · 已保留 0 · 失败 0")?;
    assert!(temp.path().join(".claude/skills/review/SKILL.md").exists());
    app.press_key("Escape")?;
    assert!(!app.shows("✓"));
    app.press("Claude Code · 已分配 · 关闭")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press("移除分配".into()))?;
    app.wait_for("已移除 1 · 已保留 0 · 失败 0")?;
    let local = temp.path().join(".claude/skills/review");
    assert!(!local.exists());
    std::fs::create_dir_all(&local).unwrap();
    std::fs::write(local.join("SKILL.md"), "local").unwrap();
    app.press("MCP")?;
    app.press("技能")?;
    app.press("Claude Code · 本地同名，已保留")?;
    app.wait_for("接管并保留本地内容")?;
    app.wait_for("替换为来源版本")?;
    app.press("删除本地技能")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press("取消".into()))?;
    assert_eq!(
        std::fs::read_to_string(local.join("SKILL.md")).unwrap(),
        "local"
    );
    app.press_key("Escape")?;
    std::fs::remove_file(local.join("SKILL.md")).unwrap();
    std::fs::remove_dir(local).unwrap();
    let batch = ["local-a", "local-b"].map(|id| temp.path().join(".claude/skills").join(id));
    for dir in &batch {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("SKILL.md"), "local").unwrap();
    }
    app.press("Agent 配置")?;
    app.press("Claude Code")?;
    app.wait_for("已安装技能 · 2")?;
    app.press("已安装技能 · 2")?;
    app.wait_for("local-a")?;
    app.press("选择")?;
    app.wait_for("已选 0 个")?;
    app.press("全部")?;
    app.wait_for("已选 2 个")?;
    app.press("删除本地技能")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press("删除本地技能".into()))?;
    app.wait_for("已删除 2 个本地技能")?;
    assert!(batch.iter().all(|dir| !dir.exists()));
    app.press("返回 Agent 配置")?;
    app.press("Codex")?;
    app.press("设置")?;
    app.wait_for("label:开机启动开关")?;
    for section in ["界面与语言", "启动与窗口", "自动同步", "技能管理"] {
        app.wait_for(section)?;
    }
    app.press("15 分钟")?;
    assert_eq!(
        pica::Preferences::load(temp.path()).unwrap().sync_minutes,
        15
    );
    app.press("启用自动同步")?;
    assert_eq!(
        pica::Preferences::load(temp.path()).unwrap().sync_minutes,
        0
    );
    app.press("label:开机启动开关")?;
    app.wait_until("launch at login enabled", Duration::from_secs(5), |_| {
        temp.path().join("mock-startup").exists()
    })?;
    std::fs::remove_file(temp.path().join("mock-startup")).unwrap();
    app.press("技能")?;
    app.press("设置")?;
    app.wait_for("label:开机启动开关")?;
    app.press("label:开机启动开关")?;
    app.wait_until(
        "launch at login enabled again",
        Duration::from_secs(5),
        |_| temp.path().join("mock-startup").exists(),
    )?;
    #[cfg(unix)]
    {
        app.press("软链接")?;
        app.press("技能")?;
        app.press("Claude Code · 启用")?;
        app.answer_dialog(nsh_testing::DialogAnswer::Press(
            "分配 1 个技能给 1 个 Agent".into(),
        ))?;
        app.wait_for("已安装 1 · 已保留 0 · 失败 0")?;
        assert!(!app.shows("✓"));
        let target = temp.path().join(".claude/skills/review");
        assert!(target.is_symlink());
        app.press("Claude Code · 已分配 · 关闭")?;
        app.answer_dialog(nsh_testing::DialogAnswer::Press("移除分配".into()))?;
        app.wait_for("已移除 1 · 已保留 0 · 失败 0")?;
        assert!(!target.is_symlink());
        app.press("设置")?;
        app.wait_for("label:开机启动开关")?;
        assert!(temp.path().join("mock-startup").exists());
    }
    app.set_viewport(nsh_core::Size::new(px(390.), px(844.)))?;
    app.wait_for("展开侧栏")?;
    app.press("English")?;
    app.wait_for("Automatic sync")?;
    app.wait_for("Appearance")?;
    app.wait_for("Preferences saved")?;
    app.wait_for("label:Launch at login toggle")?;
    app.press("label:Launch at login toggle")?;
    app.wait_until("launch at login disabled", Duration::from_secs(5), |_| {
        !temp.path().join("mock-startup").exists()
    })?;
    assert!(!app.shows("Check for updates"));
    app.press("About")?;
    app.wait_for("About Pica")?;
    app.wait_for(concat!("Pica ", env!("CARGO_PKG_VERSION")))?;
    app.wait_for("Release notes")?;
    app.wait_for("Check for updates")?;
    app.press("Check for updates")?;
    app.wait_for("Up to date")?;
    assert!(app.pending_dialog().is_none());
    app.set_viewport(nsh_core::Size::new(px(760.), px(640.)))?;
    app.press("Settings")?;
    let saved_close = || pica::Preferences::load(temp.path()).unwrap().close_action;
    app.press("Quit")?;
    assert!(saved_close() == pica::CloseAction::Quit);
    app.press("Ask next time")?;
    assert!(saved_close() == pica::CloseAction::Ask);
    app.press("Dark")?;
    app.press("System")?;
    app.press("简体中文")?;
    app.wait_for("主题")?;
    assert!(!app.shows("检查更新"));
    app.press("关于")?;
    app.wait_for("关于 Pica")?;
    app.press("自动下载并安装，下次启动生效")?;
    app.type_text("更新代理（留空使用系统设置）", "http://127.0.0.1:7890")?;
    app.press("保存更新设置")?;
    let update_settings = pica::updates::Settings::load(temp.path()).unwrap();
    assert!(update_settings.automatic && update_settings.install);
    assert_eq!(update_settings.proxy, "http://127.0.0.1:7890");
    app.wait_for("反馈问题")?;
    app.press("检查更新")?;
    app.wait_for("已是最新版本")?;
    assert!(app.pending_dialog().is_none());
    app.press("提供商")?;
    app.press("添加提供商")?;
    app.wait_for("保存提供商")?;
    app.press("提供商")?;
    app.press("编辑来源")?;
    app.wait_for("API 密钥（地址不变时可留空沿用）")?;
    app.type_text("API 密钥（地址不变时可留空沿用）", "new")?;
    app.wait_for("自动同步可用的 MCP、技能和提示词")?;
    // The listener deliberately never responds. Save and removal must still work.
    app.press("保存提供商")?;
    app.wait_for("模型与提供商")?;
    assert!(
        Store::load(temp.path())
            .unwrap()
            .sources
            .contains_key("test")
    );
    app.press("提供商")?;
    app.press("移除")?;
    app.press("确认移除")?;
    app.wait_for_gone("确认移除", Duration::from_secs(5))?;
    app.wait_for("已移除 test，已写入 Agent 的配置不变")?;
    app.wait_for("添加提供商")?;
    drop(listener);
    assert!(
        !Store::load(temp.path())
            .unwrap()
            .sources
            .contains_key("test")
    );
    app.press("模型")?;
    app.wait_for("模型与提供商")?;
    app.press("Agent 配置")?;
    app.press("高级配置")?;
    app.wait_for("编辑 config.toml")?;
    app.press("MCP")?;
    app.wait_for("MCP 服务器")?;
    app.press_window_close("main")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press("最小化到托盘".into()))?;
    assert!(saved_close() == pica::CloseAction::Tray);
    assert!(!app.window_state("main")?.unwrap().visible);
    app.reopen()?;
    let restored = app.window_state("main")?.unwrap();
    assert!(restored.visible && restored.focused);
    app.press("设置")?;
    app.wait_for("主题")?;
    app.press_window_close("main")?;
    assert!(!app.window_state("main")?.unwrap().visible);
    app.reopen()?;
    assert!(app.window_state("main")?.unwrap().visible);
    drop(app);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    Store::change(temp.path(), |store| {
        let mut source = Source::new(
            plugins::pages()?[0],
            &endpoint,
            "private-test-key".into(),
            "",
        )?;
        source.skip_mcp = true;
        source.skip_library = true;
        for model in ["first", "second"] {
            source.models.insert(model.into(), "test".into());
        }
        store.sources.insert("work".into(), source);
        Ok(String::new())
    })
    .map_err(|err| err.to_string())?;
    let mut timed = EngineConfig::new(root());
    timed.clock = nsh_engine::Clock::manual(std::time::SystemTime::UNIX_EPOCH);
    let mut app = nsh_testing::Headless::start(timed).map_err(|err| err.to_string())?;
    app.wait_for("立即同步")?;
    app.fast_forward(Duration::from_secs(301))?;
    app.press("设置")?;
    app.wait_for("自动同步")?;
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    listener.set_nonblocking(false).unwrap();
    let server = std::thread::spawn(move || {
        use std::io::{BufRead, BufReader, Write};
        for body in [
            r#"{"data":[{"id":"timed"}]}"#,
            r#"{"data":[{"id":"first"},{"id":"second"}]}"#,
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            let mut lines = BufReader::new(&stream).lines().map(Result::unwrap);
            assert!(lines.next().unwrap().starts_with("GET /v1/models "));
            lines.take_while(|line| !line.is_empty()).for_each(drop);
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    app.press("1 分钟")?;
    app.fast_forward(Duration::from_secs(61))?;
    app.wait_for("work：已同步 1 个模型、0 个技能、0 个 MCP、0 组提示词")?;
    app.press("启用自动同步")?;
    app.fast_forward(Duration::from_secs(121))?;
    app.wait_for("偏好已保存")?;
    app.press("立即同步")?;
    app.wait_for("work：已同步 2 个模型、0 个技能、0 个 MCP、0 组提示词")?;
    server.join().unwrap();
    drop(app);
    let mut config_ui = EngineConfig::new(root());
    config_ui.viewport = nsh_core::Size::new(px(960.), px(720.));
    let mut app = nsh_testing::Headless::start(config_ui).map_err(|err| err.to_string())?;
    app.wait_for("模型与提供商")?;
    app.wait_for("立即同步")?;
    app.press("Agent 配置")?;
    app.wait_for("2 个模型")?;
    app.press("按来源分组")?;
    app.wait_for("second")?;
    app.press("按来源分组")?;
    for agent in pica::agents::all().map_err(|err| err.to_string())? {
        use pica::agents::ModelAction;
        if !app.shows(agent.title) {
            app.press("更多 Agent")?;
            app.type_text("搜索", agent.title)?;
        }
        app.press(agent.title)
            .map_err(|err| format!("{}: {err}", agent.id))?;
        let action = match agent.model_action() {
            ModelAction::Switch => "切换",
            ModelAction::Add => "添加模型",
            ModelAction::Export => "生成导入文件",
            ModelAction::Manual => "连接信息",
        };
        app.wait_for(action)
            .map_err(|err| format!("{}: {err}", agent.id))?;
        app.press(if agent.model_action() == ModelAction::Manual {
            action
        } else {
            "配置"
        })?;
        app.wait_for("主模型")
            .map_err(|err| format!("{}: {err}", agent.id))?;
        app.wait_for("复制地址")?;
        assert!(!app.shows("private-test-key"), "{}", agent.id);
        if agent.model_action() == ModelAction::Manual {
            app.wait_for("复制模型 ID")?;
        } else if !agent.options().is_empty() {
            app.wait_for("保存并切换")?;
        }
        app.press("返回模型列表")?;
    }
    Ok(())
}
