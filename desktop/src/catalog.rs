use super::*;
use nsh_longbridge as lb;
use pica::{
    agents::{self, Agent, ModelAction},
    search,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

const PINNED: [&str; 4] = ["codex", "claude", "gemini", "opencode"];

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

fn copy_row(label: String, value: String, button: String) -> AnyElement {
    toolbar()
        .child(text(label).w(px(128.)))
        .child(text(value.clone()).flex_1().min_w(px(150.)))
        .child(icon_action(
            Lucide::Copy,
            button,
            lb::ButtonVariant::Outline,
            move || {
                let value = value.clone();
                spawn(async move {
                    let _ = nsh_core::element::set_clipboard_text(value).await;
                });
            },
        ))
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
                    details =
                        details.child(copy_row(t!("profile.id"), model.get(), t!("models.copyId")));
                }
                for protocol in source.protocols() {
                    if let Ok(url) = source.connection_url(protocol) {
                        let label = match protocol {
                            "openai" => "Responses",
                            "chat" => "Chat Completions",
                            "anthropic" => "Messages",
                            _ => "Gemini",
                        };
                        details = details.child(copy_row(label.into(), url, t!("models.copyUrl")));
                    }
                }
            } else if let Ok(url) = agent.model_endpoint(source) {
                details = details.child(copy_row(t!("profile.url"), url, t!("models.copyUrl")));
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
                .child(action(t!(operation(agent).0), true, move || {
                    session.apply_model(agent, target.0.clone(), target.1.clone());
                    close.set(None);
                }))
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
        )?
        .into_iter();
        let (path, original, bytes) = updated.next().context("缺少选项文件")?;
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

impl Session {
    fn apply_model(self, agent: Agent, name: String, model: String) {
        let message = t!(
            operation(agent).1,
            agent = agent.title,
            model = model.clone()
        );
        self.run_then(
            move || {
                let root = home()?;
                Store::load(&root)?
                    .sources
                    .get(&name)
                    .context("来源不存在")?
                    .apply(&root, agent.id, "model", &model)?;
                Ok(message)
            },
            move || self.config_revision.update(|revision| *revision += 1),
        );
    }
    fn model_files(
        agent: Agent,
        name: &str,
        model: &str,
        missing_model: String,
    ) -> Result<Vec<agents::Change>> {
        let root = home()?;
        let store = Store::load(&root)?;
        let source = store.sources.get(name).context("来源不存在")?;
        anyhow::ensure!(source.models.contains_key(model), missing_model);
        let mut files = source.changes(&root, agent.id, "model", model)?;
        let path = agent.path(&root, agent.option_file())?;
        let index = files
            .iter()
            .position(|change| change.0 == path)
            .context("缺少选项文件")?;
        files.swap(0, index);
        Ok(files)
    }
    fn prepare_model(self, agent: Agent, name: String, model: String) {
        let missing_model = t!("profile.choose");
        self.open(true, Some((name.clone(), model.clone())), move || {
            Self::model_files(agent, &name, &model, missing_model)
        });
    }
    fn open(
        self,
        form: bool,
        target: Option<(String, String)>,
        load: impl FnOnce() -> Result<Vec<agents::Change>> + Send + 'static,
    ) {
        if self.busy.get_untracked() {
            return;
        }
        self.busy.set(true);
        self.status.set(String::new());
        let agent = self.agent.get_untracked();
        self.task(async move {
            let result = blocking(move || -> Result<_> {
                let mut files = load()?.into_iter();
                let (path, original, bytes) = files.next().context("没有可编辑的文件")?;
                Ok(Draft {
                    form,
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
                Ok(Err(err)) => self.status.set(format!("{err:#}")),
                Err(err) => self.status.set(err.to_string()),
            }
            self.busy.set(false);
        });
    }
    pub fn preview(self, name: String, kind: &'static str, id: String) {
        let agent = self.agent.get();
        self.open(false, None, move || {
            let root = home()?;
            Store::load(&root)?
                .sources
                .get(&name)
                .context("来源不存在")?
                .changes(&root, agent, kind, &id)
        })
    }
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
    let mut buttons = toolbar().child(action(t!("editor.cancel"), false, move || {
        session.draft.set(None);
        session.status.set(String::new());
    }));
    if backup.is_file() && !backup.is_symlink() {
        buttons =
            buttons.child(action(
                t!("editor.backup"),
                false,
                move || match std::fs::read_to_string(&backup) {
                    Ok(value) => draft.set(value.into()),
                    Err(err) => session.status.set(err.to_string()),
                },
            ))
    }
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
    buttons = buttons.child(action(t!("editor.save"), true, move || {
        let mut changes = vec![(
            file.path.clone(),
            file.original.clone(),
            draft.get().as_bytes().to_vec(),
        )];
        for ((path, original, _), content) in file.companions.iter().zip(&companions) {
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
                session.status.set(message)
            }
            Err(err) => session.status.set(err.to_string()),
        }
    }));
    panel.child(editors).child(buttons).into_element()
}
fn settings_form(session: Session, agent: agents::Agent, file: Rc<Draft>) -> AnyElement {
    let mut form = view().gap_3();
    let selection = file
        .target
        .clone()
        .map(|(name, model)| (signal(name), signal(model)));
    if let Some((provider, model)) = selection {
        form = form.child(profile_fields(session, agent, provider, model));
    }
    let mut inputs = vec![];
    let group = |id: &str| match id {
        "effort" | "verbosity" | "subagent_effort" => 0,
        "checkpoints" | "memory_usage" => 5,
        "approval" | "sandbox" | "permission_mode" | "advisor_tool" | "ultracode" => 3,
        _ if id.ends_with("_name") => 4,
        _ => 1,
    };
    for (index, title) in [
        "reasoning",
        "roles",
        "limits",
        "permissions",
        "names",
        "session",
    ]
    .iter()
    .enumerate()
    {
        let mut fields = agent
            .options()
            .iter()
            .filter(|field| (if field.numeric() { 2 } else { group(field.id) }) == index)
            .peekable();
        if fields.peek().is_none() {
            continue;
        }
        form =
            form.child(text(t!(&format!("form.{title}"))).text_color(|| theme().muted_foreground));
        for field in fields {
            let label = t!(&format!("option.{}", field.id));
            let original = match agent.option_value(&file.content, field.id) {
                Ok(value) => value.unwrap_or_default(),
                Err(err) => {
                    form = form.child(text(format!("{label}: {err}")));
                    continue;
                }
            };
            let input = signal(original.clone());
            inputs.push((field.id, original, input));
            let mut row = toolbar().child(text(label.clone()).w(px(156.)));
            if !field.choices.is_empty() {
                row = row.child(
                    nsh_longbridge::select()
                        .items(
                            field
                                .choices
                                .iter()
                                .map(|&value| {
                                    nsh_longbridge::SelectItem::new(
                                        value,
                                        choice_label(field.id, value),
                                    )
                                })
                                .collect::<Vec<_>>(),
                        )
                        .placeholder(t!("form.default"))
                        .accessibility_label(label)
                        .value(move || {
                            let value = input.get();
                            (!value.is_empty()).then(|| SharedString::from(value))
                        })
                        .on_change(move |value: &Option<SharedString>| {
                            input.set(value.as_ref().map(ToString::to_string).unwrap_or_default())
                        }),
                );
            } else {
                let models =
                    agent.role_models(&file.content, field.id, &session.data.get_untracked());
                let mut controls = view().flex_1().min_w(px(168.)).gap_1();
                if !models.is_empty()
                    && let Some((provider, _)) = selection
                    && matches!(agent.model, "codex" | "claude" | "opencode")
                {
                    controls = controls.child(picker(t!("models.sourceModel"), input, move || {
                        let data = session.data.get();
                        data.sources
                            .get(&provider.get())
                            .into_iter()
                            .flat_map(|source| source.models.keys())
                            .map(|id| {
                                if agent.model == "opencode" {
                                    format!("pica/{id}")
                                } else {
                                    id.clone()
                                }
                            })
                            .collect()
                    }));
                } else if !models.is_empty() {
                    let models = signal(models);
                    controls = controls.child(picker(t!("models.sourceModel"), input, move || {
                        models.get()
                    }));
                }
                row = row.child(
                    controls.child(
                        nsh_longbridge::input()
                            .placeholder(if field.id == "session_turns" {
                                t!("form.turns")
                            } else if field.numeric() {
                                t!("form.positive")
                            } else {
                                t!("form.default")
                            })
                            .accessibility_label(label)
                            .value(move || Some(SharedString::from(input.get())))
                            .on_change(move |value: &String| input.set(value.clone())),
                    ),
                );
            }
            form = form.child(row.child(icon_action(
                Lucide::RotateCcw,
                t!("form.reset"),
                lb::ButtonVariant::Outline,
                move || input.set(String::new()),
            )));
        }
    }
    view()
        .flex_1()
        .gap_3()
        .child(text(agent.title))
        .child(scroll().flex_1().child(form))
        .child(
            toolbar()
                .child(action(
                    t!(if selection.is_some() {
                        "profile.back"
                    } else {
                        "editor.cancel"
                    }),
                    false,
                    move || {
                        session.status.set(String::new());
                        session.draft.set(None)
                    },
                ))
                .child(action(
                    t!(if file.target.is_some() {
                        "profile.saveSwitch"
                    } else {
                        "form.save"
                    }),
                    true,
                    move || {
                        let (mut content, mut files) = match file.selected_files(agent, selection) {
                            Ok(next) => next,
                            Err(err) => {
                                session.status.set(err.to_string());
                                return;
                            }
                        };
                        let changed = |key| {
                            inputs.iter().any(|(id, original, input)| {
                                *id == key && *original != input.get_untracked()
                            })
                        };
                        if changed("context") && changed("compact") {
                            match agent.set_option(&content, "compact", "") {
                                Ok(next) => content = next,
                                Err(err) => {
                                    session.status.set(err.to_string());
                                    return;
                                }
                            }
                        }
                        for (id, original, input) in &inputs {
                            let value = input.get_untracked();
                            if value == *original {
                                continue;
                            }
                            match agent.set_option(&content, id, &value) {
                                Ok(next) => content = next,
                                Err(err) => {
                                    session
                                        .status
                                        .set(format!("{}: {err}", t!(&format!("option.{id}"))));
                                    return;
                                }
                            }
                        }
                        if file.target.is_some() || content != file.content {
                            files.push((
                                file.path.clone(),
                                file.original.clone(),
                                content.into_bytes(),
                            ));
                            if let Err(err) = agents::save_all(&files) {
                                session.status.set(err.to_string());
                                return;
                            }
                        }
                        session.draft.set(None);
                        session.status.set(t!("form.saved"));
                    },
                )),
        )
        .into_element()
}
fn choice_label(id: &str, value: &str) -> String {
    if id == "advisor_wait" && value == "1" {
        return value.to_owned();
    }
    match value {
        "0" | "off" => t!("choice.off"),
        "1" | "on" => t!("choice.on"),
        "low" | "medium" | "high" | "xhigh" | "max" | "none" | "minimal" | "auto" | "default"
        | "read-only" | "workspace-write" | "danger-full-access" | "untrusted" | "on-request"
        | "never" | "acceptEdits" | "plan" | "dontAsk" | "bypassPermissions" => {
            t!(&format!("choice.{value}"))
        }
        _ => value.to_owned(),
    }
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
    nsh_longbridge::select()
        .items(choices)
        .render_item(|entry: &nsh_longbridge::SelectEntry| {
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(agent_icon(&entry.value))
                .child(text(entry.title.clone()))
        })
        .searchable(true)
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
        })
        .into_element()
}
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
    let advanced = signal(false);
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
    let options = dynamic(move || {
        let mut files = toolbar();
        if let Ok(agent) = agents::get(session.agent.get()) {
            if let Some((Some(source), model)) = current.get() {
                files = files.child(icon_action(
                    Lucide::SquarePen,
                    t!("profile.current"),
                    lb::ButtonVariant::Outline,
                    move || {
                        edit_model(agent, source.clone(), model.clone());
                    },
                ));
            }
            let open = move |index, form| {
                session.open(form, None, move || {
                    let path = agent.path(&home()?, index)?;
                    let bytes = pica::read(&path)?;
                    Ok(vec![(path, bytes.clone(), bytes)])
                })
            };
            if !agent.options().is_empty() {
                files = files.child(icon_action(
                    Lucide::Settings,
                    t!("form.settings"),
                    lb::ButtonVariant::Outline,
                    move || open(agent.option_file(), true),
                ));
            }
            if !agent.files.is_empty() {
                files = files.child(icon_action(
                    Lucide::SlidersHorizontal,
                    t!("form.advanced"),
                    if advanced.get() {
                        lb::ButtonVariant::Secondary
                    } else {
                        lb::ButtonVariant::Outline
                    },
                    move || advanced.set(!advanced.get_untracked()),
                ));
            }
            if agent.skills {
                session.config_revision.get();
                match home().and_then(|root| pica::local(&root, agent.id)) {
                    Ok(ids) => {
                        files = files.child(action(
                            t!("skills.installed", count = ids.len()),
                            false,
                            move || session.navigate("agent-skills"),
                        ))
                    }
                    Err(error) => files = files.child(text(error.to_string()).text_sm()),
                }
            }
            for (index, name) in agent.files.iter().enumerate().filter(|_| advanced.get()) {
                files = files.child(action(t!("editor.open", name = name), false, move || {
                    open(index, false)
                }))
            }
            if let Some((source, model)) = current.get() {
                let name = source.map_or(model.clone(), |source| format!("{source} / {model}"));
                files = files.child(text(t!("form.current", name = name)).truncate());
            } else {
                files = files.child(
                    text(t!(match agent.model_action() {
                        ModelAction::Manual => "models.inApp",
                        ModelAction::Export => "models.import",
                        ModelAction::Add => "profile.add",
                        ModelAction::Switch => "profile.noCurrent",
                    }))
                    .text_sm()
                    .text_color(|| theme().muted_foreground),
                );
            }
        }
        files
    });
    let mut page = view().flex_1().gap_3();
    if configure {
        page = page
            .child(dynamic(move || {
                let mut tabs = toolbar();
                let selected = session.agent.get();
                for id in PINNED
                    .into_iter()
                    .chain((!PINNED.contains(&selected)).then_some(selected))
                {
                    if let Ok(agent) = agents::get(id) {
                        tabs = tabs.child(
                            nsh_longbridge::button()
                                .variant(if selected == id {
                                    nsh_longbridge::ButtonVariant::Default
                                } else {
                                    nsh_longbridge::ButtonVariant::Outline
                                })
                                .accessibility_label(agent.title)
                                .child(
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .child(agent_icon(id))
                                        .child(text(agent.title)),
                                )
                                .on_press(move |_: &_| session.agent.set(id)),
                        );
                    }
                }
                tabs.child(choose_agent(session, "model"))
            }))
            .child(options)
            .child(
                toolbar()
                    .child(toggle(t!("profile.group"), grouped))
                    .child(icon_action(
                        Lucide::Plus,
                        t!("profile.addSource"),
                        lb::ButtonVariant::Outline,
                        move || session.navigate("providers"),
                    )),
            );
    }
    let controls = toolbar()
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
        controls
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
                        let arrow = if folded.get().contains(&key) {
                            "▸"
                        } else {
                            "▾"
                        };
                        let label = format!("{arrow}  {}   {count}", key.1);
                        return toolbar()
                            .py_2()
                            .child(action(label, false, move || {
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
                let mut line = view()
                    .flex_row()
                    .gap_3()
                    .py_2()
                    .items_center()
                    .child(mark(&row.icon, &source.favicon))
                    .child(
                        view()
                            .flex_1()
                            .child(text(row.id.clone()).truncate())
                            .child(
                                text(format!("{}  /  {}   {}", row.source, row.vendor, row.label))
                                    .text_sm()
                                    .text_color(|| theme().muted_foreground)
                                    .truncate(),
                            ),
                    );
                let (name, id) = (row.source.clone(), row.id.clone());
                if !configure {
                    let protocol = source.kind.clone();
                    let starred = row.favorite;
                    let pair = (name.clone(), id.clone());
                    let target = pair.clone();
                    line = line
                        .child(icon_action(
                            Lucide::FlaskConical,
                            t!("models.test"),
                            lb::ButtonVariant::Outline,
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
                                        session.run(move || {
                                            Store::load(&home()?)?
                                                .sources
                                                .get(&name)
                                                .context(missing_source)?
                                                .test_model(&id, &protocol)
                                        })
                                    }
                                });
                            },
                        ))
                        .child(icon_action(
                            if starred {
                                Lucide::StarOff
                            } else {
                                Lucide::Star
                            },
                            t!(if starred {
                                "models.unstar"
                            } else {
                                "models.star"
                            }),
                            if starred {
                                lb::ButtonVariant::Secondary
                            } else {
                                lb::ButtonVariant::Outline
                            },
                            move || {
                                let (source, model) = pair.clone();
                                session.run(move || {
                                    Store::change(&home()?, |store| {
                                        store.favorite(&source, &model, !starred)
                                    })
                                })
                            },
                        ))
                        .child(icon_action(
                            Lucide::Settings,
                            t!("models.configure"),
                            lb::ButtonVariant::Outline,
                            move || {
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
                                session.navigate("agents")
                            },
                        ));
                    return line.into_element();
                }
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
                        return action(t!("models.connect"), false, move || {
                            editing.set(Some((name.clone(), id.clone())))
                        });
                    }
                    let mut buttons = toolbar();
                    if active.as_ref() == Some(&id) {
                        buttons =
                            buttons.child(text(t!("form.active")).text_color(|| theme().primary));
                    } else {
                        let pair = (name.clone(), id.clone());
                        buttons = buttons.child(action(t!(operation(agent).0), true, move || {
                            session.apply_model(agent, pair.0.clone(), pair.1.clone());
                        }));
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
                    if advanced.get() {
                        buttons = buttons.child(icon_action(
                            Lucide::Eye,
                            t!("models.preview"),
                            lb::ButtonVariant::Outline,
                            move || session.preview(name.clone(), "model", id.clone()),
                        ));
                    }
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
        .child(search_box(t!("models.search"), query))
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
