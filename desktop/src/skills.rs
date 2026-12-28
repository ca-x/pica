use super::*;

use pica::{
    Assignment, SkillBatch, SkillOperation,
    agents::{self, Agent},
    online,
};
use std::collections::{BTreeMap, BTreeSet};

type Key = (String, String);

fn available(scope: &Management) -> Vec<Agent> {
    let Ok(root) = home() else { return vec![] };
    let mut dirs = BTreeSet::new();
    scope::targets(scope, "skill")
        .filter(|agent| {
            root.join(agent.dir).is_dir() && agent.skill_dir().is_ok_and(|dir| dirs.insert(dir))
        })
        .collect()
}

fn confirm(session: Session, batch: SkillBatch, op: SkillOperation) {
    if batch.targets.is_empty() || batch.skills.is_empty() {
        session.fail(t!("skills.target"));
        return;
    }
    let prefs = session.prefs.get_untracked();
    let (title, detail) = match op {
        SkillOperation::Remove => (t!("skills.remove"), t!("skills.protect")),
        SkillOperation::Update => (t!("resource.update"), t!("skills.updateHint")),
        SkillOperation::Install => {
            let linked =
                prefs.link_skills && home().is_ok_and(|root| pica::symlinks_available(&root));
            let mode = if linked {
                t!("skills.link")
            } else {
                t!("skills.copy")
            };
            (
                t!(
                    "batch.assign",
                    skills = batch.skills.len(),
                    agents = batch.targets.len()
                ),
                format!("{mode} · {}\n{}", t!("batch.keep"), t!("skills.trust")),
            )
        }
    };
    let target_names = batch
        .targets
        .iter()
        .map(|id| agent_title(id))
        .collect::<Vec<_>>()
        .join(", ");
    let skill_names =
        if batch.skills.len() > 6 || (batch.skills.len() > 1 && batch.targets.len() > 8) {
            t!("skills.count", count = batch.skills.len())
        } else {
            batch
                .skills
                .iter()
                .map(|(provider, id)| format!("{provider}/{id}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
    let summary = format!("{skill_names}\n{target_names}");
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
            if !batch.targets.iter().all(|id| session.skill_target(id)) {
                return;
            }
            session.run(move || {
                let root = home()?;
                batch.execute(&root, &Store::load(&root)?, prefs.english, op)
            });
        }
    });
}

fn confirm_local_delete(session: Session, agent: &'static str, skills: BTreeSet<String>) {
    if skills.is_empty() {
        session.fail(t!("resource.none"));
        return;
    }
    let title = t!("resource.deleteLocal");
    let names = skills.iter().cloned().collect::<Vec<_>>();
    let summary = if names.len() > 6 {
        t!("skills.count", count = names.len())
    } else {
        names.join(", ")
    };
    let answer = nsh_base::alert_dialog()
        .title(title.clone())
        .description(format!(
            "{summary}\n\n{}",
            t!("skills.localDeleteHint", agent = agent)
        ))
        .action("delete", title)
        .cancel("cancel", t!("editor.cancel"))
        .close_on_escape(true)
        .show();
    let english = session.prefs.get_untracked().english;
    let ids = skills.into_iter().collect::<Vec<_>>();
    session.task(async move {
        if answer
            .await
            .is_ok_and(|reply| reply.action.as_deref() == Some("delete"))
        {
            if !session.skill_target(agent) {
                return;
            }
            session.run(move || {
                let root = home()?;
                let store = Store::load(&root)?;
                let mut deleted = 0usize;
                let mut failures = BTreeMap::<String, (usize, String)>::new();
                for id in &ids {
                    match store.archive_local_skill(&root, agent, id) {
                        Ok(_) => deleted += 1,
                        Err(error) => {
                            let entry = failures
                                .entry(error.to_string())
                                .or_insert_with(|| (0, id.clone()));
                            entry.0 += 1;
                        }
                    }
                }
                let report = if english {
                    format!("Removed {deleted} local skills")
                } else {
                    format!("已移除 {deleted} 个本地技能")
                };
                if failures.is_empty() {
                    Ok(report)
                } else {
                    let mut details: Vec<_> = failures
                        .iter()
                        .take(3)
                        .map(|(error, (count, first))| {
                            if *count > 1 {
                                format!("{first}: {error} (×{count})")
                            } else {
                                format!("{first}: {error}")
                            }
                        })
                        .collect();
                    let more = failures.len().saturating_sub(details.len());
                    if more > 0 {
                        details.push(format!("+{more}"));
                    }
                    Err(anyhow::anyhow!("{report} · {}", details.join("; ")))
                }
            });
        }
    });
}

#[derive(serde::Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub(super) enum Command {
    Batch {
        targets: BTreeSet<String>,
        skills: BTreeSet<Key>,
        remove: bool,
    },
    Update {
        name: String,
        id: String,
        targets: BTreeSet<String>,
    },
    Archive {
        ids: BTreeSet<String>,
    },
    Manage {
        agent: String,
        name: String,
        id: String,
        action: String,
    },
    Copy {
        from: String,
        id: String,
    },
    Search {
        query: String,
    },
    Install {
        name: String,
        id: String,
    },
    Forget {
        name: String,
        id: String,
    },
}
fn agent_option(a: Agent) -> Value {
    json!({"value":a.id,"label":a.title})
}
impl Session {
    pub(super) fn skills(self, individual: bool) -> Result<Value> {
        let root = home()?;
        let store = self.data.get();
        let agent = self.agent.get();
        let scope = self.management.get();
        let visible = available(&scope);
        let mut rows = vec![];
        let mut installed = if individual {
            pica::local(&root, agent)?
                .into_iter()
                .collect::<BTreeSet<_>>()
        } else {
            BTreeSet::new()
        };
        let mut matched = BTreeSet::new();
        for (name, source) in store.sources.iter().chain(&store.library) {
            for id in source.skills.keys() {
                let detail = online::description(source, id);
                if individual {
                    let status = if installed.contains(id) {
                        source
                            .assignment(&root, agent, "skill", id)
                            .unwrap_or(Assignment::Local)
                    } else {
                        Assignment::Available
                    };
                    if matches!(status, Assignment::Assigned | Assignment::UpdateAvailable) {
                        matched.insert(id.clone());
                    }
                    rows.push(json!({"name":name,"id":id,"detail":if status==Assignment::Local{online::local_description(&root,agent,id)}else{detail},"status":format!("{status:?}")}));
                } else {
                    let assignments = visible
                        .iter()
                        .map(|a| {
                            let status = source
                                .assignment(&root, a.id, "skill", id)
                                .unwrap_or(Assignment::Local);
                            (a.id, format!("{status:?}"))
                        })
                        .collect::<BTreeMap<_, _>>();
                    rows.push(json!({"name":name,"id":id,"detail":detail,"library":store.library.contains_key(name),"assignments":assignments}));
                }
            }
        }
        if individual {
            rows.retain(|r| {
                r["status"] != "Local" || !matched.contains(r["id"].as_str().unwrap_or_default())
            });
            for row in &rows {
                if let Some(id) = row["id"].as_str() {
                    installed.remove(id);
                }
            }
            for id in installed {
                rows.push(json!({"name":"","id":id,"detail":online::local_description(&root,agent,&id),"status":"Local"}));
            }
        }
        let origins = if individual {
            scope::targets(&scope,"skill").filter(|a|a.id!=agent).map(|a|json!({"value":a.id,"label":a.title,"ids":pica::local(&root,a.id).unwrap_or_default()})).collect::<Vec<_>>()
        } else {
            vec![]
        };
        let results = self.results.get().map(|hits| {
            hits.iter()
                .map(|hit| json!({"id":hit.id,"name":hit.source,"detail":hit.description}))
                .collect::<Vec<_>>()
        });
        Ok(
            json!({"agent":agent,"rows":rows,"targets":scope::targets(&scope,"skill").map(agent_option).collect::<Vec<_>>(),"agents":visible.into_iter().map(agent_option).collect::<Vec<_>>(),"origins":origins,"results":results,"searching":self.searching.get()}),
        )
    }
    pub(super) fn skill_target(self, id: &str) -> bool {
        let scope = self.management.get_untracked();
        scope.enabled("skill")
            && scope.manages(id)
            && agents::get(id).is_ok_and(|a| a.id == id && a.skills)
    }
    pub(super) fn skill_action(self, command: Command) -> Result<()> {
        let current = self.agent.get_untracked();
        let valid = match &command {
            Command::Batch { targets, .. } | Command::Update { targets, .. } => {
                targets.iter().all(|id| self.skill_target(id))
            }
            Command::Manage { agent, .. } => self.skill_target(agent),
            Command::Copy { from, .. } => self.skill_target(from),
            _ => true,
        };
        anyhow::ensure!(
            matches!(self.section.get_untracked(), "skill" | "agent-skills")
                && self.skill_target(current)
                && valid,
            "{}",
            t!("scope.unavailable")
        );
        match command {
            Command::Batch {
                targets,
                skills,
                remove,
            } => confirm(
                self,
                SkillBatch { targets, skills },
                if remove {
                    SkillOperation::Remove
                } else {
                    SkillOperation::Install
                },
            ),
            Command::Update { name, id, targets } => confirm(
                self,
                SkillBatch {
                    targets,
                    skills: BTreeSet::from([(name, id)]),
                },
                SkillOperation::Update,
            ),
            Command::Archive { ids } => confirm_local_delete(self, current, ids),
            Command::Manage {
                agent,
                name,
                id,
                action,
            } => {
                let (kind, label, hint) = match action.as_str() {
                    "adopt" => ("adopt-skill", "resource.adopt", "resource.adoptHint"),
                    "replace" => ("replace-skill", "resource.replace", "resource.replaceHint"),
                    "archive" => (
                        "archive-local",
                        "resource.deleteLocal",
                        "skills.localDeleteHint",
                    ),
                    "delete" => (
                        "delete-local-skill",
                        "resource.deleteLocal",
                        "resource.deleteHint",
                    ),
                    "update" => ("update-skill", "resource.update", "resource.backup"),
                    "remove" => ("remove-skill", "resource.removeSkill", "resource.backup"),
                    _ => anyhow::bail!("Invalid skill operation"),
                };
                resource_views::run_skill_action(
                    self,
                    name,
                    agents::get(&agent)?.id,
                    id,
                    kind,
                    t!(label),
                    hint,
                );
            }
            Command::Copy { from, id } => {
                anyhow::ensure!(
                    !id.is_empty() && !from.is_empty() && from != current,
                    "{}",
                    t!("resource.localHint")
                );
                self.run(move || pica::copy_skill(&home()?, &from, current, &id));
            }
            Command::Search { query } => {
                if !self.searching.get_untracked() {
                    self.searching.set(true);
                    self.task(async move {
                        match blocking(move || online::find(&query)).await {
                            Ok(Ok(hits)) => self.results.set(Some(hits)),
                            Ok(Err(e)) => self.fail(e.to_string()),
                            Err(e) => self.fail(e.to_string()),
                        }
                        self.searching.set(false);
                    });
                }
            }
            Command::Install { name, id } => {
                self.run(move || {
                    online::install(
                        &home()?,
                        &online::Hit {
                            source: name,
                            id,
                            description: String::new(),
                        },
                    )
                });
            }
            Command::Forget { name, id } => {
                let answer = nsh_base::alert_dialog()
                    .title(format!("{} · {id}", t!("skills.forget")))
                    .description(t!("skills.forgetHint"))
                    .action("forget", t!("skills.forget"))
                    .cancel("cancel", t!("editor.cancel"))
                    .close_on_escape(true)
                    .show();
                self.task(async move {
                    if answer
                        .await
                        .is_ok_and(|reply| reply.action.as_deref() == Some("forget"))
                    {
                        if !self.management.get_untracked().enabled("skill") {
                            return;
                        }
                        self.run(move || {
                            Store::change(&home()?, |store| store.forget_skill(&name, &id))
                        });
                    }
                });
            }
        }
        Ok(())
    }
}
