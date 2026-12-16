use super::*;

pub(crate) fn skill_action_spec(
    kind: &'static str,
) -> (String, &'static str, Icon, lb::ButtonVariant) {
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

pub(crate) fn run_skill_action(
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
    let removed_source = t!("source.removed");
    let answer = nsh_base::alert_dialog()
        .title(format!("{label} · {id}"))
        .description(t!(
            hint,
            agent = format!("{} (~/{folder}/skills/{id})", agent_title(agent)),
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
                    .context(removed_source)?
                    .apply(&root, agent, kind, &id)
            });
        }
    });
}

pub(crate) fn skill_action(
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

pub(crate) fn skill_action_icon(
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

pub(crate) fn library(session: Session, kind: &'static str) -> AnyElement {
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
    let expanded = signal(std::collections::BTreeSet::<(String, String)>::new());
    let rows = dynamic(move || {
        session.config_revision.get();
        let data = session.data.get();
        let agent = session.agent.get();
        let instructions = (kind == "prompt")
            .then(|| {
                let root = home().ok()?;
                let plugin = pica::agents::get(agent).ok()?;
                let path = root.join(plugin.dir).join(plugin.instructions()?);
                std::fs::read_to_string(path).ok()
            })
            .flatten();
        let filter = query.get().trim().to_lowercase();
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
        if total == 0 {
            list = list.child(text(t!("resource.none")))
        }
        for (name, id, label) in items.into_iter().skip(start).take(20) {
            if kind == "prompt" {
                let body = data.sources[&name].prompts[&id].trim().to_owned();
                let appended = !body.is_empty()
                    && instructions.as_deref().is_some_and(|content| {
                        content.trim() == body
                            || content.match_indices(&body).any(|(start, _)| {
                                (start == 0 || content[..start].ends_with("\n\n"))
                                    && (content[start + body.len()..].trim().is_empty()
                                        || content[start + body.len()..].starts_with("\n\n"))
                            })
                    });
                let key = (name.clone(), id.clone());
                let open = expanded.get().contains(&key);
                let mut card_header = toolbar().child(
                    view().flex_1().child(text(id.clone())).child(
                        text(name.clone())
                            .text_sm()
                            .text_color(|| theme().muted_foreground),
                    ),
                );
                if appended {
                    card_header = card_header.child(text(t!("resource.appended")).text_sm());
                } else {
                    card_header = card_header.child(action(
                        t!("resource.assign", agent = agent_title(agent)),
                        false,
                        move || {
                            session.preview(name.clone(), kind, id.clone());
                        },
                    ));
                }
                card_header = card_header.child(icon_action(
                    if open {
                        Lucide::ChevronUp
                    } else {
                        Lucide::ChevronDown
                    },
                    if open {
                        t!("resource.collapsePrompt")
                    } else {
                        t!("resource.expandPrompt")
                    },
                    lb::ButtonVariant::Ghost,
                    move || {
                        expanded.update(|current| {
                            if !current.remove(&key) {
                                current.insert(key.clone());
                            }
                        })
                    },
                ));
                let body = text(body).text_sm().text_color(|| theme().muted_foreground);
                list = list.child(
                    view()
                        .gap_2()
                        .p_2()
                        .rounded(|| theme().radius)
                        .bg(|| theme().muted)
                        .child(card_header)
                        .child(if open { body } else { body.number_of_lines(2) }),
                );
                continue;
            }
            let title = t!("resource.assign", agent = agent_title(agent));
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
        let pane = view().flex_1().gap_2().child(scroll().flex_1().child(list));
        with_pagination(pane, offset, start, total, 20)
    });
    let pane = view().flex_1().max_w(px(1040.)).gap_3().child(
        toolbar()
            .child(agents)
            .child(text(t!("resource.trust")).text_sm()),
    );
    pane.child(search_box(t!("resource.filter"), query))
        .child(rows)
        .into_element()
}

pub(crate) fn local_skills(session: Session) -> AnyElement {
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
                            session.fail(t!("resource.localHint"));
                            return;
                        }
                        session.run(move || pica::copy_skill(&home()?, &from, to, &id));
                    },
                )),
        )
        .into_element()
}
