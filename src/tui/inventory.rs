use super::{App, Row};
use anyhow::Result;
use pica::{Assignment, agents};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Default)]
pub(super) struct Inventory {
    pub installed_count: usize,
    pub agents: Vec<Row>,
    pub detected: std::collections::BTreeSet<&'static str>,
    pub current_model: Option<(Option<String>, String)>,
    pub thinking: BTreeMap<&'static str, Option<String>>,
    pub local: BTreeMap<String, Vec<&'static str>>,
    owners: BTreeMap<String, Vec<&'static str>>,
    pub skills: Vec<Row>,
    pub available: std::collections::BTreeSet<(String, String)>,
    pub checked: std::collections::BTreeSet<(String, String)>,
}

impl App<'_> {
    pub(super) fn scan(&mut self) -> Result<()> {
        let mut inventory = Inventory::default();
        let mut rows = vec![];
        for agent in agents::all()? {
            let configured = (0..agent.files.len())
                .any(|i| agent.path(self.root, i).is_ok_and(|path| path.is_file()));
            let detected = configured
                || if agent.dir.starts_with("@/") {
                    agent
                        .path(self.root, 0)
                        .is_ok_and(|path| path.parent().is_some_and(Path::is_dir))
                } else {
                    !agent.dir.is_empty() && self.root.join(agent.dir).is_dir()
                };
            if detected {
                inventory.detected.insert(agent.id);
            }
            let mut detail = if configured {
                self.tr("有配置", "Config")
            } else if detected {
                self.tr("已检测 · 无配置", "Detected · No config")
            } else if agent.dir.is_empty() {
                self.tr("手动设置", "Manual")
            } else {
                self.tr("未检测到", "Not detected")
            }
            .to_string();
            if let Some((source, model)) = agent.configured_model(self.root, &self.store) {
                if agent.id == self.agent {
                    inventory.current_model = Some((source.clone(), model.clone()));
                }
                detail = format!("{} · {model}", self.tr("已配置", "Configured"));
                if let Some(source) = source {
                    detail.push_str(&format!(" · {source}"));
                }
            }
            if agent.options().iter().any(|field| field.id == "effort") {
                let thinking = agent
                    .path(self.root, agent.option_file())
                    .ok()
                    .and_then(|path| std::fs::read_to_string(path).ok())
                    .and_then(|content| agent.option_value(&content, "effort").ok().flatten());
                inventory.thinking.insert(agent.id, thinking);
            }
            if agent.skills && (detected || agent.id == self.agent) {
                match pica::local(self.root, agent.id) {
                    Ok(names) => {
                        if agent.id == self.agent {
                            inventory.installed_count = names.len();
                        }
                        detail.push_str(&format!(
                            " · {} {}",
                            self.tr("技能", "Skills"),
                            names.len()
                        ));
                        for name in names {
                            inventory.owners.entry(name).or_default().push(agent.id);
                        }
                    }
                    Err(_) => detail.push_str(self.tr(" · 技能读取失败", " · Skill scan failed")),
                }
            }
            rows.push((
                !configured,
                !detected,
                (agent.title.into(), agent.id.into(), detail),
            ));
        }
        rows.sort_by_key(|row| (row.0, row.1));
        inventory.agents = rows.into_iter().map(|row| row.2).collect();
        self.inventory = inventory;
        Ok(())
    }

    pub(super) fn scan_skills(&mut self) {
        let mut rows = vec![];
        let mut local = self.inventory.owners.clone();
        self.inventory.checked.clear();
        self.inventory.available.clear();
        for (name, source) in self.store.sources.iter().chain(&self.store.library) {
            for id in source.skills.keys() {
                let state = source.assignment(self.root, self.agent, "skill", id);
                if matches!(state, Ok(Assignment::Available)) {
                    self.inventory.available.insert((name.clone(), id.clone()));
                }
                let mut assigned = Vec::new();
                for &owner in self.inventory.owners.get(id).into_iter().flatten() {
                    let status = if owner == self.agent {
                        state.as_ref().ok().copied()
                    } else {
                        source.assignment(self.root, owner, "skill", id).ok()
                    };
                    if matches!(
                        status,
                        Some(Assignment::Assigned | Assignment::UpdateAvailable)
                    ) {
                        assigned.push(owner);
                        if let Some(owners) = local.get_mut(id) {
                            owners.retain(|&a| a != owner);
                        }
                        if owner == self.agent {
                            self.inventory.checked.insert((name.clone(), id.clone()));
                        }
                    }
                }
                let status = match state {
                    Ok(Assignment::Assigned) => self.tr("已安装", "Installed"),
                    Ok(Assignment::UpdateAvailable) => self.tr("可更新", "Update"),
                    Ok(Assignment::Local) => self.tr("本地保护", "Protected"),
                    Ok(Assignment::Available) => self.tr("未安装", "Available"),
                    Err(_) => self.tr("不可用", "Unavailable"),
                };
                let mut detail = if self.selection.multi() {
                    self.tr("已安装目标", "Installed on").to_owned()
                } else {
                    status.to_string()
                };
                if !assigned.is_empty() {
                    detail.push_str(" · ");
                    detail.push_str(&assigned.join(", "));
                } else if self.selection.multi() {
                    detail = self.tr("未安装", "Available").to_owned();
                }
                let description = pica::online::description(source, id);
                if !description.is_empty() {
                    detail.push_str(" · ");
                    detail.push_str(&description);
                }
                rows.push((name.clone(), id.clone(), detail));
            }
        }
        self.inventory.local = local;
        for (id, owners) in &self.inventory.local {
            if owners.is_empty() {
                continue;
            }
            let status = if self.selection.multi() {
                self.tr("本地复制", "Copy local")
            } else if owners.contains(&self.agent) {
                self.inventory.checked.insert((String::new(), id.clone()));
                self.tr("已安装", "Installed")
            } else {
                self.tr("未安装", "Available")
            };
            let owner = if owners.contains(&self.agent) {
                self.agent
            } else {
                owners[0]
            };
            let description = pica::online::local_description(self.root, owner, id);
            let mut detail = format!("{status} · {}", owners.join(", "));
            if !description.is_empty() {
                detail.push_str(" · ");
                detail.push_str(&description);
            }
            rows.push((String::new(), id.clone(), detail));
        }
        if !self.selection.multi() {
            rows.sort_by_key(|row| {
                !self
                    .inventory
                    .checked
                    .contains(&(row.0.clone(), row.1.clone()))
            });
        }
        self.inventory.skills = rows;
        self.reconcile_draft();
    }
}
