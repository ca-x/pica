use super::{App, Pending};
use anyhow::{Context, Result, ensure};
use crossterm::event::{
    KeyCode,
    KeyCode::{Char, Enter, Esc},
};
use pica::{SkillBatch, Store, agents};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

type Skill = (String, String);

#[derive(Default)]
pub(super) struct Selection {
    // A draft contains explicit changes only. A rescan must never turn a
    // pending install into a removal, or a hidden row into a change.
    drafts: BTreeMap<&'static str, Draft>,
    step: Step,
    pub(super) batch: SkillBatch,
}

#[derive(Default)]
enum Step {
    #[default]
    Single,
    Skills,
    Targets {
        query: String,
        index: usize,
    },
}

impl Selection {
    pub(super) fn unapplied_count(&self) -> usize {
        self.drafts
            .values()
            .map(|draft| draft.add.len() + draft.remove.len())
            .sum::<usize>()
            + self.batch.skills.len()
            + self.batch.targets.len()
    }

    pub(super) fn multi(&self) -> bool {
        !matches!(self.step, Step::Single)
    }

    pub(super) fn exit_multi(&mut self) {
        self.step = Step::Single;
        self.batch = SkillBatch::default();
    }
}

#[derive(Default, Clone)]
pub(super) struct Draft {
    pub(super) add: BTreeSet<Skill>,
    pub(super) remove: BTreeSet<Skill>,
}

impl Draft {
    fn empty(&self) -> bool {
        self.add.is_empty() && self.remove.is_empty()
    }
    fn set(&mut self, key: Skill, installed: bool, selected: bool) {
        self.add.remove(&key);
        self.remove.remove(&key);
        if installed && !selected {
            self.remove.insert(key);
        } else if !installed && selected {
            self.add.insert(key);
        }
    }
}

impl App<'_> {
    pub(super) fn draft(&self) -> Option<&Draft> {
        self.selection.drafts.get(self.agent).filter(|d| !d.empty())
    }

    pub(super) fn reset_draft(&mut self) {
        self.selection.drafts.remove(self.agent);
    }

    pub(super) fn reconcile_draft(&mut self) {
        if let Some(draft) = self.selection.drafts.get_mut(self.agent) {
            draft
                .add
                .retain(|key| self.inventory.available.contains(key));
            draft
                .remove
                .retain(|key| self.inventory.checked.contains(key));
        }
    }

    pub(super) fn skill_mark(&self, key: &Skill) -> (&'static str, &'static str) {
        if self.selection.multi() {
            return (
                " ",
                if self.selection.batch.skills.contains(key) {
                    "[x]"
                } else {
                    "[ ]"
                },
            );
        }
        if let Some(draft) = self.draft() {
            if draft.add.contains(key) {
                return ("+", "[x]");
            }
            if draft.remove.contains(key) {
                return ("-", "[ ]");
            }
        }
        if self.inventory.checked.contains(key) {
            (" ", "[x]")
        } else if self.inventory.available.contains(key) {
            (" ", "[ ]")
        } else {
            (" ", "[-]")
        }
    }

    pub(super) fn mark_skills(&mut self, key: KeyCode) -> Result<()> {
        let single = matches!(key, Char(' ' | 'd'));
        let rows = if single {
            std::slice::from_ref(
                self.rows
                    .get(self.index)
                    .context(self.tr("没有选中项", "Nothing selected"))?,
            )
        } else {
            &self.rows
        };
        for (name, id, _) in rows {
            let item = (name.clone(), id.clone());
            if self.selection.multi() {
                let marked = &mut self.selection.batch.skills;
                if key == Char('A') || !marked.remove(&item) {
                    marked.insert(item);
                }
                continue;
            }
            let installed = self.inventory.checked.contains(&item);
            if name.is_empty() || !(installed || self.inventory.available.contains(&item)) {
                if single {
                    self.message = self
                        .tr(
                            "本地副本受保护，按 Enter 查看或复制",
                            "Local copy protected. Enter to inspect or copy.",
                        )
                        .into();
                }
                continue;
            }
            let draft = self.selection.drafts.entry(self.agent).or_default();
            let selected = if installed {
                !draft.remove.contains(&item)
            } else {
                draft.add.contains(&item)
            };
            let next = match key {
                Char('A') => true,
                Char('d') => false,
                _ => !selected,
            };
            draft.set(item, installed, next);
        }
        Ok(())
    }

    pub(super) fn preview_draft(&mut self) -> Result<()> {
        let draft = self
            .draft()
            .context(self.tr("没有待应用的改动", "No pending changes"))?
            .clone();
        let folder = agents::get(self.agent)?.skill_dir()?;
        let mut message = format!(
            "{} · ~/{folder}/skills\n{} {} · {} {}",
            self.agent,
            self.tr("新增", "Install"),
            draft.add.len(),
            self.tr("移除", "Remove"),
            draft.remove.len()
        );
        if agents::all()?
            .iter()
            .any(|a| a.id != self.agent && a.skill_dir().ok() == Some(folder))
        {
            message.push_str(self.tr(
                "\n共享目录，其他共用此目录的 Agent 也会受影响",
                "\nShared folder. Other agents using it are affected.",
            ));
        }
        let mut ids = BTreeSet::new();
        for (sign, items) in [("+", &draft.add), ("-", &draft.remove)] {
            for (name, id) in items {
                ensure!(ids.insert(id), "Duplicate skill / 同名技能: {id}");
                write!(message, "\n{sign} {name}/{id}")?;
            }
        }
        self.message = message;
        self.pending = Some(Pending::Changes(draft));
        Ok(())
    }

    pub(super) fn apply_draft(&mut self, draft: Draft) -> Result<String> {
        let store = Store::load(self.root)?;
        let batch = |skills| SkillBatch {
            targets: [self.agent.to_owned()].into(),
            skills,
        };
        let result = (|| -> Result<String> {
            let mut reports = vec![];
            // Install first. A failed installation must not trigger removals.
            if !draft.add.is_empty() {
                reports.push(batch(draft.add).install(self.root, &store, self.english)?);
            }
            if !draft.remove.is_empty() {
                reports.push(batch(draft.remove).apply(self.root, &store, self.english, true)?);
            }
            Ok(reports.join("\n"))
        })();
        self.reload()?;
        result
    }

    fn multi_targets(&mut self) -> Result<()> {
        ensure!(
            !self.selection.batch.skills.is_empty(),
            self.tr("请先选择技能", "Select skills first")
        );
        self.selection.step = Step::Targets {
            query: std::mem::take(&mut self.query),
            index: self.index,
        };
        self.switch(1);
        Ok(())
    }

    pub(super) fn back_to_skills(&mut self) {
        let previous = std::mem::replace(&mut self.selection.step, Step::Skills);
        self.switch(3);
        if let Step::Targets { query, index } = previous {
            self.query = query;
            self.index = index;
            self.filter();
        }
    }

    fn preview_batch(&mut self) -> Result<()> {
        let batch = &self.selection.batch;
        ensure!(
            !batch.skills.is_empty() && !batch.targets.is_empty(),
            self.tr("请选择技能和目标 Agent", "Select skills and target agents")
        );
        let mut message = format!(
            "{} · {} × {}\n{}",
            self.tr(
                "只补装缺少的技能，保留已有副本",
                "Install missing skills only. Keep existing copies."
            ),
            batch.skills.len(),
            batch.targets.len(),
            batch.targets.iter().cloned().collect::<Vec<_>>().join(", ")
        );
        let shared = batch.targets.iter().any(|id| {
            agents::get(id)
                .and_then(agents::Agent::skill_dir)
                .is_ok_and(|dir| dir == ".agents")
        });
        if shared {
            message.push_str(self.tr(
                "\n包含共享目录 ~/.agents/skills，其他共用此目录的 Agent 也会受影响",
                "\nIncludes ~/.agents/skills. Other agents sharing it are affected.",
            ));
        }
        let mut ids = BTreeSet::new();
        for (name, id) in &batch.skills {
            ensure!(ids.insert(id), "Duplicate skill / 同名技能: {id}");
            if name.is_empty() {
                let owner = self.local_owner(id)?;
                write!(
                    message,
                    "\n+ {} · {owner}/{id}",
                    self.tr("本地复制", "Copy local")
                )?;
            } else {
                write!(message, "\n+ {name}/{id}")?;
            }
        }
        self.message = message;
        self.pending = Some(Pending::Batch(batch.clone()));
        Ok(())
    }

    fn local_owner(&self, id: &str) -> Result<&'static str> {
        let owners = self
            .inventory
            .local
            .get(id)
            .context("Missing local skill")?;
        if owners.contains(&self.agent) {
            return Ok(self.agent);
        }
        owners.first().copied().context("Missing local skill owner")
    }

    pub(super) fn install_batch(&self, mut batch: SkillBatch) -> Result<String> {
        let local: Vec<_> = batch
            .skills
            .iter()
            .filter(|(source, _)| source.is_empty())
            .map(|(_, id)| self.local_owner(id).map(|from| (from, id.clone())))
            .collect::<Result<_>>()?;
        batch.skills.retain(|(source, _)| !source.is_empty());
        let mut reports = Vec::new();
        if !batch.skills.is_empty() {
            reports.push(batch.install(self.root, &Store::load(self.root)?, self.english)?);
        }
        if !local.is_empty() {
            let mut seen = BTreeSet::new();
            let (mut copied, mut kept) = (0, 0);
            for agent in &batch.targets {
                let dir = agents::get(agent)?.skill_dir()?;
                if !seen.insert(dir) {
                    continue;
                }
                let base = self.root.join(dir).join("skills");
                ensure!(
                    !base.is_symlink(),
                    "Linked skill directory / 技能目录为软链接: {agent}"
                );
                for (from, id) in &local {
                    let target = base.join(id);
                    if target.is_symlink() || target.try_exists()? {
                        kept += 1;
                    } else {
                        pica::copy_skill(self.root, from, agent, id)
                            .with_context(|| format!("{from}/{id} → {agent}"))?;
                        copied += 1;
                    }
                }
            }
            reports.push(format!(
                "{} {copied} · {} {kept}",
                self.tr("已复制", "Copied"),
                self.tr("已保留", "Kept")
            ));
        }
        Ok(reports.join("\n"))
    }

    pub(super) fn selection_key(&mut self, key: KeyCode) -> Result<bool> {
        if key == Char('m') {
            if self.picker.is_some() {
                self.leave_picker();
            }
            if self.selection.multi() {
                let previous = std::mem::take(&mut self.selection.step);
                self.selection.exit_multi();
                if let Step::Targets { query, index } = previous {
                    self.switch(3);
                    self.query = query;
                    self.index = index;
                    self.filter();
                    return Ok(true);
                }
            } else {
                self.selection.step = Step::Skills;
            }
            if self.page == 3 {
                self.scan_skills();
                self.filter();
            } else {
                self.switch(3);
            }
            return Ok(true);
        }
        if !self.selection.multi() {
            // Keep the previous Skills → 2 shortcut for additive selections.
            if self.page == 3
                && key == Char('2')
                && let Some(draft) = self.draft().filter(|d| d.remove.is_empty())
            {
                self.selection.batch.skills = draft.add.clone();
                self.selection.step = Step::Skills;
                self.multi_targets()?;
                return Ok(true);
            }
            if key == Char('@') && self.page == 3 {
                ensure!(
                    self.draft().is_none_or(|draft| draft.remove.is_empty()),
                    self.tr(
                        "请先应用或撤销待移除项",
                        "Apply or reset removals before quick apply"
                    )
                );
            }
            return Ok(false);
        }
        match (self.page, key) {
            (3, Char('b' | 'a' | '@' | '2') | Enter) => self.multi_targets()?,
            (3, Char('x')) => self.selection.batch.skills.clear(),
            (3, Char('d')) => {
                self.message = self
                    .tr(
                        "多目标只补装缺少的技能",
                        "Multi-agent mode installs missing skills only",
                    )
                    .into();
            }
            (1, Char(' ')) => {
                let id = self.selected()?.1;
                if !self.selection.batch.targets.remove(&id) {
                    self.selection.batch.targets.insert(id);
                }
            }
            (1, Char('A' | 'I')) => {
                for (_, id, _) in &self.rows {
                    if key == Char('A') || !self.selection.batch.targets.remove(id) {
                        self.selection.batch.targets.insert(id.clone());
                    }
                }
            }
            (1, Char('x')) => self.selection.batch.targets.clear(),
            (1, Char('b') | Enter) => self.preview_batch()?,
            (1, Esc) if self.query.is_empty() => self.back_to_skills(),
            (1, Char('4')) => self.back_to_skills(),
            _ => return Ok(false),
        }
        Ok(true)
    }
}

#[cfg(test)]
mod quit_tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn quitting_counts_changes_for_other_agents_and_batch_selection() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut app = App::new(temp.path(), true)?;
        app.selection
            .drafts
            .entry("claude")
            .or_default()
            .add
            .insert(("provider".into(), "skill".into()));
        app.selection.batch.targets.insert("codex".into());
        assert!(app.key(Char('q'), 16)?);
        let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
        terminal.draw(|frame| app.draw(frame))?;
        let contents = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(contents.contains("2 unapplied changes"));
        assert!(app.key(Char('n'), 16)?);
        assert_eq!(app.selection.unapplied_count(), 2);
        assert!(app.key(Char('q'), 16)?);
        assert!(!app.key(Char('y'), 16)?);
        Ok(())
    }
}
