use super::*;
use nsh_longbridge as lb;
mod form;
use form::{apply_thinking, choice_label, settings_form};
use pica::{
    agents::{self, Agent, ModelAction},
    search,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

const PINNED: [&str; 4] = ["codex", "claude", "gemini", "opencode"];

/// How long a copy button shows the check mark before returning to the copy glyph.
const COPIED_FEEDBACK_MS: u64 = 1200;

type ModelPath = (String, String);

#[derive(Clone, PartialEq)]
enum CatalogRow {
    Model(usize),
    Path(ModelPath, usize),
}

fn path_rows(
    rows: &[search::Model],
    hits: &[usize],
    folded: &BTreeSet<ModelPath>,
) -> Vec<CatalogRow> {
    let mut groups = BTreeMap::<(&str, &str), Vec<usize>>::new();
    let mut order = Vec::new();
    for &index in hits {
        let row = &rows[index];
        let path = row.id.rsplit_once('/').map_or("", |(path, _)| path);
        let key = (row.source.as_str(), path);
        let group = groups.entry(key).or_default();
        if group.is_empty() {
            order.push(key);
        }
        group.push(index);
    }
    let mut result = Vec::with_capacity(hits.len() + order.len());
    for (source, path) in order {
        let group = &groups[&(source, path)];
        if !path.is_empty() {
            let key = (source.to_owned(), path.to_owned());
            let collapsed = folded.contains(&key);
            result.push(CatalogRow::Path(key, group.len()));
            if collapsed {
                continue;
            }
        }
        result.extend(group.iter().copied().map(CatalogRow::Model));
    }
    result
}

#[test]
fn collapsed_paths_are_scoped_to_the_source_and_parent_path() {
    let rows = [
        ("work", "team/a/first"),
        ("home", "team/a/first"),
        ("work", "team/b/first"),
        ("work", "plain"),
        ("work", "team/a/second"),
    ]
    .map(|(name, id)| {
        let mut row = search::Model::default();
        row.source = name.into();
        row.id = id.into();
        row
    });
    let closed = [("work".into(), "team/a".into())].into();
    let visible = path_rows(&rows, &[0, 1, 2, 3, 4], &closed);
    assert!(matches!(visible.first(), Some(CatalogRow::Path(_, 2))));
    let models: Vec<_> = visible
        .iter()
        .filter_map(|item| match item {
            CatalogRow::Model(index) => Some(*index),
            CatalogRow::Path(_, _) => None,
        })
        .collect();
    assert_eq!(models, [1, 2, 3]);
}

fn operation(agent: Agent) -> (&'static str, &'static str) {
    match agent.model_action() {
        ModelAction::Export => ("form.export", "form.exported"),
        ModelAction::Add => ("form.add", "form.added"),
        ModelAction::Switch => ("form.switch", "form.switched"),
        ModelAction::Manual => ("models.connect", "models.inApp"),
    }
}

fn copy_row(session: Session, label: String, value: String, button: String) -> AnyElement {
    let copied = signal(false);
    let copy_value = value.clone();
    let copy_button = button.clone();
    let copy = dynamic(move || {
        if copied.get() {
            icon_action(
                Lucide::Check,
                t!("editor.copied"),
                lb::ButtonVariant::Secondary,
                || {},
            )
        } else {
            let value = copy_value.clone();
            let button = copy_button.clone();
            icon_action(
                Lucide::Copy,
                button,
                lb::ButtonVariant::Outline,
                move || {
                    let value = value.clone();
                    copied.set(true);
                    session.note(t!("editor.copied"));
                    spawn(async move {
                        let _ = nsh_core::element::set_clipboard_text(value).await;
                    });
                    set_timeout(Duration::from_millis(COPIED_FEEDBACK_MS), move || {
                        copied.set(false)
                    });
                },
            )
        }
    });
    toolbar()
        .child(text(label).w(px(128.)))
        .child(text(value).flex_1().min_w(px(150.)))
        .child(copy)
        .into_element()
}

fn profile_fields(
    session: Session,
    agent: Agent,
    provider: Signal<String>,
    model: Signal<String>,
) -> AnyElement {
    effect(move || {
        let data = session.data.get();
        let selected = model.get();
        if !selected.is_empty()
            && !data
                .sources
                .get(&provider.get())
                .is_some_and(|source| source.models.contains_key(&selected))
        {
            model.set(String::new());
        }
    });
    let manual = agent.model_action() == ModelAction::Manual;
    let sources = move || {
        session
            .data
            .get()
            .sources
            .iter()
            .filter(|(_, source)| manual || agent.accepts(&source.kind))
            .map(|(name, _)| name.clone())
            .collect()
    };
    view()
        .gap_4()
        .child(text(t!(match agent.model_action() {
            ModelAction::Switch => "profile.switch",
            ModelAction::Add => "profile.add",
            ModelAction::Export => "models.import",
            ModelAction::Manual => "profile.manual",
        })))
        .child(
            toolbar()
                .child(text(t!("source.name")).w(px(128.)))
                .child(picker(t!("models.source"), provider, sources)),
        )
        .child(dynamic(move || {
            let data = session.data.get();
            let Some(source) = data.sources.get(&provider.get()) else {
                return view().into_element();
            };
            let mut details = view().gap_3().child(
                toolbar()
                    .child(text(t!("profile.model")).w(px(128.)))
                    .child(picker(t!("models.sourceModel"), model, move || {
                        session
                            .data
                            .get()
                            .sources
                            .get(&provider.get())
                            .map(|source| source.models.keys().cloned().collect())
                            .unwrap_or_default()
                    })),
            );
            if manual {
                if source.models.contains_key(&model.get()) {
                    details = details.child(copy_row(
                        session,
                        t!("profile.id"),
                        model.get(),
                        t!("models.copyId"),
                    ));
                }
                for protocol in source.protocols() {
                    if let Ok(url) = source.connection_url(protocol) {
                        let label = match protocol {
                            "openai" => "Responses",
                            "chat" => "Chat Completions",
                            "anthropic" => "Messages",
                            _ => "Gemini",
                        };
                        details = details.child(copy_row(
                            session,
                            label.into(),
                            url,
                            t!("models.copyUrl"),
                        ));
                    }
                }
            } else if let Ok(url) = agent.model_endpoint(source) {
                details = details.child(copy_row(
                    session,
                    t!("profile.url"),
                    url,
                    t!("models.copyUrl"),
                ));
            }
            details.into_element()
        }))
        .into_element()
}

fn profile(
    session: Session,
    agent: Agent,
    provider: String,
    model: String,
    close: Signal<Option<(String, String)>>,
) -> AnyElement {
    let provider = signal(provider);
    let model = signal(model);
    let mut form = view()
        .gap_4()
        .max_w(px(760.))
        .child(heading(agent.title))
        .child(profile_fields(session, agent, provider, model));
    if agent.model_action() == ModelAction::Export
        && let Ok(path) = home().and_then(|root| agent.path(&root, 0))
    {
        form = form.child(text(path.display().to_string()));
    }
    let mut buttons = toolbar().child(icon_action(
        Lucide::ArrowLeft,
        t!("profile.back"),
        lb::ButtonVariant::Outline,
        move || close.set(None),
    ));
    if agent.model_action() != ModelAction::Manual {
        buttons = buttons.child(dynamic(move || {
            let name = provider.get();
            let id = model.get();
            if !session
                .data
                .get()
                .sources
                .get(&name)
                .is_some_and(|source| source.models.contains_key(&id))
            {
                return text(t!("profile.choose")).into_element();
            }
            let target = (name.clone(), id.clone());
            toolbar()
                .child(action_icon(
                    Lucide::ArrowRightLeft,
                    t!(operation(agent).0),
                    true,
                    move || {
                        session.apply_model(agent, target.0.clone(), target.1.clone(), move || {
                            close.set(None)
                        });
                    },
                ))
                .into_element()
        }));
    }
    view()
        .flex_1()
        .gap_3()
        .child(scroll().flex_1().child(form))
        .child(buttons)
        .into_element()
}

#[derive(Clone, PartialEq)]
pub struct Draft {
    pub form: bool,
    save_label: &'static str,
    target: Option<(String, String)>,
    agent: &'static str,
    path: PathBuf,
    original: Vec<u8>,
    content: String,
    companions: Vec<agents::Change>,
}

impl Draft {
    fn selected_files(
        &self,
        agent: Agent,
        selection: Option<(Signal<String>, Signal<String>)>,
    ) -> Result<(String, Vec<agents::Change>)> {
        let Some((provider, model)) = selection else {
            return Ok((self.content.clone(), self.companions.clone()));
        };
        let mut updated = Session::model_files(
            agent,
            &provider.get_untracked(),
            &model.get_untracked(),
            t!("profile.choose"),
            t!("source.missing"),
            t!("editor.missingOptions"),
        )?
        .into_iter();
        let (path, original, bytes) = updated.next().context(t!("editor.missingOptions"))?;
        let companions: Vec<_> = updated.collect();
        anyhow::ensure!(
            path == self.path
                && original == self.original
                && companions.len() == self.companions.len()
                && companions
                    .iter()
                    .zip(&self.companions)
                    .all(|(next, old)| next.0 == old.0 && next.1 == old.1),
            "{}",
            t!("profile.changed")
        );
        Ok((String::from_utf8(bytes)?, companions))
    }
}

#[derive(Clone, PartialEq)]
pub(super) enum ModelTest {
    Running,
    Complete { passed: bool, text: String },
}

impl Session {
    fn apply_model(self, agent: Agent, name: String, model: String, done: impl FnOnce() + 'static) {
        let message = t!(
            operation(agent).1,
            agent = agent.title,
            model = model.clone()
        );
        let missing_source = t!("source.missing");
        self.run_result(
            move || {
                let root = home()?;
                let store = Store::load(&root)?;
                let files = store
                    .sources
                    .get(&name)
                    .context(missing_source)?
                    .changes(&root, agent.id, "model", &model)?;
                let undo = agents::ModelUndo::save(files)?;
                Ok((message, undo))
            },
            move |undo| {
                self.model_undo.set(Some(Rc::new(undo)));
                self.config_revision.update(|revision| *revision += 1);
                done();
            },
        );
    }
    fn model_files(
        agent: Agent,
        name: &str,
        model: &str,
        missing_model: String,
        missing_source: String,
        missing_options: String,
    ) -> Result<Vec<agents::Change>> {
        let root = home()?;
        let store = Store::load(&root)?;
        let source = store.sources.get(name).context(missing_source)?;
        anyhow::ensure!(source.models.contains_key(model), missing_model);
        let mut files = source.changes(&root, agent.id, "model", model)?;
        let path = agent.path(&root, agent.option_file())?;
        let index = files
            .iter()
            .position(|change| change.0 == path)
            .context(missing_options)?;
        files.swap(0, index);
        Ok(files)
    }
    fn prepare_model(self, agent: Agent, name: String, model: String) {
        let missing_model = t!("profile.choose");
        let missing_source = t!("source.missing");
        let missing_options = t!("editor.missingOptions");
        self.open(
            true,
            "editor.save",
            Some((name.clone(), model.clone())),
            move || {
                Self::model_files(
                    agent,
                    &name,
                    &model,
                    missing_model,
                    missing_source,
                    missing_options,
                )
            },
        );
    }
    fn open(
        self,
        form: bool,
        save_label: &'static str,
        target: Option<(String, String)>,
        load: impl FnOnce() -> Result<Vec<agents::Change>> + Send + 'static,
    ) {
        if self.busy.get_untracked() {
            let original = (self.section.get_untracked(), self.agent.get_untracked());
            self.queued.with(|queue| {
                queue.push_back(Box::new(move || {
                    let current = (self.section.get_untracked(), self.agent.get_untracked());
                    if original == current && self.draft.get_untracked().is_none() {
                        self.open(form, save_label, target, load);
                    } else {
                        self.fail(t!("editor.pending"));
                        self.finish_operation();
                    }
                }));
            });
            return;
        }
        self.busy.set(true);
        self.clear_status();
        let agent = self.agent.get_untracked();
        let no_files = t!("editor.noFiles");
        self.task(async move {
            let result = blocking(move || -> Result<_> {
                let mut files = load()?.into_iter();
                let (path, original, bytes) = files.next().context(no_files)?;
                Ok(Draft {
                    form,
                    save_label,
                    target,
                    agent,
                    path,
                    original,
                    content: String::from_utf8(bytes)?,
                    companions: files.collect(),
                })
            })
            .await;
            match result {
                Ok(Ok(draft)) => self.draft.set(Some(Rc::new(draft))),
                Ok(Err(err)) => self.fail(format!("{err:#}")),
                Err(err) => self.fail(err.to_string()),
            }
            self.finish_operation();
        });
    }
    pub fn preview(self, name: String, kind: &'static str, id: String) {
        let agent = self.agent.get();
        let missing_source = t!("source.missing");
        self.open(false, "resource.write", None, move || {
            let root = home()?;
            Store::load(&root)?
                .sources
                .get(&name)
                .context(missing_source)?
                .changes(&root, agent, kind, &id)
        })
    }
}
fn confirm_discard(session: Session, done: impl FnOnce() + 'static) {
    let answer = nsh_base::alert_dialog()
        .title(t!("editor.unsaved"))
        .description(t!("editor.discardHint"))
        .action("discard", t!("editor.discard"))
        .cancel("keep", t!("editor.keepEditing"))
        .close_on_escape(true)
        .show();
    session.task(async move {
        if let Ok(result) = answer.await
            && result.action.as_deref() == Some("discard")
        {
            done();
        }
    });
}

pub fn editor(session: Session, file: Rc<Draft>) -> AnyElement {
    if file.form
        && let Ok(agent) = agents::get(file.agent)
    {
        return settings_form(session, agent, file);
    }
    let draft = signal(SharedString::from(file.content.clone()));
    let language = match file.path.extension().and_then(|ext| ext.to_str()) {
        _ if file.path.ends_with(".env") => "text",
        Some("toml") => "toml",
        Some("yaml" | "yml") => "yaml",
        Some("md") => "markdown",
        _ => "json",
    };
    let backup = file.path.with_added_extension("pica.bak");
    let previous_draft = signal(None::<SharedString>);
    let panel = view()
        .flex_1()
        .gap_3()
        .child(text(file.path.display().to_string()).text_sm())
        .child(text(t!("editor.warning")).text_sm());
    let mut editors = view().flex_1().gap_2().child(code(draft, language));
    let mut companions = vec![];
    for (path, _, updated) in &file.companions {
        let content = signal(SharedString::from(
            String::from_utf8_lossy(updated).into_owned(),
        ));
        let syntax = match path.extension().and_then(|ext| ext.to_str()) {
            Some("toml") => "toml",
            Some("yml" | "yaml") => "yaml",
            _ => "json",
        };
        editors = editors
            .child(text(path.display().to_string()))
            .child(code(content, syntax));
        companions.push(content);
    }
    let companions = Rc::new(companions);
    let edited = {
        let companions = companions.clone();
        let file = file.clone();
        move || {
            draft.get_untracked().as_ref() != file.content
                || companions
                    .iter()
                    .zip(&file.companions)
                    .any(|(signal, (_, _, original))| signal.get_untracked().as_bytes() != original)
        }
    };
    let cancel = {
        let edited = edited.clone();
        move || {
            let close = move || {
                session.draft.set(None);
                session.clear_status();
            };
            if edited() {
                confirm_discard(session, close);
            } else {
                close();
            }
        }
    };
    bind_shortcut("escape", cancel.clone());
    let mut buttons = toolbar().child(action_icon(Lucide::X, t!("editor.cancel"), false, cancel));
    if backup.is_file() && !backup.is_symlink() {
        buttons = buttons.child(dynamic(move || {
            if previous_draft.get().is_some() {
                return action_icon(
                    Lucide::RotateCcw,
                    t!("editor.restoreDraft"),
                    false,
                    move || {
                        if let Some(previous) = previous_draft.get_untracked() {
                            draft.set(previous);
                            previous_draft.set(None);
                        }
                    },
                );
            }
            let backup = backup.clone();
            let edited = edited.clone();
            action_icon(
                Lucide::RotateCcwClock,
                t!("editor.backup"),
                false,
                move || {
                    let load = {
                        let backup = backup.clone();
                        move || match std::fs::read_to_string(&backup) {
                            Ok(value) => {
                                previous_draft.set(Some(draft.get_untracked()));
                                draft.set(value.into());
                            }
                            Err(error) => session.fail(error.to_string()),
                        }
                    };
                    if edited() {
                        let answer = nsh_base::alert_dialog()
                            .title(t!("editor.unsaved"))
                            .description(t!("editor.backupHint"))
                            .action("preview", t!("editor.backup"))
                            .cancel("keep", t!("editor.keepEditing"))
                            .close_on_escape(true)
                            .show();
                        session.task(async move {
                            if let Ok(result) = answer.await
                                && result.action.as_deref() == Some("preview")
                            {
                                load();
                            }
                        });
                    } else {
                        load();
                    }
                },
            )
        }));
    }
    let save_label = t!(file.save_label);
    let save = move || {
        let mut changes = vec![(
            file.path.clone(),
            file.original.clone(),
            draft.get().as_bytes().to_vec(),
        )];
        for ((path, original, _), content) in file.companions.iter().zip(companions.iter()) {
            changes.push((
                path.clone(),
                original.clone(),
                content.get().as_bytes().to_vec(),
            ));
        }
        let result = agents::save_all(&changes);
        match result {
            Ok(message) => {
                session.draft.set(None);
                session.config_revision.update(|revision| *revision += 1);
                session.note(message)
            }
            Err(err) => session.fail(err.to_string()),
        }
    };
    bind_shortcut("mod+s", save.clone());
    buttons = buttons.child(action_icon(Lucide::Check, save_label, true, save));
    panel
        .child(dynamic(move || {
            if previous_draft.get().is_some() {
                text(t!("editor.viewingBackup")).into_element()
            } else {
                view().into_element()
            }
        }))
        .child(editors)
        .child(buttons)
        .into_element()
}
pub fn choose_agent(session: Session, kind: &'static str) -> AnyElement {
    let Ok(plugins) = agents::all() else {
        return text(t!("profile.registryError")).into_element();
    };
    let choices = plugins
        .iter()
        .filter(|plugin| match kind {
            "skill" => plugin.skills,
            "mcp" => !plugin.mcp.is_empty(),
            "prompt" => plugin.instructions().is_some(),
            _ => true,
        })
        .map(|plugin| nsh_longbridge::SelectItem::new(plugin.id, plugin.title))
        .collect::<Vec<_>>();
    let select = nsh_longbridge::select()
        .items(choices)
        .render_item(|entry: &nsh_longbridge::SelectEntry| {
            view()
                .flex_1()
                .flex_row()
                .items_center()
                .gap_2()
                .min_w(px(0.))
                .child(agent_icon(&entry.value))
                .child(text(entry.title.clone()).flex_1().truncate())
        })
        .searchable(true)
        .content_style(|style| style.w(px(280.)))
        .placeholder(if kind == "model" {
            t!("form.more")
        } else {
            "Agent".to_owned()
        })
        .accessibility_label("Agent")
        .value(move || (kind != "model").then(|| SharedString::from(session.agent.get())))
        .on_change(move |value: &Option<SharedString>| {
            if let Some(value) = value
                && let Ok(plugin) = agents::get(value)
            {
                session.agent.set(plugin.id)
            }
        });
    if kind == "model" {
        select.align(Align::End).into_element()
    } else {
        select.into_element()
    }
}
// Lucide star path, filled for the selected favorite state.
const FILLED_STAR: Icon = Icon::new(
    "star-filled",
    "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='currentColor' stroke='currentColor' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M11.525 2.295a.53.53 0 0 1 .95 0l2.31 4.679a.53.53 0 0 0 .398.29l5.164.751a.53.53 0 0 1 .294.904l-3.736 3.642a.53.53 0 0 0-.152.47l.881 5.143a.53.53 0 0 1-.77.559l-4.619-2.429a.53.53 0 0 0-.494 0l-4.619 2.429a.53.53 0 0 1-.77-.559l.882-5.143a.53.53 0 0 0-.153-.47L3.355 8.919a.53.53 0 0 1 .294-.904l5.164-.75a.53.53 0 0 0 .398-.291z'/%3E%3C/svg%3E",
);

pub fn models(session: Session, configure: bool) -> AnyElement {
    let editing = signal(None::<(String, String)>);
    dynamic(move || {
        if let Some((name, model)) = editing.get()
            && let Ok(agent) = agents::get(session.agent.get())
        {
            profile(session, agent, name, model, editing)
        } else {
            model_list(session, configure, editing)
        }
    })
    .into_element()
}
fn model_list(
    session: Session,
    configure: bool,
    editing: Signal<Option<(String, String)>>,
) -> AnyElement {
    let (query, vendor, provider, favorites) = if configure {
        (
            session.agent_query,
            session.agent_vendor,
            session.agent_provider,
            session.agent_favorites,
        )
    } else {
        (
            session.model_query,
            session.model_vendor,
            session.model_provider,
            session.favorites,
        )
    };
    let compatible = computed(move || {
        let agent = configure
            .then(|| agents::get(session.agent.get()).ok())
            .flatten();
        Rc::new(
            session
                .data
                .get()
                .sources
                .iter()
                .filter(|(_, source)| {
                    agent.is_none_or(|agent| {
                        agent.model_action() == ModelAction::Manual || agent.accepts(&source.kind)
                    })
                })
                .map(|(name, _)| name.clone())
                .collect::<BTreeSet<_>>(),
        )
    });
    let index = computed(move || Rc::new(search::index(&session.data.get())));
    let rows = computed(move || {
        let rows = index.get();
        let names = compatible.get();
        if names.len() == session.data.get().sources.len() {
            return rows;
        }
        Rc::new(
            rows.iter()
                .filter(|row| names.contains(&row.source))
                .cloned()
                .collect::<Vec<_>>(),
        )
    });
    effect(move || {
        let source = provider.get();
        let manufacturer = vendor.get();
        if !source.is_empty() && !compatible.get().contains(&source) {
            provider.set(String::new())
        }
        if !manufacturer.is_empty()
            && !rows.get().iter().any(|row| {
                (source.is_empty() || row.source == source) && row.vendor == manufacturer
            })
        {
            vendor.set(String::new())
        }
    });
    let matches = computed(move || {
        let rows = rows.get();
        let mut matches = search::find(&rows, &query.get(), &vendor.get(), &provider.get());
        if favorites.get() {
            matches.retain(|index| rows[*index].favorite)
        }
        Rc::new(matches)
    });
    let current = computed(move || {
        if !configure {
            return None;
        }
        session.config_revision.get();
        agents::get(session.agent.get())
            .ok()?
            .configured_model(&home().ok()?, &session.data.get())
    });
    let grouped = signal(configure);
    let by_source = computed(move || grouped.get() && query.get().trim().is_empty());
    let folded = session.folded_paths;
    let hits = computed(move || {
        let hits = matches.get();
        if !configure && query.get().trim().is_empty() {
            return Rc::new(path_rows(&rows.get(), &hits, &folded.get()));
        }
        if !by_source.get() {
            return Rc::new(hits.iter().copied().map(CatalogRow::Model).collect());
        }
        let rows = rows.get();
        let mut seen = BTreeSet::new();
        let mut sources: Vec<_> = hits
            .iter()
            .copied()
            .filter(|index| seen.insert(&rows[*index].source))
            .collect();
        if let Some((Some(name), _)) = current.get() {
            sources.sort_by_key(|index| rows[*index].source != name);
        }
        Rc::new(sources.into_iter().map(CatalogRow::Model).collect())
    });
    let edit_model = move |agent: Agent, name: String, model: String| {
        if agent.options().is_empty() {
            editing.set(Some((name, model)))
        } else {
            session.prepare_model(agent, name, model);
        }
    };
    let effort_now = computed(move || {
        session.config_revision.get();
        let agent = agents::get(session.agent.get()).ok()?;
        let field = agent.options().iter().find(|field| field.id == "effort")?;
        let current = agent
            .path(&home().ok()?, agent.option_file())
            .ok()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|content| agent.option_value(&content, field.id).ok().flatten())
            .unwrap_or_default();
        Some(current)
    });
    let options = dynamic(move || {
        session.agent.get();
        let enter = switch_in();
        view()
            .bind_motion(&enter)
            .child(dynamic(move || {
                let Ok(agent) = agents::get(session.agent.get()) else {
                    return view().into_element();
                };
                let active = current.get();
                let effort = effort_now.get();
                let current_label = if let Some((source, model)) = &active {
                    source
                        .as_ref()
                        .map_or_else(|| model.clone(), |source| format!("{source} / {model}"))
                } else {
                    t!(match agent.model_action() {
                        ModelAction::Manual => "models.inApp",
                        ModelAction::Export => "models.import",
                        ModelAction::Add => "profile.add",
                        ModelAction::Switch => "profile.noCurrent",
                    })
                };
                let open = move |index, form| {
                    session.open(form, "editor.save", None, move || {
                        let path = agent.path(&home()?, index)?;
                        let bytes = pica::read(&path)?;
                        Ok(vec![(path, bytes.clone(), bytes)])
                    })
                };
                let mut controls = toolbar();
                if !agent.files.is_empty() {
                    controls = controls.child(action_icon(
                        Lucide::FilePen,
                        t!("form.editConfig"),
                        false,
                        move || open(0, false),
                    ));
                }
                if !agent.options().is_empty() {
                    controls = controls.child(action_icon(
                        Lucide::SlidersHorizontal,
                        t!("form.settings"),
                        false,
                        move || open(agent.option_file(), true),
                    ));
                }
                if agent.skills {
                    session.config_revision.get();
                    match home().and_then(|root| pica::local(&root, agent.id)) {
                        Ok(ids) => {
                            controls = controls.child(action_icon(
                                Lucide::Puzzle,
                                t!("skills.installed", count = ids.len()),
                                false,
                                move || session.navigate("agent-skills"),
                            ))
                        }
                        Err(error) => controls = controls.child(text(error.to_string()).text_sm()),
                    }
                }
                if !agent.files.is_empty()
                    || active.as_ref().is_some_and(|(source, _)| source.is_some())
                {
                    let mut menu = view().gap_2().child(action_icon(
                        Lucide::Plus,
                        t!("profile.addSource"),
                        false,
                        move || session.navigate("providers"),
                    ));

                    for (index, name) in agent.files.iter().enumerate() {
                        menu = menu.child(action_icon(
                            Lucide::FilePen,
                            t!("editor.open", name = name),
                            false,
                            move || open(index, false),
                        ));
                    }
                    if let Some((Some(source), model)) = active {
                        let pair = (source, model);
                        let edit = pair.clone();
                        menu = menu
                            .child(action_icon(
                                Lucide::SlidersHorizontal,
                                t!("profile.current"),
                                false,
                                move || {
                                    edit_model(agent, edit.0.clone(), edit.1.clone());
                                },
                            ))
                            .child(action_icon(
                                Lucide::Eye,
                                t!("models.preview"),
                                false,
                                move || {
                                    session.preview(pair.0.clone(), "model", pair.1.clone());
                                },
                            ));
                    }
                    controls = controls.child(
                        lb::popover()
                            .trigger(icon_trigger(Lucide::Ellipsis, t!("form.advanced")))
                            .child(menu),
                    );
                }
                let mut card = view()
                    .gap_2()
                    .p_4()
                    .rounded(|| theme().radius)
                    .bg(|| theme().muted)
                    .child(
                        text(t!("form.current", name = current_label))
                            .text_size(px(18.))
                            .truncate(),
                    )
                    .child(controls);
                if effort.is_some()
                    && let Some(field) = agent.options().iter().find(|field| field.id == "effort")
                    && !field.choices.is_empty()
                {
                    let agent_id = agent.id;
                    let items = field
                        .choices
                        .iter()
                        .map(|&choice| lb::SelectItem::new(choice, choice_label("effort", choice)))
                        .collect::<Vec<_>>();
                    card = card.child(
                        toolbar()
                            .child(
                                text(t!("option.effort"))
                                    .text_sm()
                                    .text_color(|| theme().muted_foreground),
                            )
                            .child(
                                lb::select()
                                    .items(items)
                                    .placeholder(t!("form.default"))
                                    .accessibility_label(t!("option.effort"))
                                    .value(move || {
                                        let value = effort_now.get().unwrap_or_default();
                                        (!value.is_empty()).then(|| SharedString::from(value))
                                    })
                                    .on_change(move |value: &Option<SharedString>| {
                                        apply_thinking(
                                            session,
                                            agent_id,
                                            value
                                                .as_ref()
                                                .map(ToString::to_string)
                                                .unwrap_or_default(),
                                        )
                                    }),
                            )
                            .child(icon_action(
                                Lucide::RotateCcw,
                                t!("form.reset"),
                                lb::ButtonVariant::Ghost,
                                move || apply_thinking(session, agent_id, String::new()),
                            )),
                    );
                }
                card.into_element()
            }))
            .into_element()
    });
    let compact_tabs = signal(false);
    let mut page = view().flex_1().gap_3();
    if configure {
        page = page
            .child(dynamic(move || {
                let selected = session.agent.get();
                let compact = compact_tabs.get();
                let mut tabs = lb::toggle_group()
                    .variant(lb::ToggleVariant::Outline)
                    .role(Some(AccessibilityRole::Radiogroup))
                    .accessibility_label(t!("nav.agents"))
                    .value(move || Some(vec![SharedString::from(session.agent.get())]))
                    .on_change(move |values: &Vec<SharedString>| {
                        if let Some(first) = values.first()
                            && let Ok(agent) = agents::get(first.as_str())
                        {
                            session.agent.set(agent.id);
                        }
                    });
                for id in PINNED
                    .into_iter()
                    .chain((!PINNED.contains(&selected)).then_some(selected))
                {
                    if let Ok(agent) = agents::get(id) {
                        let mut item = view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(agent_icon(id));
                        if compact && id != selected {
                            item = item.tooltip(lb::tooltip().child(text(agent.title)));
                        } else {
                            item = item.child(text(agent.title));
                        }
                        tabs = tabs.child(
                            lb::toggle_group_item()
                                .value(id)
                                .accessibility_label(agent.title)
                                .child(item),
                        );
                    }
                }
                toolbar()
                    .on_layout(move |bounds: &nsh_core::Bounds<nsh_core::Points>| {
                        compact_tabs.set(bounds.size.width < px(640.))
                    })
                    .child(tabs)
                    .child(choose_agent(session, "model"))
            }))
            .child(options);
    }
    let controls = toolbar()
        .child(
            view()
                .min_w(px(220.))
                .max_w(px(520.))
                .flex_1()
                .child(search_box(t!("models.search"), query)),
        )
        .child(picker(t!("models.source"), provider, move || {
            compatible.get().iter().cloned().collect()
        }))
        .child(picker(t!("models.vendor"), vendor, move || {
            rows.get()
                .iter()
                .filter(|row| provider.get().is_empty() || provider.get() == row.source)
                .map(|row| row.vendor.clone())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
        }))
        .child(toggle(t!("models.onlyStars"), favorites))
        .child(icon_action(
            Lucide::Eraser,
            t!("models.clear"),
            lb::ButtonVariant::Outline,
            move || {
                favorites.set(false);
                query.set(String::new());
                vendor.set(String::new());
                provider.set(String::new())
            },
        ));
    let controls = if configure {
        controls.child(toggle(t!("profile.group"), grouped))
    } else {
        controls.child(dynamic(move || {
            let paths: BTreeSet<_> = hits
                .get()
                .iter()
                .filter_map(|row| match row {
                    CatalogRow::Path(key, _) => Some(key.clone()),
                    CatalogRow::Model(_) => None,
                })
                .collect();
            if paths.is_empty() {
                return view().into_element();
            }
            let expand = paths.is_subset(&folded.get());
            icon_action(
                if expand {
                    Lucide::ChevronsUpDown
                } else {
                    Lucide::ChevronsDownUp
                },
                t!(if expand {
                    "models.expandPaths"
                } else {
                    "models.foldPaths"
                }),
                lb::ButtonVariant::Outline,
                move || {
                    folded.update(|closed| {
                        if expand {
                            closed.retain(|key| !paths.contains(key));
                        } else {
                            closed.extend(paths.iter().cloned());
                        }
                    });
                },
            )
        }))
    };
    let result = nsh_core::element::list(
        move || hits.get().len(),
        move |at| {
            dynamic(move || {
                let index = match hits.get().get(at.index()) {
                    None => return view().into_element(),
                    Some(CatalogRow::Model(index)) => *index,
                    Some(CatalogRow::Path(key, count)) => {
                        let key = key.clone();
                        let source = key.0.clone();
                        let collapsed = folded.get().contains(&key);
                        let label = format!("{}   {count}", key.1);
                        return toolbar()
                            .py_2()
                            .child(disclosure(label, collapsed, move || {
                                folded.update(|closed| {
                                    if !closed.remove(&key) {
                                        closed.insert(key.clone());
                                    }
                                });
                            }))
                            .child(
                                text(source)
                                    .text_sm()
                                    .text_color(|| theme().muted_foreground),
                            )
                            .into_element();
                    }
                };
                let data = session.data.get();
                let rows = rows.get();
                let Some(row) = rows.get(index) else {
                    return view().into_element();
                };
                let Some(source) = data.sources.get(&row.source) else {
                    return view().into_element();
                };
                let mut line = toolbar().gap_3().py_2();
                let mut info = view()
                    .min_w(px(100.))
                    .child(text(row.id.clone()).truncate())
                    .child(
                        text(format!("{}  /  {}   {}", row.source, row.vendor, row.label))
                            .text_sm()
                            .text_color(|| theme().muted_foreground)
                            .truncate(),
                    );
                let (name, id) = (row.source.clone(), row.id.clone());
                let test_key = (name.clone(), id.clone());
                if let Some(result) = session.model_tests.get().get(&test_key) {
                    let (message, passed) = match result {
                        ModelTest::Running => (t!("models.testing"), true),
                        ModelTest::Complete { text, passed } => (text.clone(), *passed),
                    };
                    info = info.child(
                        text(message)
                            .text_sm()
                            .number_of_lines(2)
                            .text_color(move || {
                                if passed {
                                    theme().foreground
                                } else {
                                    theme().destructive
                                }
                            })
                            .accessibility_live_region(|| LiveRegion::Polite),
                    );
                }
                if !configure {
                    let protocol = source.kind.clone();
                    let starred = row.favorite;
                    let pair = (name.clone(), id.clone());
                    let target = pair.clone();
                    let configure_model = move || {
                        let current = agents::get(session.agent.get_untracked());
                        if !current.is_ok_and(|agent| agent.accepts(&protocol))
                            && let Ok(plugins) = agents::all()
                            && let Some(agent) =
                                plugins.iter().find(|agent| agent.accepts(&protocol))
                        {
                            session.agent.set(agent.id);
                        }
                        session.agent_provider.set(name.clone());
                        session.agent_query.set(id.clone());
                        session.agent_vendor.set(String::new());
                        session.agent_favorites.set(false);
                        session.navigate("agents");
                    };
                    line = line
                        .child(icon_action(
                            if starred { FILLED_STAR } else { Lucide::Star },
                            t!(if starred {
                                "models.unstar"
                            } else {
                                "models.star"
                            }),
                            lb::ButtonVariant::Ghost,
                            move || {
                                let (source, model) = pair.clone();
                                session.run(move || {
                                    Store::change(&home()?, |store| {
                                        store.favorite(&source, &model, !starred)
                                    })
                                });
                            },
                        ))
                        .child(
                            lb::button()
                                .variant(lb::ButtonVariant::Ghost)
                                .flex_1()
                                .min_w(px(100.))
                                .h(px(50.))
                                .justify_start()
                                .on_press({
                                    let configure_model = configure_model.clone();
                                    move |_: &_| configure_model()
                                })
                                .child(mark(&row.icon, &source.favicon))
                                .child(info.flex_1()),
                        )
                        .child(icon_action(
                            Lucide::FlaskConical,
                            t!("models.test"),
                            lb::ButtonVariant::Ghost,
                            move || {
                                let (name, id) = target.clone();
                                let data = session.data.get_untracked();
                                let Some(source) = data.sources.get(&name) else {
                                    return;
                                };
                                let mut dialog = nsh_base::alert_dialog()
                                    .title(format!("{name} · {id}"))
                                    .description(t!("models.testCost"));
                                for protocol in source.protocols() {
                                    let label = match protocol {
                                        "openai" => "Responses",
                                        "chat" => "Chat Completions",
                                        "anthropic" => "Messages",
                                        _ => "Gemini",
                                    };
                                    dialog = dialog.action(protocol.to_owned(), label);
                                }
                                let answer = dialog
                                    .cancel("cancel", t!("editor.cancel"))
                                    .close_on_escape(true)
                                    .show();
                                session.task(async move {
                                    if let Ok(reply) = answer.await
                                        && let Some(protocol) = reply.action
                                        && protocol.as_str() != "cancel"
                                    {
                                        let protocol = protocol.to_string();
                                        let missing_source = t!("profile.noSource");
                                        let key = (name.clone(), id.clone());
                                        if matches!(
                                            session.model_tests.get_untracked().get(&key),
                                            Some(ModelTest::Running)
                                        ) {
                                            return;
                                        }
                                        session.model_tests.update(|tests| {
                                            tests.insert(key.clone(), ModelTest::Running);
                                        });
                                        let started = std::time::Instant::now();
                                        let result = blocking(move || {
                                            Store::load(&home()?)?
                                                .sources
                                                .get(&name)
                                                .context(missing_source)?
                                                .test_model(&id, &protocol)
                                        })
                                        .await;
                                        let passed = matches!(&result, Ok(Ok(_)));
                                        let message = match result {
                                            Ok(Ok(message)) => message,
                                            Ok(Err(error)) => format!(
                                                "{} · {} ms · {error:#}",
                                                t!("models.testFailed"),
                                                started.elapsed().as_millis()
                                            ),
                                            Err(error) => format!(
                                                "{} · {} ms · {error}",
                                                t!("models.testFailed"),
                                                started.elapsed().as_millis()
                                            ),
                                        };
                                        session.model_tests.update(|tests| {
                                            tests.insert(
                                                key,
                                                ModelTest::Complete {
                                                    passed,
                                                    text: message,
                                                },
                                            );
                                        });
                                    }
                                });
                            },
                        ))
                        .child(primary_icon_action(
                            Lucide::ArrowRightLeft,
                            t!("models.configure"),
                            configure_model,
                        ));
                    return line.into_element();
                }
                line = line
                    .child(mark(&row.icon, &source.favicon))
                    .child(info.flex_1());
                let Ok(agent) = agents::get(session.agent.get()) else {
                    return text(t!("profile.registryError")).into_element();
                };
                let active = current
                    .get()
                    .and_then(|(source, model)| (source.as_ref() == Some(&name)).then_some(model));
                let selected = signal(id);
                if by_source.get() {
                    let choices: Vec<_> = matches
                        .get()
                        .iter()
                        .map(|index| &rows[*index])
                        .filter(|entry| entry.source == name)
                        .map(|entry| entry.id.clone())
                        .collect();
                    if let Some(model) = active.as_ref().filter(|model| choices.contains(model)) {
                        selected.set(model.clone());
                    }
                    let count = choices.len();
                    let choices = signal(choices);
                    line = toolbar()
                        .py_2()
                        .child(mark(&source.icon, &source.favicon))
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(110.))
                                .child(text(name.clone()).truncate())
                                .child(
                                    text(t!("profile.count", count = count))
                                        .text_sm()
                                        .text_color(|| theme().muted_foreground),
                                ),
                        )
                        .child(picker(t!("models.sourceModel"), selected, move || {
                            choices.get()
                        }));
                }
                line.child(dynamic(move || {
                    let id = selected.get();
                    if id.is_empty() {
                        return text(t!("profile.choose")).into_element();
                    }
                    let name = name.clone();
                    if agent.model_action() == ModelAction::Manual {
                        return action_icon(Lucide::Plug, t!("models.connect"), false, move || {
                            editing.set(Some((name.clone(), id.clone())))
                        });
                    }
                    let mut buttons = toolbar();
                    if active.as_ref() == Some(&id) {
                        buttons =
                            buttons.child(text(t!("form.active")).text_color(|| theme().primary));
                    } else {
                        let pair = (name.clone(), id.clone());
                        buttons = buttons.child(action_icon(
                            Lucide::ArrowRightLeft,
                            t!(operation(agent).0),
                            true,
                            move || {
                                session.apply_model(agent, pair.0.clone(), pair.1.clone(), || {});
                            },
                        ));
                    }
                    let pair = (name.clone(), id.clone());
                    buttons = buttons.child(icon_action(
                        Lucide::SquarePen,
                        t!("profile.edit"),
                        lb::ButtonVariant::Outline,
                        move || {
                            edit_model(agent, pair.0.clone(), pair.1.clone());
                        },
                    ));
                    buttons.into_element()
                }))
                .into_element()
            })
        },
    )
    .keys(move || {
        let rows = rows.get();
        hits.get()
            .iter()
            .map(|item| match item {
                CatalogRow::Path((source, path), _) => (true, source.clone(), path.clone()),
                CatalogRow::Model(index) => {
                    (false, rows[*index].source.clone(), rows[*index].id.clone())
                }
            })
            .collect::<Vec<_>>()
    })
    .estimated_item_size(px(62.))
    .empty(text(t!(if configure {
        "profile.empty"
    } else {
        "models.empty"
    })))
    .flex_1();
    if session.data.get_untracked().sources.is_empty() {
        return page.child(add_source(session)).into_element();
    }
    page.child(controls)
        .child(
            text(move || {
                t!(
                    "models.count",
                    hits = matches.get().len(),
                    total = rows.get().len()
                )
            })
            .text_sm(),
        )
        .child(result)
        .into_element()
}
