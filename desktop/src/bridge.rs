//! The desktop boundary only exposes data needed by the active page. File
//! contents cross it only for editing. Write guards and native dialogs stay in Rust.
use super::*;
use pica::{agents, updates};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Action {
    Focus,
    Close {
        system: bool,
    },
    Agent {
        id: String,
    },
    Scope {
        #[serde(flatten)]
        command: scope::Command,
    },
    Preferences {
        prefs: pica::Preferences,
    },
    Startup {
        enabled: Option<bool>,
    },
    CheckUpdate,
    Updates {
        settings: updates::Settings,
    },
    Link {
        target: String,
    },
    Source {
        name: String,
        action: String,
    },
    Connect {
        template: String,
        name: String,
        address: String,
        key: String,
        model: String,
        auto: bool,
        replace: bool,
    },
    Catalog {
        #[serde(flatten)]
        command: catalog::Command,
    },
    Skill {
        #[serde(flatten)]
        command: skills::Command,
    },
    Preview {
        name: String,
        id: String,
        detach: bool,
    },
}

impl Session {
    pub(super) fn snapshot(self, route: &str) -> Result<Value> {
        if matches!(
            route,
            "agents" | "skill" | "agent-skills" | "editor" | "mcp" | "prompt"
        ) {
            self.config_revision.get();
        }
        Ok(match route {
            "scope" | "managed" => self.scope_snapshot(route == "managed")?,
            "settings" => {
                let prefs = self.prefs.get();
                let startup = match self.startup.get() {
                    settings::Startup::Unknown => "unknown",
                    settings::Startup::Loading => "loading",
                    settings::Startup::Ready(true) => "on",
                    settings::Startup::Ready(false) => "off",
                };
                let scope = self.management.get();
                let skills = scope::available(&scope, "skill");
                json!({"prefs":prefs, "startup":startup, "skills":skills,
                    "palette":prefs.omarchy.then(|| nsh_omarchy::active_theme().name().to_owned()),
                    "count":scope::targets(&scope,"agents").count(),
                    "linkAvailable":!skills || !prefs.link_skills || pica::symlinks_available(&home()?)})
            }
            "about" => json!({
                "version": env!("CARGO_PKG_VERSION"), "checking": self.checking.get(),
                "updates": updates::Settings::load(&home()?).unwrap_or_default()
            }),
            "sources" | "providers" => {
                let pages = self.pages.get();
                let templates = pages
                    .iter()
                    .map(|p| {
                        json!({
                            "value": p.id, "label": p.title, "url": p.url, "model": p.model,
                            "protocol": p.protocol, "manual": p.form.fields.contains(&Field::Model)
                        })
                    })
                    .collect::<Vec<_>>();
                let store = self.data.get();
                let sources = store.sources.iter().map(|(name,s)| json!({
                    "name": name, "icon": s.icon, "favicon": ui::favicon(s), "kind": s.kind,
                    "url": s.url, "count": s.models.len(), "auto": s.sync_enabled(),
                    "model": if !s.discovered && s.models.len()==1 {s.models.keys().next()} else {None}
                })).collect::<Vec<_>>();
                let scope = self.management.get();
                json!({"sources": sources, "templates": templates, "minimal":scope::minimal(&scope),
                    "allResources":(["mcp", "skill", "prompt"].iter().all(|id| scope.enabled(id)))})
            }
            "model" | "agents" => self.catalog(route == "agents")?,
            "editor" => self.editor()?,
            "skill" | "agent-skills" => self.skills(route == "agent-skills")?,
            _ => self.resources(route)?,
        })
    }
    pub(super) fn dispatch(self, raw: &str) -> Result<()> {
        let action = serde_json::from_str::<Action>(raw)?;
        match action {
            Action::Focus => match self.section.get_untracked() {
                "agents" | "skill" | "agent-skills" => {
                    self.config_revision.update(|revision| *revision += 1)
                }
                "settings" => self.refresh_startup(None),
                _ => {}
            },
            Action::Close { system } => self.close(system),
            Action::Scope { command } => self.change_scope(command)?,
            Action::Agent { id } => {
                let agent = agents::get(&id)?;
                anyhow::ensure!(
                    self.management.get_untracked().manages(agent.id)
                        && scope::supports(agent, self.section.get_untracked())
                        && self.draft.get_untracked().is_none(),
                    "{}",
                    t!("scope.unavailable")
                );
                self.agent.set(agent.id);
            }
            Action::Preferences { prefs } => self.change(prefs),
            Action::Startup { enabled } => self.refresh_startup(enabled),
            Action::CheckUpdate => self.update(false),
            Action::Updates { mut settings } => {
                settings.install &= settings.automatic;
                settings
                    .save(&home()?)
                    .map_err(|_| anyhow::anyhow!(t!("update.invalid")))?;
                self.note(t!("prefs.saved"));
            }
            Action::Link { target } => {
                let url = match target.as_str() {
                    "issues" => "https://github.com/ca-x/pica/issues",
                    "releases" => "https://github.com/ca-x/pica/releases?q=desktop-v",
                    _ => "https://github.com/ca-x/pica",
                };
                self.task(async move {
                    if !open_url(url).await {
                        self.fail(t!("about.failed"));
                    }
                });
            }
            Action::Source { name, action } => match action.as_str() {
                "browse" => self.browse_source(name),
                "remove" => {
                    self.run(move || Store::change(&home()?, |store| store.remove(&name)));
                }
                "refresh" => {
                    let english = self.prefs.get_untracked().english;
                    self.run(move || Store::sync_at(&home()?, Some(&name), english, || Ok(())));
                }
                _ => anyhow::bail!("Unknown source operation"),
            },
            Action::Connect {
                template,
                name,
                address,
                key,
                model,
                auto,
                replace,
            } => {
                let page = self
                    .pages
                    .get_untracked()
                    .into_iter()
                    .find(|p| p.id == template)
                    .context(t!("source.missing"))?;
                let saved = name.clone();
                let input = plugins::Connection {
                    name,
                    address,
                    key,
                    model,
                    ..Default::default()
                };
                let origin = self.section.get_untracked();
                let status = t!("source.saved");
                self.run_then(
                    move || {
                        Store::change(&home()?, |store| {
                            page.save_local(store, input, replace, auto)?;
                            Ok(status)
                        })
                    },
                    move || {
                        self.initialize_source(page, saved.clone());
                        if self.section.get_untracked() == origin
                            && self.draft.get_untracked().is_none()
                        {
                            self.browse_source(saved);
                        }
                    },
                );
            }
            Action::Preview { name, id, detach } => {
                let kind = match (self.section.get_untracked(), detach) {
                    ("mcp", true) => "remove-mcp",
                    ("mcp", false) => "mcp",
                    ("prompt", false) => "prompt",
                    _ => anyhow::bail!("Invalid preview"),
                };
                self.preview(name, kind, id);
            }
            Action::Catalog { command } => self.catalog_action(command)?,
            Action::Skill { command } => self.skill_action(command)?,
        }
        Ok(())
    }
}
