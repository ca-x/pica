use super::*;
use pica::{agents, search};
use std::{collections::BTreeSet, path::PathBuf};

const PINNED: [&str; 4] = ["codex", "claude", "gemini", "opencode"];

#[derive(Clone, PartialEq)]
pub struct Draft {
    pub form: bool,
    agent: &'static str,
    path: PathBuf,
    original: Vec<u8>,
    content: String,
    companions: Vec<agents::Change>,
}

impl Session {
    fn open(self, form: bool, load: impl FnOnce() -> Result<Vec<agents::Change>> + Send + 'static) {
        if self.busy.get_untracked() {
            return;
        }
        self.busy.set(true);
        let agent = self.agent.get_untracked();
        self.task(async move {
            let result = blocking(move || -> Result<_> {
                let mut files = load()?.into_iter();
                let (path, original, bytes) = files.next().context("没有可编辑的文件")?;
                Ok(Draft {
                    form,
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
        self.open(false, move || {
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
    let mut inputs = vec![];
    let group = |id: &str| match id {
        "effort" | "verbosity" | "subagent_effort" => 0,
        "context" | "compact" | "max_threads" => 2,
        "approval" | "sandbox" | "permission_mode" | "advisor_tool" | "ultracode" => 3,
        _ if id.ends_with("_name") => 4,
        _ => 1,
    };
    for (index, title) in ["reasoning", "roles", "limits", "permissions", "names"]
        .iter()
        .enumerate()
    {
        let mut fields = agent
            .options()
            .iter()
            .filter(|field| group(field.id) == index)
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
                if !models.is_empty() {
                    let models = signal(models);
                    controls = controls.child(picker(t!("models.sourceModel"), input, move || {
                        models.get()
                    }));
                }
                row = row.child(
                    controls.child(
                        nsh_longbridge::input()
                            .placeholder(if index == 2 {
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
            form = form.child(row.child(action(t!("form.reset"), false, move || {
                input.set(String::new())
            })));
        }
    }
    view()
        .flex_1()
        .gap_3()
        .child(text(agent.title))
        .child(scroll().flex_1().child(form))
        .child(
            toolbar()
                .child(action(t!("editor.cancel"), false, move || {
                    session.draft.set(None)
                }))
                .child(action(t!("form.save"), true, move || {
                    let mut content = file.content.clone();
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
                    if content != file.content
                        && let Err(err) =
                            agents::save(&file.path, &file.original, content.as_bytes())
                    {
                        session.status.set(err.to_string());
                        return;
                    }
                    session.draft.set(None);
                    session.status.set(t!("form.saved"));
                })),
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
        return text("Agent registry unavailable").into_element();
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
        .searchable(true)
        .placeholder(if kind == "model" {
            t!("form.more")
        } else {
            "Agent".to_owned()
        })
        .accessibility_label("Agent")
        .value(move || {
            let id = session.agent.get();
            (kind != "model" || !PINNED.contains(&id)).then(|| SharedString::from(id))
        })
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
    let rows = computed(move || Rc::new(search::index(&session.data.get())));
    effect(move || {
        let source = provider.get();
        let manufacturer = vendor.get();
        if !source.is_empty() && !session.data.get().sources.contains_key(&source) {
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
    let hits = computed(move || {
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
    let options = dynamic(move || {
        let mut files = toolbar();
        if let Ok(agent) = agents::get(session.agent.get()) {
            let open = move |index, form| {
                session.open(form, move || {
                    let path = agent.path(&home()?, index)?;
                    let bytes = pica::read(&path)?;
                    Ok(vec![(path, bytes.clone(), bytes)])
                })
            };
            if !agent.options().is_empty() {
                files = files.child(action(t!("form.settings"), false, move || {
                    open(agent.option_file(), true)
                }));
            }
            if !agent.files.is_empty() {
                files = files.child(action(t!("form.advanced"), advanced.get(), move || {
                    advanced.set(!advanced.get_untracked())
                }));
            }
            for (index, name) in agent.files.iter().enumerate().filter(|_| advanced.get()) {
                files = files.child(action(t!("editor.open", name = name), false, move || {
                    open(index, false)
                }))
            }
            if let Some((source, model)) = current.get() {
                let name = source.map_or(model.clone(), |source| format!("{source} / {model}"));
                files = files.child(text(t!("form.current", name = name)).truncate());
            } else if agent.files.is_empty() {
                files = files.child(text(t!("models.inApp")))
            } else if matches!(agent.id, "infinitary" | "zoo-code") {
                files = files.child(text(t!("models.import")))
            } else if agent.model.is_empty() && agent.options().is_empty() {
                files = files.child(text(t!("models.manual")))
            }
        }
        files
    });
    let mut page = view().flex_1().gap_3();
    if configure {
        page = page
            .child(dynamic(move || {
                let mut tabs = toolbar();
                for id in PINNED {
                    if let Ok(agent) = agents::get(id) {
                        tabs =
                            tabs.child(action(agent.title, session.agent.get() == id, move || {
                                session.agent.set(id)
                            }));
                    }
                }
                tabs.child(choose_agent(session, "model"))
            }))
            .child(options);
    }
    let controls = toolbar()
        .child(picker(t!("models.source"), provider, move || {
            session.data.get().sources.keys().cloned().collect()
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
        .child(action(t!("models.clear"), false, move || {
            favorites.set(false);
            query.set(String::new());
            vendor.set(String::new());
            provider.set(String::new())
        }));
    let result = nsh_core::element::list(
        move || hits.get().len(),
        move |at| {
            dynamic(move || {
                let Some(&index) = hits.get().get(at.index()) else {
                    return view().into_element();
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
                        .child(action(t!("models.test"), false, move || {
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
                                    session.run(move || {
                                        Store::load(&home()?)?
                                            .sources
                                            .get(&name)
                                            .context("Provider unavailable")?
                                            .test_model(&id, &protocol)
                                    })
                                }
                            });
                        }))
                        .child(action(
                            t!(if starred {
                                "models.unstar"
                            } else {
                                "models.star"
                            }),
                            starred,
                            move || {
                                let (source, model) = pair.clone();
                                session.run(move || {
                                    Store::change(&home()?, |store| {
                                        store.favorite(&source, &model, !starred)
                                    })
                                })
                            },
                        ))
                        .child(action(t!("models.configure"), false, move || {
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
                        }));
                    return line.into_element();
                }
                let target = agents::get(session.agent.get()).ok();
                if let Some(agent) = target.filter(|agent| agent.accepts(&source.kind)) {
                    if current.get().is_some_and(|(source, model)| {
                        source.as_ref() == Some(&name) && model == id
                    }) {
                        line = line.child(text(t!("form.active")).text_color(|| theme().primary));
                    } else {
                        let pair = (name.clone(), id.clone());
                        let (button, result) = match (agent.id, agent.model) {
                            ("infinitary" | "zoo-code", _) => ("form.export", "form.exported"),
                            (_, "vscode" | "jetbrains" | "zcode")
                            | ("workbuddy" | "workbuddy-ai", _) => ("form.add", "form.added"),
                            _ => ("form.switch", "form.switched"),
                        };
                        line = line.child(action(t!(button), true, move || {
                            let (source, model) = pair.clone();
                            let message = t!(result, agent = agent.title, model = model.clone());
                            session.run_then(
                                move || {
                                    let root = home()?;
                                    Store::load(&root)?
                                        .sources
                                        .get(&source)
                                        .context("来源不存在")?
                                        .apply(&root, agent.id, "model", &model)?;
                                    Ok(message)
                                },
                                move || session.config_revision.update(|revision| *revision += 1),
                            );
                        }));
                    }
                    if advanced.get() {
                        line = line.child(action(t!("models.preview"), false, move || {
                            session.preview(name.clone(), "model", id.clone())
                        }));
                    }
                } else if let Some(agent) = target.filter(|agent| agent.model.is_empty()) {
                    let urls = source
                        .protocols()
                        .into_iter()
                        .filter_map(|protocol| {
                            let url = source.connection_url(protocol).ok()?;
                            Some((protocol.to_owned(), url))
                        })
                        .collect::<Vec<_>>();
                    line = line.child(action(t!("models.connect"), false, move || {
                        let mut dialog = nsh_base::alert_dialog()
                            .title(format!("{} · {name}", agent.title))
                            .description(format!(
                                "{}\n{}",
                                id,
                                urls.iter()
                                    .map(|(protocol, url)| format!("{protocol}: {url}"))
                                    .collect::<Vec<_>>()
                                    .join("\n")
                            ));
                        let mut values = vec![id.clone()];
                        dialog = dialog.action("0", t!("models.copyId"));
                        for (_, url) in &urls {
                            if !values.contains(url) {
                                let suffix = if urls.len() > 1 && url.ends_with("/v1") {
                                    " /v1"
                                } else {
                                    ""
                                };
                                dialog = dialog.action(
                                    values.len().to_string(),
                                    format!("{}{suffix}", t!("models.copyUrl")),
                                );
                                values.push(url.clone());
                            }
                        }
                        let answer = dialog
                            .cancel("cancel", t!("editor.cancel"))
                            .close_on_escape(true)
                            .show();
                        session.task(async move {
                            if let Ok(reply) = answer.await
                                && let Some(index) =
                                    reply.action.and_then(|value| value.parse::<usize>().ok())
                                && let Some(value) = values.get(index)
                            {
                                let _ = nsh_core::element::set_clipboard_text(value.clone()).await;
                            }
                        });
                    }))
                } else {
                    line = line.child(text(t!("models.mismatch")).text_sm())
                }
                line.into_element()
            })
        },
    )
    .keys(move || {
        let rows = rows.get();
        hits.get()
            .iter()
            .filter_map(|idx| rows.get(*idx))
            .map(|row| (row.source.clone(), row.id.clone()))
            .collect::<Vec<_>>()
    })
    .estimated_item_size(px(62.))
    .empty(text(t!("models.empty")))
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
                    hits = hits.get().len(),
                    total = rows.get().len()
                )
            })
            .text_sm(),
        )
        .child(result)
        .into_element()
}
