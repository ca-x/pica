use super::*;
use nsh_longbridge as lb;
use pica::{
    Assignment, SkillBatch,
    agents::{self, Agent},
    online,
};
use std::collections::BTreeSet;

type Key = (String, String);

fn agents() -> impl Iterator<Item = Agent> {
    agents::all()
        .unwrap_or_default()
        .iter()
        .copied()
        .filter(|agent| agent.skills)
}

fn available() -> Vec<Agent> {
    let Ok(root) = home() else { return vec![] };
    let mut dirs = BTreeSet::new();
    agents()
        .filter(|agent| {
            root.join(agent.dir).is_dir() && agent.skill_dir().is_ok_and(|dir| dirs.insert(dir))
        })
        .collect()
}

fn confirm(session: Session, batch: SkillBatch, remove: bool) {
    if batch.targets.is_empty() || batch.skills.is_empty() {
        session.status.set(t!("skills.target"));
        return;
    }
    let prefs = session.prefs.get_untracked();
    let title = if remove {
        t!("skills.remove")
    } else {
        t!(
            "batch.assign",
            skills = batch.skills.len(),
            agents = batch.targets.len()
        )
    };
    let detail = if remove {
        t!("skills.protect")
    } else {
        let mode = if prefs.link_skills {
            t!("skills.link")
        } else {
            t!("skills.copy")
        };
        format!("{mode} · {}\n{}", t!("batch.keep"), t!("skills.trust"))
    };
    let summary = if batch.skills.len() > 6 || batch.targets.len() > 8 {
        format!(
            "{}\n{}",
            t!("skills.count", count = batch.skills.len()),
            batch.targets.iter().cloned().collect::<Vec<_>>().join(", ")
        )
    } else {
        batch.summary()
    };
    let answer = nsh_base::alert_dialog()
        .title(title.clone())
        .description(format!("{summary}\n\n{detail}"))
        .action("apply", title)
        .cancel("cancel", t!("editor.cancel"))
        .close_on_escape(true)
        .show();
    session.task(async move {
        if answer
            .await
            .is_ok_and(|reply| reply.action.as_deref() == Some("apply"))
        {
            session.run(move || {
                let root = home()?;
                batch.apply(&root, &Store::load(&root)?, prefs.english, remove)
            });
        }
    });
}

fn trigger(label: String) -> impl IntoElement {
    lb::button()
        .variant(lb::ButtonVariant::Outline)
        .accessibility_label(label.clone())
        .child(label)
}

fn targets(session: Session, skills: BTreeSet<Key>) -> AnyElement {
    let marked = signal(BTreeSet::<String>::new());
    let query = signal(String::new());
    let disable = skills.clone();
    lb::popover()
        .trigger(trigger(t!("skills.targets")))
        .child(
            view()
                .gap_2()
                .w(px(252.))
                .child(search_box(t!("skills.target"), query))
                .child(scroll().h(px(216.)).child(dynamic(move || {
                    let filter = query.get().to_lowercase();
                    let mut list = view().gap_2();
                    for agent in agents().filter(|agent| {
                        format!("{} {}", agent.title, agent.id)
                            .to_lowercase()
                            .contains(&filter)
                    }) {
                        list = list.child(checkbox(
                            agent.title.into(),
                            move || marked.get().contains(agent.id),
                            move |enabled| {
                                marked.update(|set| {
                                    if enabled {
                                        set.insert(agent.id.into());
                                    } else {
                                        set.remove(agent.id);
                                    }
                                })
                            },
                        ));
                    }
                    list
                })))
                .child(dynamic(move || {
                    text(t!("skills.count", count = marked.get().len())).text_sm()
                }))
                .child(
                    toolbar()
                        .child(action(t!("skills.enable"), true, move || {
                            confirm(
                                session,
                                SkillBatch {
                                    targets: marked.get(),
                                    skills: skills.clone(),
                                },
                                false,
                            )
                        }))
                        .child(action(t!("skills.disable"), false, move || {
                            confirm(
                                session,
                                SkillBatch {
                                    targets: marked.get(),
                                    skills: disable.clone(),
                                },
                                true,
                            )
                        })),
                ),
        )
        .into_element()
}

fn all_batch(skills: BTreeSet<Key>) -> SkillBatch {
    SkillBatch {
        targets: available()
            .into_iter()
            .map(|agent| agent.id.to_owned())
            .collect(),
        skills,
    }
}

fn controls(session: Session, keys: BTreeSet<Key>) -> AnyElement {
    let batch = all_batch(keys.clone());
    let remove = batch.clone();
    toolbar()
        .child(action(t!("skills.on"), false, move || {
            confirm(session, batch.clone(), false)
        }))
        .child(action(t!("skills.off"), false, move || {
            confirm(session, remove.clone(), true)
        }))
        .child(targets(session, keys))
        .into_element()
}

fn discover(session: Session) -> AnyElement {
    let query = signal(String::new());
    let results = signal(None::<Vec<online::Hit>>);
    let pending = signal(false);
    let local = signal(false);
    view()
        .gap_2()
        .child(
            toolbar()
                .child(view().flex_1().child(search_box(t!("skills.input"), query)))
                .child(action(t!("skills.find"), true, move || {
                    if pending.get_untracked() {
                        return;
                    }
                    let input = query.get();
                    pending.set(true);
                    results.set(None);
                    local.set(false);
                    session.status.set(String::new());
                    spawn(async move {
                        let response = blocking(move || online::find(&input)).await;
                        pending.set(false);
                        match response {
                            Ok(Ok(hits)) => results.set(Some(hits)),
                            Ok(Err(err)) => session.status.set(format!("{err:#}")),
                            Err(err) => session.status.set(err.to_string()),
                        }
                    });
                }))
                .child(action(t!("skills.local"), false, move || {
                    local.set(!local.get());
                    results.set(None);
                })),
        )
        .child(dynamic(move || {
            if local.get() {
                return local_skills(session);
            }
            if pending.get() {
                return text(t!("app.busy")).into_element();
            }
            let Some(hits) = results.get() else {
                return view().into_element();
            };
            let mut list = view().gap_1();
            if hits.is_empty() {
                list = list.child(text(t!("skills.none")));
            }
            let store = session.data.get();
            for hit in hits {
                let installed = store
                    .library
                    .get(&hit.source)
                    .is_some_and(|source| source.skills.contains_key(&hit.id));
                let label = if installed {
                    t!("skills.refresh")
                } else {
                    t!("skills.add")
                };
                list = list.child(
                    toolbar()
                        .child(
                            text(format!("{}  /  {}", hit.source, hit.id))
                                .flex_1()
                                .truncate(),
                        )
                        .child(action(label, false, move || {
                            let hit = hit.clone();
                            session.run(move || online::install(&home()?, &hit));
                        })),
                );
            }
            view()
                .gap_2()
                .child(scroll().h(px(160.)).child(list))
                .child(
                    toolbar().child(action(t!("skills.close"), false, move || results.set(None))),
                )
                .into_element()
        }))
        .into_element()
}

fn agent_mark(agent: Agent, enabled: bool) -> AnyElement {
    view()
        .opacity(if enabled { 1.0 } else { 0.32 })
        .child(agent_icon(agent.id))
        .into_element()
}

fn badge(session: Session, agent: Agent, key: Key, status: Assignment) -> AnyElement {
    let enabled = matches!(status, Assignment::Assigned | Assignment::UpdateAvailable);
    let protected = status == Assignment::Local;
    let label = if protected {
        t!("resource.protected")
    } else if enabled {
        format!("{} · {}", t!("resource.assigned"), t!("skills.disable"))
    } else {
        t!("skills.enable")
    };
    let tip = format!("{} · {label}", agent.title);
    let mut content = view().relative().child(agent_mark(agent, enabled));
    if protected {
        content = content.child(
            view()
                .absolute()
                .right(px(-2.))
                .bottom(px(-2.))
                .rounded(px(4.))
                .bg(|| theme().background)
                .child(nsh_icon::icon(Lucide::Lock).size(px(12.))),
        );
    }
    let button = lb::button()
        .variant(lb::ButtonVariant::Ghost)
        .icon_only(true)
        .accessibility_label(tip.clone())
        .tooltip(lb::tooltip().child(text(tip)))
        .child(content);
    if protected {
        let mut menu = view().gap_1().child(text(agent.title));
        for kind in ["adopt-skill", "replace-skill", "delete-local-skill"] {
            menu = menu.child(skill_action(
                session,
                key.0.clone(),
                agent.id,
                key.1.clone(),
                kind,
            ));
        }
        return lb::popover().trigger(button).child(menu).into_element();
    }
    button
        .on_press(move |_: &_| {
            confirm(
                session,
                SkillBatch {
                    skills: [key.clone()].into(),
                    targets: [agent.id.into()].into(),
                },
                enabled,
            );
        })
        .into_element()
}

fn selection(keys: BTreeSet<Key>, marked: Signal<BTreeSet<Key>>, label: String) -> AnyElement {
    let check = keys.clone();
    checkbox(
        label,
        move || !check.is_empty() && check.is_subset(&marked.get()),
        move |enabled| {
            marked.update(|current| {
                if enabled {
                    current.extend(keys.clone());
                } else {
                    current.retain(|item| !keys.contains(item));
                }
            })
        },
    )
}

pub fn page(session: Session) -> AnyElement {
    if !agents::get(session.agent.get_untracked()).is_ok_and(|agent| agent.skills) {
        session.agent.set("codex");
    }
    let query = signal(String::new());
    let filter = signal(String::new());
    let sort = signal(0usize);
    let selecting = signal(false);
    let marked = signal(BTreeSet::<Key>::new());
    let folded = signal(BTreeSet::<String>::new());
    let offset = signal(0usize);
    effect(move || {
        query.get();
        filter.get();
        sort.get();
        offset.set(0);
    });
    let toggle = move || {
        selecting.set(!selecting.get());
        marked.set(Default::default());
    };
    let matches = signal(BTreeSet::<Key>::new());
    let tools = toolbar()
        .child(
            view()
                .min_w(px(128.))
                .flex_1()
                .child(search_box(t!("resource.filter"), query)),
        )
        .child(picker(t!("skills.agent"), filter, move || {
            session.config_revision.get();
            available().iter().map(|agent| agent.id.into()).collect()
        }))
        .child(dynamic(move || {
            let mut bar = toolbar();
            for (value, label) in [t!("skills.sort"), "A → Z".into(), "Z → A".into()]
                .into_iter()
                .enumerate()
            {
                bar = bar.child(action(label, sort.get() == value, move || sort.set(value)));
            }
            bar.child(action(
                if selecting.get() {
                    t!("skills.done")
                } else {
                    t!("skills.select")
                },
                false,
                toggle,
            ))
            .child(
                lb::popover()
                    .trigger(trigger("•••".into()))
                    .child(controls(session, matches.get())),
            )
        }));
    let body = dynamic(move || {
        session.config_revision.get();
        let store = session.data.get();
        let search = query.get().to_lowercase();
        let target = filter.get();
        let order = sort.get();
        let picking = selecting.get();
        let Ok(root) = home() else {
            return view().into_element();
        };
        let visible = available();
        let missing: Vec<_> = agents()
            .filter(|agent| !root.join(agent.dir).is_dir())
            .collect();
        let mut items = vec![];
        for (name, source) in store.sources.iter().chain(&store.library) {
            for id in source.skills.keys() {
                let detail = online::description(source, id);
                if !format!("{name} {id} {detail}")
                    .to_lowercase()
                    .contains(&search)
                {
                    continue;
                }
                if !target.is_empty()
                    && !matches!(
                        source.assignment(&root, &target, "skill", id),
                        Ok(Assignment::Assigned | Assignment::UpdateAvailable)
                    )
                {
                    continue;
                }
                items.push(((name.clone(), id.clone()), detail));
            }
        }
        if order != 0 {
            items.sort_by_key(|((_, id), _)| id.clone());
            if order == 2 {
                items.reverse();
            }
        }
        let keys = items
            .iter()
            .map(|(key, _)| key.clone())
            .collect::<BTreeSet<_>>();
        matches.set(keys.clone());
        let mut list = view().gap_2();
        if items.is_empty() {
            list = list.child(text(t!("resource.none")).text_color(|| theme().muted_foreground));
        }
        let total = items.len();
        let start = offset.get().min(total.saturating_sub(1) / 20 * 20);
        let mut group = String::new();
        for ((name, id), detail) in items.into_iter().skip(start).take(20) {
            if order == 0 && group != name {
                group = name.clone();
                let subset = keys
                    .iter()
                    .filter(|key| key.0 == name)
                    .cloned()
                    .collect::<BTreeSet<_>>();
                let mut bar = toolbar();
                if picking {
                    bar = bar.child(selection(subset.clone(), marked, name.clone()));
                }
                let arrow = if folded.get().contains(&name) {
                    "▸"
                } else {
                    "▾"
                };
                let heading = if picking {
                    format!("{arrow}  {}", subset.len())
                } else {
                    format!("{arrow}  {name}   {}", subset.len())
                };
                let fold = name.clone();
                bar = bar
                    .child(action(heading, false, move || {
                        folded.update(|groups| {
                            if !groups.remove(&fold) {
                                groups.insert(fold.clone());
                            }
                        })
                    }))
                    .child(view().flex_1())
                    .child(
                        lb::popover()
                            .trigger(trigger("•••".into()))
                            .child(controls(session, subset)),
                    );
                list = list.child(bar);
            }
            if order == 0 && folded.get().contains(&name) {
                continue;
            }
            let key = (name.clone(), id.clone());
            let source = store.source(&name).expect("listed source");
            let mut row = view()
                .flex_row()
                .items_center()
                .gap_2()
                .min_h(px(46.))
                .border_b_1()
                .border_color(|| theme().border);
            if picking {
                let check = key.clone();
                let change = key.clone();
                row = row.child(
                    lb::checkbox()
                        .accessibility_label(id.clone())
                        .checked(move || marked.get().contains(&check))
                        .on_change(move |enabled: &bool| {
                            marked.update(|set| {
                                if *enabled {
                                    set.insert(change.clone());
                                } else {
                                    set.remove(&change);
                                }
                            })
                        }),
                );
            } else {
                row = row.child(nsh_icon::icon(Lucide::FileText).size(px(18.)));
            }
            let info = view().flex_1().child(text(id.clone()).truncate());
            let subtitle = if order != 0 || detail.is_empty() {
                format!("{name}  {detail}")
            } else {
                detail
            };
            row = row.child(
                info.child(
                    text(subtitle)
                        .text_sm()
                        .truncate()
                        .text_color(|| theme().muted_foreground),
                ),
            );
            let mut full = !visible.is_empty();
            let mut icons = view().flex_row().items_center();
            let mut updates = vec![];
            let mut other = vec![];
            let mut assignments: Vec<_> = visible
                .iter()
                .map(|agent| {
                    let status = source
                        .assignment(&root, agent.id, "skill", &id)
                        .unwrap_or(Assignment::Local);
                    (agent, status)
                })
                .collect();
            assignments.sort_by_key(|(agent, status)| {
                (
                    agent.id != target,
                    !matches!(status, Assignment::Assigned | Assignment::UpdateAvailable),
                )
            });
            for (index, (agent, status)) in assignments.into_iter().enumerate() {
                if status == Assignment::UpdateAvailable {
                    updates.push(agent);
                }
                full &= matches!(status, Assignment::Assigned | Assignment::UpdateAvailable);
                if index < 4 {
                    let offset = if index == 0 { 0. } else { -10. };
                    icons = icons.child(view().ml(px(offset)).child(badge(
                        session,
                        *agent,
                        key.clone(),
                        status,
                    )));
                } else {
                    other.push((*agent, status));
                }
            }
            for agent in missing.iter().take(4usize.saturating_sub(visible.len())) {
                icons = icons.child(view().ml(px(-3.)).child(agent_mark(*agent, false)));
            }
            if !updates.is_empty() {
                let mut menu = view().w(px(254.)).gap_2();
                for agent in updates {
                    menu = menu.child(toolbar().child(text(agent.title).flex_1()).child(
                        skill_action(session, name.clone(), agent.id, id.clone(), "update-skill"),
                    ));
                }
                row = row.child(
                    lb::popover()
                        .trigger(trigger(t!("resource.update")))
                        .child(menu),
                );
            }
            if !other.is_empty() {
                let mut menu = view().gap_1();
                let count = other.len();
                for (agent, status) in other {
                    menu = menu.child(
                        toolbar()
                            .child(badge(session, agent, key.clone(), status))
                            .child(text(agent.title)),
                    );
                }
                icons = icons.child(
                    lb::popover()
                        .trigger(trigger(format!("+{count}")))
                        .child(scroll().h(px(210.)).child(menu)),
                );
            }
            let single: BTreeSet<Key> = [key].into();
            if !visible.is_empty() {
                let batch = all_batch(single.clone());
                row = row
                    .child(
                        lb::button()
                            .variant(if full {
                                lb::ButtonVariant::Secondary
                            } else {
                                lb::ButtonVariant::Outline
                            })
                            .tooltip(lb::tooltip().child(text(if full {
                                t!("skills.off")
                            } else {
                                t!("skills.on")
                            })))
                            .on_press(move |_: &_| confirm(session, batch.clone(), full))
                            .child(t!("skills.all")),
                    )
                    .child(icons);
            } else {
                row = row.child(icons);
            }
            let mut menu = view().gap_2().child(targets(session, single));
            if store.library.contains_key(&name) {
                let hit = online::Hit {
                    source: name.clone(),
                    id: id.clone(),
                };
                menu = menu
                    .child(action(t!("skills.refresh"), false, move || {
                        let hit = hit.clone();
                        session.run(move || online::install(&home()?, &hit));
                    }))
                    .child(action(t!("skills.forget"), false, move || {
                        let name = name.clone();
                        let id = id.clone();
                        let answer = nsh_base::alert_dialog()
                            .title(format!("{} · {id}", t!("skills.forget")))
                            .description(t!("skills.forgetHint"))
                            .action("forget", t!("skills.forget"))
                            .cancel("cancel", t!("editor.cancel"))
                            .close_on_escape(true)
                            .show();
                        session.task(async move {
                            if answer
                                .await
                                .is_ok_and(|reply| reply.action.as_deref() == Some("forget"))
                            {
                                session.run(move || {
                                    Store::change(&home()?, |store| store.forget_skill(&name, &id))
                                });
                            }
                        });
                    }));
            }
            list = list.child(row.child(lb::popover().trigger(trigger("•••".into())).child(menu)));
        }
        let mut pane = view().flex_1().gap_2().child(scroll().flex_1().child(list));
        if total > 20 {
            let mut nav = toolbar().child(text(t!(
                "resource.range",
                first = start + 1,
                last = (start + 20).min(total),
                total = total
            )));
            if start > 0 {
                nav = nav.child(action(t!("resource.previous"), false, move || {
                    offset.set(start - 20)
                }));
            }
            if start + 20 < total {
                nav = nav.child(action(t!("resource.next"), false, move || {
                    offset.set(start + 20)
                }));
            }
            pane = pane.child(nav);
        }
        if picking {
            pane = pane.child(dynamic(move || {
                let picked = marked.get();
                let mut bar = toolbar()
                    .child(selection(
                        keys.clone(),
                        marked,
                        format!("{} {}", t!("skills.all"), keys.len()),
                    ))
                    .child(text(t!("skills.count", count = picked.len())))
                    .child(view().flex_1());
                if !picked.is_empty() {
                    bar = bar.child(controls(session, picked)).child(action(
                        t!("batch.clear"),
                        false,
                        move || marked.set(Default::default()),
                    ));
                }
                bar.child(action(t!("skills.done"), false, toggle))
            }));
        }
        pane.into_element()
    });
    view()
        .flex_1()
        .gap_3()
        .child(discover(session))
        .child(tools)
        .child(body)
        .into_element()
}

pub fn agent_page(session: Session) -> AnyElement {
    let id = session.agent.get_untracked();
    let query = signal(String::new());
    let available = signal(false);
    let back = action(t!("skills.back"), false, move || session.navigate("agents"));
    view()
        .flex_1()
        .gap_3()
        .child(
            toolbar().child(back).child(agent_icon(id)).child(
                text(
                    agents::get(id)
                        .and_then(|agent| agent.skill_dir())
                        .map(|dir| {
                            let path = format!("~/{dir}/skills");
                            if agents().filter(|a| a.skill_dir().ok() == Some(dir)).count() > 1 {
                                format!("{path} · {}", t!("skills.shared"))
                            } else {
                                path
                            }
                        })
                        .unwrap_or_default(),
                )
                .text_sm(),
            ),
        )
        .child(search_box(t!("skills.searchAgent"), query))
        .child(dynamic(move || {
            session.config_revision.get();
            let store = session.data.get();
            let root = match home() {
                Ok(root) => root,
                Err(e) => return text(e.to_string()).into_element(),
            };
            let installed = match pica::local(&root, id) {
                Ok(names) => names,
                Err(e) => return text(e.to_string()).into_element(),
            };
            let mut sources = std::collections::BTreeMap::<&str, Vec<&String>>::new();
            for (name, source) in store.sources.iter().chain(&store.library) {
                for skill in source.skills.keys() {
                    sources.entry(skill).or_default().push(name);
                }
            }
            let mut rows = vec![];
            let mut count = 0;
            for (skill, names) in &sources {
                if installed
                    .binary_search_by(|s| s.as_str().cmp(skill))
                    .is_err()
                {
                    for name in names {
                        count += 1;
                        if available.get() {
                            rows.push((*skill, Some(name.as_str()), Assignment::Available));
                        }
                    }
                }
            }
            if !available.get() {
                for skill in &installed {
                    let Some(names) = sources.get(skill.as_str()) else {
                        rows.push((skill.as_str(), None, Assignment::Local));
                        continue;
                    };
                    let mut matched = false;
                    for name in names {
                        let status = store
                            .source(name)
                            .and_then(|s| s.assignment(&root, id, "skill", skill).ok());
                        if let Some(status @ (Assignment::Assigned | Assignment::UpdateAvailable)) =
                            status
                        {
                            rows.push((skill.as_str(), Some(name.as_str()), status));
                            matched = true;
                            break;
                        }
                    }
                    if !matched {
                        for name in names {
                            rows.push((skill.as_str(), Some(name.as_str()), Assignment::Local));
                        }
                    }
                }
            }
            let tabs = toolbar()
                .child(action(
                    t!("skills.installed", count = installed.len()),
                    !available.get(),
                    move || available.set(false),
                ))
                .child(action(
                    t!("skills.available", count = count),
                    available.get(),
                    move || available.set(true),
                ));
            let rows: Vec<_> = rows
                .into_iter()
                .map(|(skill, name, status)| {
                    let key = format!("{skill} {}", name.unwrap_or_default()).to_lowercase();
                    (key, skill.to_owned(), name.map(str::to_owned), status)
                })
                .collect();
            let offset = signal(0usize);
            effect(move || {
                query.get();
                offset.set(0);
            });
            let results = dynamic(move || {
                let search = query.get().trim().to_lowercase();
                let matches: Vec<_> = rows
                    .iter()
                    .filter(|(key, ..)| key.contains(&search))
                    .collect();
                let start = offset.get();
                let mut list = view().gap_2();
                for (_, skill, name, status) in matches.iter().copied().skip(start).take(30) {
                    let status = *status;
                    let origin = name.as_deref().unwrap_or_default();
                    let label = match status {
                        Assignment::Local => t!("skills.local"),
                        Assignment::Assigned | Assignment::UpdateAvailable => {
                            t!("resource.assigned")
                        }
                        Assignment::Available => String::new(),
                    };
                    let mut row = toolbar().child(
                        view()
                            .flex_1()
                            .child(text(skill.to_owned()).truncate())
                            .child(
                                text(format!("{label}  {origin}"))
                                    .text_sm()
                                    .text_color(|| theme().muted_foreground),
                            ),
                    );
                    let key = (origin.to_owned(), skill.to_owned());
                    let button =
                        |kind| skill_action(session, key.0.clone(), id, key.1.clone(), kind);
                    match status {
                        Assignment::Available => {
                            row = row.child(action(t!("skills.enable"), false, move || {
                                confirm(
                                    session,
                                    SkillBatch {
                                        targets: [id.to_owned()].into(),
                                        skills: [key.clone()].into(),
                                    },
                                    false,
                                )
                            }));
                        }
                        Assignment::Local if name.is_none() => {
                            row = row.child(button("archive-local"))
                        }
                        Assignment::Local => {
                            row = row
                                .child(button("adopt-skill"))
                                .child(button("replace-skill"))
                                .child(button("delete-local-skill"))
                        }
                        Assignment::Assigned | Assignment::UpdateAvailable => {
                            if status == Assignment::UpdateAvailable {
                                row = row.child(button("update-skill"));
                            }
                            row = row.child(button("remove-skill"));
                        }
                    }
                    list = list.child(row);
                }
                if matches.is_empty() {
                    list = list.child(text(t!("skills.none")));
                }
                let mut pages = toolbar();
                if start > 0 {
                    pages = pages.child(action(t!("resource.previous"), false, move || {
                        offset.set(start.saturating_sub(30))
                    }));
                }
                if start + 30 < matches.len() {
                    pages = pages.child(action(t!("resource.next"), false, move || {
                        offset.set(start + 30)
                    }));
                }
                view()
                    .flex_1()
                    .child(scroll().flex_1().child(list))
                    .child(pages)
            });
            view()
                .flex_1()
                .gap_3()
                .child(tabs)
                .child(results)
                .into_element()
        }))
        .into_element()
}
