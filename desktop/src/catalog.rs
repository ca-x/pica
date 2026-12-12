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
    let mut buttons = view().flex_row().flex_wrap().gap_2().child(action(
        t!("editor.cancel"),
        false,
        move || session.draft.set(None),
    ));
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
    let path = file.path.display().to_string();
    let mut tools = view().gap_2();
    if let Ok(agent) = agents::get(file.agent)
        && !agent.options().is_empty()
        && file.path.ends_with(agent.files[0])
    {
        tools = tools.child(option_bar(session, agent, draft));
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
    view()
        .flex_1()
        .gap_3()
        .child(heading(t!("editor.title")))
        .child(text(path))
        .child(text(t!("editor.warning")).text_sm())
        .child(tools)
        .child(editors)
        .child(buttons)
        .into_element()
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
        .accessibility_label(t!("option.field"))
        .value(move || Some(SharedString::from(selected.get())))
        .on_change(move |choice: &Option<SharedString>| {
            if let Some(choice) = choice
                && let Some(field) = fields.iter().find(|item| item.id == choice.as_str())
            {
                selected.set(field.id)
            }
        });
    view()
        .flex_row()
        .flex_wrap()
        .gap_2()
        .items_center()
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
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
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
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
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
    let query = session.model_query;
    let vendor = session.model_vendor;
    let provider = session.model_provider;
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
        if session.favorites.get() {
            matches.retain(|index| rows[*index].favorite)
        }
        Rc::new(matches)
    });
    let options = dynamic(move || {
        let mut files = view().flex_row().flex_wrap().gap_2();
        if !configure {
            return files;
        }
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
            if agent.model.is_empty() {
                files = files.child(text(t!("models.manual")))
            }
        }
        files
    });
    let mut controls = view().flex_row().gap_2().flex_wrap();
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
        .child(toggle(t!("models.onlyStars"), session.favorites))
        .child(action(t!("models.clear"), false, move || {
            session.favorites.set(false);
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
                    let starred = row.favorite;
                    let pair = (name.clone(), id.clone());
                    line = line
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
                            provider.set(name.clone());
                            query.set(id.clone());
                            session.section.set("agents")
                        }));
                    return line.into_element();
                }
                if agents::get(session.agent.get()).is_ok_and(|agent| agent.accepts(&source.kind)) {
                    line = line.child(action(t!("models.preview"), false, move || {
                        session.preview(name.clone(), "model", id.clone())
                    }))
                } else {
                    line = line.child(text(t!("models.readonly")).text_sm())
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
    view()
        .flex_1()
        .gap_3()
        .child(heading(t!(if configure {
            "nav.agents"
        } else {
            "models.title"
        })))
        .child(controls)
        .child(options)
        .child(field(t!("models.search"), query, false))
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
