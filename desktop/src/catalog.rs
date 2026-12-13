use super::*;
use pica::{agents, search};
use std::{collections::BTreeSet, path::PathBuf};

#[derive(Clone, PartialEq)]
pub struct Draft {
    agent: &'static str,
    path: PathBuf,
    original: Vec<u8>,
    content: String,
    companions: Vec<agents::Change>,
}

impl Session {
    fn open(self, load: impl FnOnce() -> Result<Vec<agents::Change>> + Send + 'static) {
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
        self.open(move || {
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
    let mut panel = view()
        .flex_1()
        .gap_3()
        .child(text(file.path.display().to_string()).text_sm())
        .child(text(t!("editor.warning")).text_sm());
    if let Ok(agent) = agents::get(file.agent)
        && !agent.options().is_empty()
        && file.path.ends_with(agent.files[agent.option_file()])
    {
        panel = panel.child(option_bar(session, agent, draft));
    }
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
        if let Ok(agent) = agents::get(file.agent)
            && !agent.options().is_empty()
            && path.ends_with(agent.files[agent.option_file()])
        {
            panel = panel.child(option_bar(session, agent, content));
        }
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
fn option_bar(session: Session, agent: agents::Agent, draft: Signal<SharedString>) -> AnyElement {
    let fields = agent.options();
    let selected = signal(fields[0].id);
    let choices = fields
        .iter()
        .map(|field| nsh_longbridge::SelectItem::new(field.id, t!(&format!("option.{}", field.id))))
        .collect::<Vec<_>>();
    let select = nsh_longbridge::select()
        .items(choices)
        .searchable(true)
        .accessibility_label(t!("option.field"))
        .value(move || Some(SharedString::from(selected.get())))
        .on_change(move |choice: &Option<SharedString>| {
            if let Some(choice) = choice
                && let Some(field) = fields.iter().find(|item| item.id == choice.as_str())
            {
                selected.set(field.id)
            }
        });
    toolbar()
        .child(select)
        .child(dynamic(move || {
            let field = fields
                .iter()
                .find(|item| item.id == selected.get())
                .unwrap_or(&fields[0]);
            let input = signal(
                agent
                    .option_value(&draft.get_untracked(), field.id)
                    .ok()
                    .flatten()
                    .unwrap_or_default(),
            );
            let control = if field.choices.is_empty() {
                nsh_longbridge::input()
                    .placeholder(t!("option.value"))
                    .accessibility_label(t!("option.value"))
                    .value(move || Some(SharedString::from(input.get())))
                    .on_change(move |value: &String| input.set(value.clone()))
                    .into_element()
            } else {
                picker(t!("option.value"), input, move || {
                    field
                        .choices
                        .iter()
                        .map(|value| value.to_string())
                        .collect()
                })
            };
            let models = agent.role_models(
                &draft.get_untracked(),
                field.id,
                &session.data.get_untracked(),
            );
            let control = if models.is_empty() {
                control
            } else {
                let models = signal(models);
                toolbar()
                    .child(picker(t!("models.sourceModel"), input, move || {
                        models.get()
                    }))
                    .child(control)
                    .into_element()
            };
            let apply = move |value: &str| match agent.set_option(&draft.get(), field.id, value) {
                Ok(updated) => {
                    draft.set(updated.into());
                    input.set(value.to_owned());
                    session.status.set(t!("option.changed"))
                }
                Err(err) => session.status.set(err.to_string()),
            };
            toolbar()
                .child(control)
                .child(action(t!("option.apply"), false, move || {
                    let value = input.get();
                    if value.trim().is_empty() {
                        session.status.set(t!("option.value"))
                    } else {
                        apply(&value)
                    }
                }))
                .child(action(t!("option.remove"), false, move || apply("")))
        }))
        .into_element()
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
        .placeholder("Agent")
        .accessibility_label("Agent")
        .value(move || Some(SharedString::from(session.agent.get())))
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
    let options = dynamic(move || {
        let mut files = toolbar();
        if let Ok(agent) = agents::get(session.agent.get()) {
            for (index, name) in agent.files.iter().enumerate() {
                files = files.child(action(t!("editor.open", name = name), false, move || {
                    session.open(move || {
                        let path = agent.path(&home()?, index)?;
                        let bytes = pica::read(&path)?;
                        Ok(vec![(path, bytes.clone(), bytes)])
                    })
                }))
            }
            if agent.files.is_empty() {
                files = files.child(text(t!("models.inApp")))
            } else if matches!(agent.id, "infinitary" | "zoo-code") {
                files = files.child(text(t!("models.import")))
            } else if agent.model.is_empty() {
                files = files.child(text(t!("models.manual")))
            }
        }
        files
    });
    let mut controls = toolbar();
    if configure {
        controls = controls.child(choose_agent(session, "model"))
    }
    let controls = controls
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
                if target.is_some_and(|agent| agent.accepts(&source.kind)) {
                    line = line.child(action(t!("models.preview"), false, move || {
                        session.preview(name.clone(), "model", id.clone())
                    }))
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
        let mut page = view().flex_1().gap_3();
        if configure {
            page = page
                .child(toolbar().child(choose_agent(session, "model")))
                .child(options);
        }
        return page.child(add_source(session)).into_element();
    }
    let mut page = view().flex_1().gap_3().child(controls);
    if configure {
        page = page.child(options);
    }
    page.child(search_box(t!("models.search"), query))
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
