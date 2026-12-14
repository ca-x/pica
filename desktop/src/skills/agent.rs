use super::*;

pub fn agent_page(session: Session) -> AnyElement {
    let id = session.agent.get_untracked();
    let query = signal(String::new());
    let available = signal(false);
    let selecting = signal(false);
    let marked = signal(BTreeSet::<Key>::new());
    let back = icon_action(
        Lucide::ArrowLeft,
        t!("skills.back"),
        lb::ButtonVariant::Outline,
        move || session.navigate("agents"),
    );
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
                .child(choices(
                    t!("skills.tabs"),
                    move || {
                        (if available.get() {
                            "available"
                        } else {
                            "installed"
                        })
                        .to_owned()
                    },
                    vec![
                        (
                            "installed".into(),
                            t!("skills.installed", count = installed.len()),
                        ),
                        ("available".into(), t!("skills.available", count = count)),
                    ],
                    move |value| {
                        available.set(value == "available");
                        marked.set(Default::default());
                    },
                ))
                .child(view().flex_1())
                .child(dynamic(move || {
                    icon_action(
                        if selecting.get() {
                            Lucide::Check
                        } else {
                            Lucide::ListChecks
                        },
                        if selecting.get() {
                            t!("skills.done")
                        } else {
                            t!("skills.select")
                        },
                        lb::ButtonVariant::Outline,
                        move || {
                            let next = !selecting.get_untracked();
                            selecting.set(next);
                            if !next {
                                marked.set(Default::default());
                            }
                        },
                    )
                }));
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
                    let key = (origin.to_owned(), skill.to_owned());
                    let mut row = toolbar();
                    if selecting.get() {
                        let check = key.clone();
                        let change = key.clone();
                        row = row.child(
                            lb::checkbox()
                                .accessibility_label(skill.to_owned())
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
                    }
                    row = row.child(
                        view()
                            .flex_1()
                            .child(text(skill.to_owned()).truncate())
                            .child(
                                text(format!("{label}  {origin}"))
                                    .text_sm()
                                    .text_color(|| theme().muted_foreground),
                            ),
                    );
                    if !selecting.get() {
                        let button = |kind| {
                            skill_action_icon(session, key.0.clone(), id, key.1.clone(), kind)
                        };
                        match status {
                            Assignment::Available => {
                                row = row.child(icon_action(
                                    Lucide::Check,
                                    t!("skills.enable"),
                                    lb::ButtonVariant::Outline,
                                    move || {
                                        confirm(
                                            session,
                                            SkillBatch {
                                                targets: [id.to_owned()].into(),
                                                skills: [key.clone()].into(),
                                            },
                                            false,
                                        )
                                    },
                                ));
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
                    }
                    list = list.child(row);
                }
                if matches.is_empty() {
                    let message = if !search.is_empty() {
                        t!("skills.noMatch")
                    } else if available.get() {
                        t!("skills.noAvailable")
                    } else {
                        t!("skills.noInstalled")
                    };
                    list = list.child(text(message));
                }
                let mut pages = toolbar();
                if start > 0 {
                    pages = pages.child(icon_action(
                        Lucide::ChevronLeft,
                        t!("resource.previous"),
                        lb::ButtonVariant::Outline,
                        move || offset.set(start.saturating_sub(30)),
                    ));
                }
                if start + 30 < matches.len() {
                    pages = pages.child(icon_action(
                        Lucide::ChevronRight,
                        t!("resource.next"),
                        lb::ButtonVariant::Outline,
                        move || offset.set(start + 30),
                    ));
                }
                let mut pane = view().flex_1().child(scroll().flex_1().child(list));
                if selecting.get() {
                    let picked = marked.get();
                    let selectable: BTreeSet<Key> = matches
                        .iter()
                        .copied()
                        .map(|(_, skill, name, _)| {
                            (name.clone().unwrap_or_default(), skill.clone())
                        })
                        .collect();
                    let mut bar = toolbar()
                        .child(selection(selectable.clone(), marked, t!("skills.all")))
                        .child(text(t!("skills.count", count = picked.len())))
                        .child(view().flex_1());
                    if !picked.is_empty() {
                        if available.get() {
                            let skills = picked.clone();
                            bar = bar.child(icon_action(
                                Lucide::Check,
                                t!("skills.enable"),
                                lb::ButtonVariant::Outline,
                                move || {
                                    confirm(
                                        session,
                                        SkillBatch {
                                            targets: [id.to_owned()].into(),
                                            skills: skills.clone(),
                                        },
                                        false,
                                    )
                                },
                            ));
                        } else {
                            let assigned: BTreeSet<Key> = matches
                                .iter()
                                .copied()
                                .filter(|(_, skill, name, status)| {
                                    matches!(
                                        status,
                                        Assignment::Assigned | Assignment::UpdateAvailable
                                    ) && picked.contains(&(
                                        name.clone().unwrap_or_default(),
                                        skill.clone(),
                                    ))
                                })
                                .map(|(_, skill, name, _)| {
                                    (name.clone().unwrap_or_default(), skill.clone())
                                })
                                .collect();
                            let local: BTreeSet<String> = matches
                                .iter()
                                .copied()
                                .filter(|(_, skill, name, status)| {
                                    *status == Assignment::Local
                                        && picked.contains(&(
                                            name.clone().unwrap_or_default(),
                                            skill.clone(),
                                        ))
                                })
                                .map(|(_, skill, _, _)| skill.clone())
                                .collect();
                            if !assigned.is_empty() {
                                let skills = assigned.clone();
                                bar = bar.child(icon_action(
                                    Lucide::Unlink,
                                    t!("resource.removeSkill"),
                                    lb::ButtonVariant::Destructive,
                                    move || {
                                        confirm(
                                            session,
                                            SkillBatch {
                                                targets: [id.to_owned()].into(),
                                                skills: skills.clone(),
                                            },
                                            true,
                                        )
                                    },
                                ));
                            }
                            if !local.is_empty() {
                                let skills = local.clone();
                                bar = bar.child(icon_action(
                                    Lucide::Trash,
                                    t!("resource.deleteLocal"),
                                    lb::ButtonVariant::Destructive,
                                    move || confirm_local_delete(session, id, skills.clone()),
                                ));
                            }
                        }
                        bar = bar.child(icon_action(
                            Lucide::X,
                            t!("batch.clear"),
                            lb::ButtonVariant::Outline,
                            move || marked.set(Default::default()),
                        ));
                    }
                    bar = bar.child(icon_action(
                        Lucide::Check,
                        t!("skills.done"),
                        lb::ButtonVariant::Outline,
                        move || {
                            selecting.set(false);
                            marked.set(Default::default());
                        },
                    ));
                    pane = pane.child(bar);
                }
                pane.child(pages)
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
