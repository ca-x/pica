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
            agent.save_option(&home()?, "effort", &value)?;
            Ok(format!("{} · {} {label}", agent.title, field_label))
        },
        move || {
            session.config_revision.update(|revision| *revision += 1);
        },
    );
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
impl Session {
    pub(crate) fn editor(self) -> Result<Value> {
        let file = self.draft.get().context(t!("editor.noFiles"))?;
        let agent = agents::get(file.agent)?;
        let mut fields = vec![];
        let mut contents = vec![];
        let mut backup = None;
        if file.form {
            for field in agent.options() {
                let id = field.id;
                let group = match id {
                    _ if field.numeric() => 2,
                    "effort" | "verbosity" | "subagent_effort" => 0,
                    "checkpoints" | "memory_usage" => 5,
                    "approval" | "sandbox" | "permission_mode" | "advisor_tool" | "ultracode" => 3,
                    _ if id.ends_with("_name") => 4,
                    _ => 1,
                };
                let value = agent.option_value(&file.content, id);
                fields.push(json!({"id":id,"group":group,"label":t!(&format!("option.{id}")),"choices":choices(id,field.choices),"error":value.as_ref().err().map(ToString::to_string),"value":value.ok().flatten().unwrap_or_default()}));
            }
            fields.sort_by_key(|f| f["group"].as_u64());
        } else {
            contents.push(json!({"path":file.path,"value":file.content}));
            for (path, _, updated) in &file.companions {
                contents.push(json!({"path":path,"value":String::from_utf8_lossy(updated)}));
            }
            let previous = file.path.with_added_extension("pica.bak");
            if previous.is_file() && !previous.is_symlink() {
                backup = std::fs::read_to_string(previous).ok();
            }
        }
        Ok(
            json!({"agent":agent.title,"form":file.form,"label":t!(file.save_label),"fields":fields,"contents":contents,"backup":backup,"target":file.target,"profile":file.target.as_ref().map(|_|self.profile(agent))}),
        )
    }
    pub(super) fn save_options(
        self,
        file: &Draft,
        options: BTreeMap<String, String>,
        target: Option<ModelPath>,
    ) -> Result<()> {
        let agent = agents::get(file.agent)?;
        anyhow::ensure!(
            file.target.is_some() == target.is_some(),
            "{}",
            t!("profile.choose")
        );
        let (content, mut changes) = file.selected_files(agent, target, &|original| {
            let mut content = original.to_owned();
            if options.contains_key("context") && options.contains_key("compact") {
                content = agent.set_option(&content, "compact", "")?;
            }
            if agent.id == "kimi"
                && options.contains_key("subagent")
                && options.contains_key("subagent_effort")
            {
                content = agent.set_option(&content, "subagent_effort", "")?;
            }
            for field in agent.options() {
                if let Some(value) = options.get(field.id) {
                    content = agent.set_option(&content, field.id, value).map_err(|e| {
                        anyhow::anyhow!("{}: {e}", t!(&format!("option.{}", field.id)))
                    })?;
                }
            }
            Ok(content)
        })?;
        if file.target.is_some()
            || content != file.content
            || changes.iter().any(|(_, before, after)| before != after)
        {
            changes.push((
                file.path.clone(),
                file.original.clone(),
                content.into_bytes(),
            ));
            if file.target.is_some() {
                self.model_undo
                    .set(Some((agent.id, Rc::new(agents::ModelUndo::save(changes)?))));
            } else {
                agents::save_all(&changes)?;
            }
        }
        Ok(())
    }
}
