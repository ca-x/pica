use super::*;

pub(super) fn apply_thinking(session: Session, agent_id: &'static str, value: String) {
    let label = if value.is_empty() {
        t!("form.default").to_string()
    } else {
        choice_label("effort", &value)
    };
    let field_label = t!("option.effort").to_string();
    session.run_then(
        move || {
            let agent = agents::get(agent_id)?;
            let path = agent.path(&home()?, agent.option_file())?;
            let original = pica::read(&path)?;
            let updated = agent.set_option(std::str::from_utf8(&original)?, "effort", &value)?;
            if updated.as_bytes() != original.as_slice() {
                agents::save_all(&[(path, original, updated.into_bytes())])?;
            }
            Ok(format!("{} · {} {label}", agent.title, field_label))
        },
        move || {
            session.config_revision.update(|revision| *revision += 1);
        },
    );
}

pub(super) fn settings_form(session: Session, agent: agents::Agent, file: Rc<Draft>) -> AnyElement {
    let mut form = view().gap_3();
    let field_errors = signal(BTreeMap::<&'static str, String>::new());
    let form_error = signal(String::new());
    let selection = file
        .target
        .clone()
        .map(|(name, model)| (signal(name), signal(model)));
    if let Some((provider, model)) = selection {
        form = form.child(profile_fields(session, agent, provider, model));
    }
    let mut inputs = vec![];
    let submit = stored(None::<Rc<dyn Fn()>>);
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
                            .on_change(move |value: &String| input.set(value.clone()))
                            .on_submit(move |_: &String| {
                                if let Some(save) = submit.get() {
                                    save();
                                }
                            }),
                    ),
                );
            }
            let field_id = field.id;
            form = form.child(
                view()
                    .gap_1()
                    .child(row.child(icon_action(
                        Lucide::RotateCcw,
                        t!("form.reset"),
                        lb::ButtonVariant::Outline,
                        move || {
                            input.set(String::new());
                            field_errors.update(|errors| {
                                errors.remove(field_id);
                            });
                        },
                    )))
                    .child(dynamic(move || match field_errors.get().get(field_id) {
                        Some(message) => text(message.clone())
                            .text_sm()
                            .text_color(|| theme().destructive)
                            .into_element(),
                        None => view().into_element(),
                    })),
            );
        }
    }
    let cancel_inputs = inputs.clone();
    let original_target = file.target.clone();
    let save_text = t!(if file.target.is_some() {
        "profile.saveSwitch"
    } else {
        "form.save"
    });
    let cancel = move || {
        let close = move || {
            session.clear_status();
            session.draft.set(None);
        };
        let target_changed = selection.zip(original_target.as_ref()).is_some_and(
            |((provider, model), (original_provider, original_model))| {
                provider.get_untracked() != *original_provider
                    || model.get_untracked() != *original_model
            },
        );
        if target_changed
            || cancel_inputs
                .iter()
                .any(|(_, original, input)| *original != input.get_untracked())
        {
            confirm_discard(session, close);
        } else {
            close();
        }
    };
    bind_shortcut("escape", cancel.clone());
    let save = move || {
        field_errors.update(|errors| errors.clear());
        form_error.set(String::new());
        let (mut content, mut files) = match file.selected_files(agent, selection) {
            Ok(next) => next,
            Err(err) => {
                let message = err.to_string();
                session.fail(message.clone());
                form_error.set(message);
                return;
            }
        };
        let changed = |key| {
            inputs
                .iter()
                .any(|(id, original, input)| *id == key && *original != input.get_untracked())
        };
        if changed("context") && changed("compact") {
            match agent.set_option(&content, "compact", "") {
                Ok(next) => content = next,
                Err(err) => {
                    let message = err.to_string();
                    session.fail(message.clone());
                    form_error.set(message);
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
                    let message = err.to_string();
                    field_errors.update(|errors| {
                        errors.insert(*id, message.clone());
                    });
                    session.fail(format!("{}: {err}", t!(&format!("option.{id}"))));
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
            let saved = if file.target.is_some() {
                agents::ModelUndo::save(files)
                    .map(|undo| session.model_undo.set(Some(Rc::new(undo))))
            } else {
                agents::save_all(&files).map(|_| ())
            };
            if let Err(err) = saved {
                let message = err.to_string();
                session.fail(message.clone());
                form_error.set(message);
                return;
            }
        }
        session.draft.set(None);
        session.note(t!("form.saved"));
    };
    bind_shortcut("mod+s", save.clone());
    submit.replace(Some(Rc::new(save.clone())));

    view()
        .flex_1()
        .gap_3()
        .max_w(px(860.))
        .child(text(agent.title))
        .child(scroll().flex_1().child(form))
        .child(dynamic(move || {
            let message = form_error.get();
            if message.is_empty() {
                view().into_element()
            } else {
                text(message)
                    .text_sm()
                    .text_color(|| theme().destructive)
                    .into_element()
            }
        }))
        .child(
            toolbar()
                .child(action_icon(
                    Lucide::X,
                    t!(if selection.is_some() {
                        "profile.back"
                    } else {
                        "editor.cancel"
                    }),
                    false,
                    cancel,
                ))
                .child(action_icon(Lucide::Check, save_text, true, save)),
        )
        .into_element()
}
pub(super) fn choice_label(id: &str, value: &str) -> String {
    if id == "advisor_wait" && value == "1" {
        return value.to_owned();
    }
    match value {
        "0" | "off" => t!("choice.off"),
        "1" | "on" => t!("choice.on"),
        "low" | "medium" | "high" | "xhigh" | "max" | "ultra" | "none" | "minimal" | "auto"
        | "default" | "read-only" | "workspace-write" | "danger-full-access" | "untrusted"
        | "on-request" | "never" | "acceptEdits" | "plan" | "dontAsk" | "bypassPermissions" => {
            t!(&format!("choice.{value}"))
        }
        _ => value.to_owned(),
    }
}
