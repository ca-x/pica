//! Native policy for the sidebar, shortcuts, action targets and settings.
use super::*;
use pica::agents::{self, Agent};
use std::collections::BTreeSet;

const FEATURES: [&str; 5] = ["model", "advanced", "skill", "mcp", "prompt"];

#[derive(serde::Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub(super) enum Command {
    Agent { id: String, enabled: bool },
    OnlyCurrent,
    AllAgents,
    Feature { id: String, enabled: bool },
    AllFeatures { enabled: bool },
}

pub(super) fn minimal(scope: &Management) -> bool {
    FEATURES.iter().all(|id| !scope.enabled(id))
}

pub(super) fn supports(agent: Agent, section: &str) -> bool {
    match section {
        "mcp" => !agent.mcp.is_empty(),
        "prompt" => agent.instructions().is_some(),
        "skill" | "agent-skills" => agent.skills,
        _ => true,
    }
}

pub(super) fn targets(scope: &Management, section: &str) -> impl Iterator<Item = Agent> {
    agents::all()
        .unwrap_or_default()
        .iter()
        .copied()
        .filter(move |a| scope.manages(a.id) && supports(*a, section))
}

pub(super) fn available(scope: &Management, section: &str) -> bool {
    match section {
        "agents" => targets(scope, section).next().is_some(),
        "model" | "mcp" | "prompt" | "skill" => {
            scope.enabled(section) && targets(scope, section).next().is_some()
        }
        "agent-skills" => available(scope, "skill"),
        _ => true,
    }
}

impl Session {
    pub(super) fn scope_snapshot(self, list: bool) -> Result<Value> {
        let scope = self.management.get();
        let all = agents::all()?;
        let current = self.agent.get();
        let rows = list.then(|| {
            all.iter()
                .map(|a| {
                    json!({
                        "id":a.id, "name":a.title, "enabled":scope.manages(a.id)
                    })
                })
                .collect::<Vec<_>>()
        });
        let features = FEATURES.map(|id| json!({
            "id":id, "enabled":scope.enabled(id), "supported":targets(&scope, id).next().is_some()
        }));
        Ok(
            json!({"current":agent_title(current), "rows":rows, "features":features,
            "count":targets(&scope,"agents").count(), "total":all.len()}),
        )
    }

    pub(super) fn change_scope(self, command: Command) -> Result<()> {
        anyhow::ensure!(
            matches!(self.section.get_untracked(), "scope" | "managed")
                && self.draft.get_untracked().is_none()
                && !self.busy.get_untracked()
                && !self.syncing.get_untracked(),
            "{}",
            t!("app.busy")
        );
        let old = self.management.get_untracked();
        let mut next = (*old).clone();
        let current = self.agent.get_untracked();
        let set_feature = |scope: &mut Management, id: &str, enabled| {
            if enabled {
                scope.disabled_features.remove(id);
            } else {
                scope.disabled_features.insert(id.to_owned());
            }
        };
        match command {
            Command::Agent { id, enabled } => {
                let id = agents::get(&id)?.id;
                let all = agents::all()?;
                let ids = next
                    .managed_agents
                    .get_or_insert_with(|| all.iter().map(|a| a.id.to_owned()).collect());
                if enabled {
                    ids.insert(id.into());
                } else {
                    ids.remove(id);
                }
                if all.iter().all(|a| ids.contains(a.id)) {
                    next.managed_agents = None;
                }
            }
            Command::OnlyCurrent => {
                next.managed_agents = Some(BTreeSet::from([current.to_owned()]))
            }
            Command::AllAgents => next.managed_agents = None,
            Command::Feature { id, enabled } => {
                anyhow::ensure!(
                    FEATURES.contains(&id.as_str()),
                    "{}",
                    t!("scope.unavailable")
                );
                set_feature(&mut next, &id, enabled);
            }
            Command::AllFeatures { enabled } => {
                for id in FEATURES {
                    set_feature(&mut next, id, enabled);
                }
            }
        }
        if next == *old {
            return Ok(());
        }
        let first = targets(&next, "agents").next().context(t!("scope.last"))?;
        next.save(&home()?)?;
        if current.is_empty() || !next.manages(current) {
            self.agent.set(first.id);
        }
        if let Some((agent, _)) = self.model_undo.get_untracked()
            && !next.manages(agent)
        {
            self.model_undo.set(None);
        }
        self.management.set(Rc::new(next));
        self.note(t!("prefs.saved"));
        Ok(())
    }
}

#[test]
fn destinations_need_both_a_feature_and_a_capable_managed_agent() {
    let mut scope = Management {
        managed_agents: Some(["lody".into()].into()),
        ..Default::default()
    };
    assert!(available(&scope, "agents"));
    for section in ["mcp", "prompt", "skill", "agent-skills"] {
        assert!(!available(&scope, section));
    }
    scope
        .managed_agents
        .as_mut()
        .unwrap()
        .insert("claude".into());
    assert_eq!(targets(&scope, "mcp").next().unwrap().id, "claude");
    assert!(available(&scope, "agent-skills"));
    scope.disabled_features.insert("skill".into());
    assert!(!available(&scope, "agent-skills"));
    assert!(available(&scope, "mcp"));
}
