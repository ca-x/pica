use super::*;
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
impl Session {
    pub(super) fn resources(self, kind: &str) -> Result<Value> {
        let agent = self.agent.get();
        let agents = pica::agents::all()?
            .iter()
            .filter(|a| {
                if kind == "mcp" {
                    !a.mcp.is_empty()
                } else {
                    a.instructions().is_some()
                }
            })
            .map(|a| json!({"value":a.id,"label":a.title}))
            .collect::<Vec<_>>();
        let root = home()?;
        let plugin = pica::agents::get(agent)?;
        let instructions = plugin
            .instructions()
            .filter(|_| kind == "prompt")
            .and_then(|path| std::fs::read_to_string(root.join(plugin.dir).join(path)).ok());
        let mut rows = vec![];
        for (name, source) in &self.data.get().sources {
            if kind == "prompt" {
                for (id, prompt) in &source.prompts {
                    let body = prompt.trim();
                    let assigned = !body.is_empty()
                        && instructions.as_deref().is_some_and(|content| {
                            content.trim() == body
                                || content.match_indices(body).any(|(i, _)| {
                                    (i == 0 || content[..i].ends_with("\n\n"))
                                        && (content[i + body.len()..].trim().is_empty()
                                            || content[i + body.len()..].starts_with("\n\n"))
                                })
                        });
                    rows.push(json!({"name":name,"id":id,"body":body,"assigned":assigned}));
                }
            } else {
                for id in source.mcp.keys() {
                    let (assigned, error) = match source.assignment(&root, agent, "mcp", id) {
                        Ok(pica::Assignment::Available) => (false, String::new()),
                        Ok(pica::Assignment::Local) => (false, t!("resource.protected")),
                        Ok(_) => (true, String::new()),
                        Err(e) => (false, e.to_string()),
                    };
                    rows.push(json!({"name":name,"id":id,"assigned":assigned,"error":error}));
                }
            }
        }
        Ok(json!({"agents":agents,"agent":agent,"title":plugin.title,"rows":rows}))
    }
}
