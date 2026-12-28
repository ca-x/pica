use super::*;

mod form;
use form::{apply_thinking, choice_label};
use pica::{
    agents::{self, Agent, ModelAction},
    plugins::codex::{RestartError, StaleCatalog},
    search,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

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
        selection: Option<(String, String)>,
        edit: &agents::OptionsEdit<'_>,
    ) -> Result<(String, Vec<agents::Change>)> {
        let mut updated = match selection {
            Some((provider, model)) => Session::model_files(
                agent,
                &provider,
                &model,
                t!("profile.choose"),
                t!("source.missing"),
                edit,
            )?,
            None => agent.option_changes(&home()?, Some(edit))?,
        }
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

#[derive(Clone, PartialEq, serde::Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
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
                self.model_undo.set(Some((agent.id, Rc::new(undo))));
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
        edit: &agents::OptionsEdit<'_>,
    ) -> Result<Vec<agents::Change>> {
        let root = home()?;
        let store = Store::load(&root)?;
        let source = store.sources.get(name).context(missing_source)?;
        anyhow::ensure!(source.models.contains_key(model), missing_model);
        source.model_changes(&root, agent.id, model, Some(edit))
    }
    fn prepare_model(self, agent: Agent, name: String, model: String) {
        let missing_model = t!("profile.choose");
        let missing_source = t!("source.missing");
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
                    &|content| Ok(content.to_owned()),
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
        let section = self.section.get_untracked();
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
                Ok(Ok(draft)) => {
                    if self.section.get_untracked() == section
                        && self.agent.get_untracked() == agent
                    {
                        self.draft.set(Some(Rc::new(draft)));
                    }
                }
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

fn confirm_codex_restart(session: Session, stale: StaleCatalog) {
    let answer = nsh_base::alert_dialog()
        .title(t!("codex.confirm"))
        .description(t!("codex.warning"))
        .action("restart", t!("codex.restart"))
        .cancel("cancel", t!("editor.cancel"))
        .close_on_escape(true)
        .show();
    session.task(async move {
        if let Ok(result) = answer.await
            && result.action.as_deref() == Some("restart")
            && !session.busy.get_untracked()
            && session.agent.get_untracked() == "codex"
            && session.management.get_untracked().enabled("advanced")
        {
            let done = t!("codex.restarted");
            let changed = t!("codex.changed");
            let unavailable = t!("codex.unavailable");
            let failed = t!("codex.failed");
            let timeout = t!("codex.timeout");
            session.run_then(
                move || {
                    stale.restart().map_err(|err| {
                        anyhow::anyhow!(match err {
                            RestartError::Changed => changed,
                            RestartError::Unavailable => unavailable,
                            RestartError::Failed => failed,
                            RestartError::Timeout => timeout,
                        })
                    })?;
                    Ok(done)
                },
                move || session.config_revision.update(|revision| *revision += 1),
            );
        }
    });
}

fn test_model(session: Session, name: String, id: String) {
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
            && session.management.get_untracked().enabled("model")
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
}
#[derive(serde::Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub(super) enum Command {
    Filter {
        query: String,
        provider: String,
        vendor: String,
        stars: bool,
    },
    Group,
    Fold {
        paths: Vec<ModelPath>,
        close: bool,
    },
    Favorite {
        name: String,
        id: String,
        star: bool,
    },
    Test {
        name: String,
        id: String,
    },
    Configure {
        name: String,
        id: String,
    },
    Apply {
        name: String,
        id: String,
    },
    Edit {
        name: String,
        id: String,
    },
    RestartCodex,
    Effort {
        value: String,
    },
    Open {
        index: usize,
        form: bool,
    },
    Preview {
        name: String,
        id: String,
    },
    Cancel {
        dirty: bool,
    },
    Save {
        contents: Vec<String>,
        options: BTreeMap<String, String>,
        target: Option<ModelPath>,
    },
}

fn choices(id: &str, values: &[&str]) -> Vec<Value> {
    values
        .iter()
        .map(|v| json!({"value":v,"label":choice_label(id,v)}))
        .collect()
}

impl Session {
    fn filters(
        self,
        configure: bool,
    ) -> (Signal<String>, Signal<String>, Signal<String>, Signal<bool>) {
        if configure {
            (
                self.agent_query,
                self.agent_provider,
                self.agent_vendor,
                self.agent_favorites,
            )
        } else {
            (
                self.model_query,
                self.model_provider,
                self.model_vendor,
                self.favorites,
            )
        }
    }
    fn profile(self, agent: Agent) -> Value {
        let manual = agent.model_action() == ModelAction::Manual;
        let store = self.data.get();
        let sources = store
            .sources
            .iter()
            .filter(|(_, s)| manual || agent.accepts(&s.kind))
            .map(|(name, s)| {
                let urls = if manual {
                    s.protocols()
                        .into_iter()
                        .filter_map(|p| {
                            let url = s.connection_url(p).ok()?;
                            let label = match p {
                                "openai" => "Responses",
                                "chat" => "Chat Completions",
                                "anthropic" => "Messages",
                                _ => "Gemini",
                            };
                            Some(json!({"label":label,"url":url}))
                        })
                        .collect::<Vec<_>>()
                } else {
                    agent
                        .model_endpoint(s)
                        .ok()
                        .map(|url| json!({"label":t!("profile.url"),"url":url}))
                        .into_iter()
                        .collect()
                };
                json!({"name":name,"ids":s.models.keys().collect::<Vec<_>>(),"urls":urls})
            })
            .collect::<Vec<_>>();
        let hint = match agent.model_action() {
            ModelAction::Switch => "profile.switch",
            ModelAction::Manual => "profile.manual",
            ModelAction::Export => "models.import",
            ModelAction::Add => "profile.add",
        };
        json!({"sources":sources,"manual":manual,"operation":t!(operation(agent).0),"hint":t!(hint)})
    }
    pub(super) fn catalog(self, configure: bool) -> Result<Value> {
        let store = self.data.get();
        let agent = agents::get(self.agent.get())?;
        let root = home()?;
        let (q, p, v, f) = self.filters(configure);
        let scope = self.management.get();
        let minimal = scope::minimal(&scope);
        let advanced = scope.enabled("advanced");
        let (query, provider, vendor, stars) = if minimal {
            (String::new(), String::new(), String::new(), false)
        } else {
            (q.get(), p.get(), v.get(), f.get())
        };
        let sources = store
            .sources
            .iter()
            .filter(|(_, s)| {
                !configure || agent.model_action() == ModelAction::Manual || agent.accepts(&s.kind)
            })
            .map(|(name, _)| name.clone())
            .collect::<BTreeSet<_>>();
        let provider = if sources.contains(&provider) {
            provider
        } else {
            String::new()
        };
        let rows = search::index(&store)
            .into_iter()
            .filter(|r| sources.contains(&r.source))
            .collect::<Vec<_>>();
        let vendors = rows
            .iter()
            .filter(|r| provider.is_empty() || r.source == provider)
            .map(|r| &r.vendor)
            .collect::<BTreeSet<_>>();
        let vendor = if vendors.contains(&vendor) {
            vendor
        } else {
            String::new()
        };
        let mut hits = search::find(&rows, &query, &vendor, &provider);
        if stars {
            hits.retain(|i| rows[*i].favorite)
        }
        let active = configure
            .then(|| agent.configured_model(&root, &store))
            .flatten();
        let grouped = configure && (minimal || self.grouped.get());
        let folded = self.folded_paths.get();
        let mut groups = BTreeMap::<&str, Vec<&str>>::new();
        let display = if !configure && query.trim().is_empty() {
            path_rows(&rows, &hits, &folded)
        } else if grouped && query.trim().is_empty() {
            let mut first = vec![];
            for &index in &hits {
                let row = &rows[index];
                let ids = groups.entry(&row.source).or_default();
                if ids.is_empty() {
                    first.push(index)
                }
                ids.push(&row.id);
            }
            if let Some((Some(name), _)) = &active {
                first.sort_by_key(|i| &rows[*i].source != name)
            }
            first.into_iter().map(CatalogRow::Model).collect()
        } else {
            hits.iter().copied().map(CatalogRow::Model).collect()
        };
        let tests = self.model_tests.get();
        let items = display
            .into_iter()
            .map(|row| match row {
                CatalogRow::Path(path, count) => {
                    json!({"path":path,"folded":folded.contains(&path),"count":count})
                }
                CatalogRow::Model(i) => {
                    let r = &rows[i];
                    let test = tests
                        .get(&(r.source.clone(), r.id.clone()))
                        .filter(|_| scope.enabled("model"));
                    json!({
                        "name":r.source,"id":r.id,"label":r.label,"icon":r.icon,"vendor":r.vendor,
                        "star":r.favorite,"test":test,"ids":groups.get(r.source.as_str())
                    })
                }
            })
            .collect::<Vec<_>>();
        // Send cached icon bytes once per source, not once per model.
        let favicons = store
            .sources
            .iter()
            .filter(|(_, s)| !s.favicon.is_empty())
            .map(|(name, s)| (name, crate::ui::favicon(s)))
            .collect::<std::collections::BTreeMap<_, _>>();
        let mut data = json!({
            "rows":items,"total":rows.len(),"hits":hits.len(),"query":query,"stars":stars,
            "provider":provider,"sources":sources,"vendor":vendor,"vendors":vendors,
            "grouped":grouped, "favicons":favicons
        });
        if configure {
            let effort = agent
                .options()
                .iter()
                .find(|o| advanced && o.id == "effort")
                .map(|o| {
                    let value = agent
                        .path(&root, agent.option_file())
                        .ok()
                        .and_then(|path| std::fs::read_to_string(path).ok())
                        .and_then(|text| agent.option_value(&text, "effort").ok().flatten())
                        .unwrap_or_default();
                    json!({"value":value,"choices":choices("effort",o.choices)})
                });
            let current = match &active {
                Some((Some(name), id)) => format!("{name} / {id}"),
                Some((None, id)) => id.clone(),
                None => t!(match agent.model_action() {
                    ModelAction::Manual => "models.inApp",
                    ModelAction::Export => "models.import",
                    ModelAction::Add => "profile.add",
                    ModelAction::Switch => "profile.noCurrent",
                }),
            };
            let choices = scope::targets(&scope, "agents")
                .map(|a| json!({"value":a.id,"label":a.title}))
                .collect::<Vec<_>>();
            data["agent"] = json!({
                "id":agent.id,"name":agent.title,"current":current,"active":active,"effort":effort,
                "minimal":minimal, "advanced":advanced,
                "files":if advanced {agent.files} else {&[]},"settings":advanced && !agent.options().is_empty(),
                "codexStale":advanced && agent.id == "codex" && StaleCatalog::detect(&root).is_some(),
                "installed":if scope.enabled("skill") && agent.skills {Some(pica::local(&root,agent.id)?.len())} else {None},
                "profile":self.profile(agent),"choices":choices
            });
        }
        Ok(data)
    }
    pub(super) fn catalog_action(self, cmd: Command) -> Result<()> {
        let agent = agents::get(self.agent.get_untracked())?;
        let scope = self.management.get_untracked();
        let section = self.section.get_untracked();
        let allowed = match &cmd {
            Command::Edit { .. }
            | Command::Open { .. }
            | Command::Effort { .. }
            | Command::RestartCodex
            | Command::Preview { .. } => section == "agents" && scope.enabled("advanced"),
            Command::Test { .. } | Command::Configure { .. } | Command::Fold { .. } => {
                section == "model" && scope.enabled("model")
            }
            Command::Apply { .. } | Command::Group => section == "agents",
            Command::Cancel { .. } | Command::Save { .. } => self.draft.get_untracked().is_some(),
            Command::Filter { .. } | Command::Favorite { .. } => {
                matches!(section, "agents" | "model")
            }
        };
        anyhow::ensure!(
            allowed && scope.manages(agent.id),
            "{}",
            t!("scope.unavailable")
        );
        match cmd {
            Command::Filter {
                query,
                provider,
                vendor,
                stars,
            } => {
                let (q, p, v, f) = self.filters(self.section.get_untracked() == "agents");
                q.set(query);
                p.set(provider);
                v.set(vendor);
                f.set(stars);
            }
            Command::Group => self.grouped.update(|g| *g = !*g),
            Command::Fold { paths, close } => self.folded_paths.update(|set| {
                for path in paths {
                    if close {
                        set.insert(path);
                    } else {
                        set.remove(&path);
                    }
                }
            }),
            Command::Favorite { name, id, star } => {
                self.run(move || Store::change(&home()?, |s| s.favorite(&name, &id, star)));
            }
            Command::Test { name, id } => test_model(self, name, id),
            Command::Configure { name, id } => {
                let data = self.data.get_untracked();
                let protocol = &data.sources.get(&name).context(t!("source.missing"))?.kind;
                if !agent.accepts(protocol) {
                    let target = scope::targets(&scope, "agents")
                        .find(|a| a.accepts(protocol))
                        .or_else(|| {
                            scope::targets(&scope, "agents")
                                .find(|a| a.model_action() == ModelAction::Manual)
                        })
                        .context(t!("scope.incompatible"))?;
                    self.agent.set(target.id);
                }
                self.agent_provider.set(name);
                self.agent_query.set(id);
                self.agent_vendor.set(String::new());
                self.agent_favorites.set(false);
                self.navigate("agents");
            }
            Command::Apply { name, id } => self.apply_model(agent, name, id, || {}),
            Command::Edit { name, id } => self.prepare_model(agent, name, id),
            Command::RestartCodex => {
                if agent.id == "codex" && !self.busy.get_untracked() {
                    if let Some(stale) = StaleCatalog::detect(&home()?) {
                        confirm_codex_restart(self, stale);
                    } else {
                        self.config_revision.update(|revision| *revision += 1);
                        self.note(t!("codex.changed"));
                    }
                }
            }
            Command::Effort { value } => apply_thinking(self, agent.id, value),
            Command::Open { index, form } => {
                let index = if form { agent.option_file() } else { index };
                anyhow::ensure!(index < agent.files.len(), "{}", t!("editor.noFiles"));
                self.open(form, "editor.save", None, move || {
                    if form {
                        return agent.option_changes(&home()?, None);
                    }
                    let path = agent.path(&home()?, index)?;
                    let bytes = pica::read(&path)?;
                    Ok(vec![(path, bytes.clone(), bytes)])
                });
            }
            Command::Preview { name, id } => self.preview(name, "model", id),
            Command::Cancel { dirty } => {
                let close = move || {
                    self.clear_status();
                    self.draft.set(None);
                };
                if dirty {
                    confirm_discard(self, close)
                } else {
                    close()
                }
            }
            Command::Save {
                contents,
                options,
                target,
            } => {
                let file = self.draft.get_untracked().context(t!("editor.noFiles"))?;
                let message = if file.form {
                    self.save_options(&file, options, target)?;
                    t!("form.saved")
                } else {
                    anyhow::ensure!(
                        contents.len() == file.companions.len() + 1,
                        "{}",
                        t!("editor.noFiles")
                    );
                    let mut changes = vec![(
                        file.path.clone(),
                        file.original.clone(),
                        contents[0].as_bytes().to_vec(),
                    )];
                    for ((path, original, _), text) in
                        file.companions.iter().zip(contents.iter().skip(1))
                    {
                        changes.push((path.clone(), original.clone(), text.as_bytes().to_vec()))
                    }
                    agents::save_all(&changes)?
                };
                self.draft.set(None);
                self.config_revision.update(|r| *r += 1);
                self.note(message);
            }
        }
        Ok(())
    }
}
