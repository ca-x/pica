use crate::{
    Assignment, Source,
    apply::{LinkMode, folder},
    hex, read, valid, write,
};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_BYTES: u64 = 64 << 20;
const MAX_ENTRIES: usize = 4096;

/// Whether Pica can create directory symbolic links under `root`.
///
/// Unix always allows them. Windows needs Developer Mode or elevated rights,
/// so probe with a temporary link in the user's directory and fall back to the
/// system temp directory when it is not writable.
pub fn symlinks_available(root: &Path) -> bool {
    #[cfg(unix)]
    {
        let _ = root;
        true
    }
    #[cfg(windows)]
    {
        let Ok(dir) = tempfile::tempdir_in(root).or_else(|_| tempfile::tempdir()) else {
            return false;
        };
        let target = dir.path().join("target");
        let link = dir.path().join("link");
        fs::create_dir(&target).is_ok() && std::os::windows::fs::symlink_dir(&target, &link).is_ok()
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = root;
        false
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SkillOperation {
    Install,
    Remove,
    Update,
}

#[derive(Clone, Default, PartialEq)]
pub struct SkillBatch {
    pub targets: BTreeSet<String>,
    pub skills: BTreeSet<(String, String)>,
}

impl SkillBatch {
    pub fn summary(&self) -> String {
        let names = self
            .skills
            .iter()
            .map(|(source, id)| format!("{source}/{id}"))
            .collect::<Vec<_>>();
        format!(
            "{} → {}",
            names.join(", "),
            self.targets.iter().cloned().collect::<Vec<_>>().join(", ")
        )
    }

    pub fn install(&self, root: &Path, store: &crate::Store, english: bool) -> Result<String> {
        self.apply(root, store, english, false)
    }
    pub fn apply(
        &self,
        root: &Path,
        store: &crate::Store,
        english: bool,
        remove: bool,
    ) -> Result<String> {
        let op = if remove {
            SkillOperation::Remove
        } else {
            SkillOperation::Install
        };
        self.execute(root, store, english, op)
    }

    pub fn execute(
        &self,
        root: &Path,
        store: &crate::Store,
        english: bool,
        op: SkillOperation,
    ) -> Result<String> {
        use SkillOperation::{Install, Remove, Update};
        let (kind, verb) = match op {
            Install => ("skill", if english { "Installed" } else { "已安装" }),
            Remove => ("remove-skill", if english { "Removed" } else { "已移除" }),
            Update => ("update-skill", if english { "Updated" } else { "已更新" }),
        };
        ensure!(
            !self.targets.is_empty() && !self.skills.is_empty(),
            "Select skills and agents / 请选择技能和 Agent"
        );
        let mut ids = BTreeSet::new();
        for (name, id) in &self.skills {
            valid(id)?;
            ensure!(ids.insert(id), "Duplicate skill / 同名技能: {id}");
            ensure!(
                store
                    .source(name)
                    .is_some_and(|source| source.skills.contains_key(id)),
                "Missing skill / 技能不存在: {name}/{id}"
            );
        }
        let mut folders = BTreeMap::new();
        for agent in &self.targets {
            folders.insert(folder(agent)?, agent);
        }
        let link_requested = op != Remove && crate::Preferences::load(root)?.link_skills;
        let mode = if link_requested && symlinks_available(root) {
            LinkMode::Link
        } else {
            LinkMode::Copy
        };
        let (mut changed, mut skipped) = (0, 0);
        let mut failures = BTreeMap::<String, (usize, String)>::new();
        for agent in folders.values() {
            for (name, id) in &self.skills {
                let source = store.source(name).context("Missing source")?;
                let result = source.skill_status(root, agent, id).and_then(|status| {
                    let eligible = match op {
                        Install => status == Assignment::Available,
                        Remove => {
                            matches!(status, Assignment::Assigned | Assignment::UpdateAvailable)
                        }
                        Update => status == Assignment::UpdateAvailable,
                    };
                    if eligible {
                        source.apply_skill(root, agent, id, kind, mode)?;
                    }
                    Ok(eligible)
                });
                match result {
                    Ok(true) => changed += 1,
                    Ok(false) => skipped += 1,
                    Err(error) => {
                        let entry = failures
                            .entry(error.to_string())
                            .or_insert_with(|| (0, format!("{agent}/{id}")));
                        entry.0 += 1;
                    }
                }
            }
        }
        let failed: usize = failures.values().map(|(count, _)| count).sum();
        let fallback = link_requested && mode == LinkMode::Copy;
        let note = match (fallback, english) {
            (true, true) => " · Symbolic links unavailable, copied instead",
            (true, false) => " · 无法创建软链接，已复制",
            _ => "",
        };
        let report = if english {
            format!("{verb} {changed} · Kept {skipped} · Failed {failed}{note}")
        } else {
            format!("{verb} {changed} · 已保留 {skipped} · 失败 {failed}{note}")
        };
        if failed > 0 {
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
            ensure!(failures.is_empty(), "{report} · {}", details.join("; "));
        }
        Ok(report)
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Receipt {
    #[serde(default)]
    linked: bool,
    origin: String,
    revision: String,
    files: BTreeMap<String, String>,
}

impl Receipt {
    fn shared(&self, root: &Path) -> Result<PathBuf> {
        ensure!(
            self.revision.len() == 64 && self.revision.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "Invalid revision"
        );
        Ok(root.join(".pica/skill-library").join(&self.revision))
    }
    fn matches(&self, root: &Path, target: &Path) -> Result<bool> {
        if self.linked {
            let shared = self.shared(root)?;
            if !target.is_symlink() || fs::read_link(target)? != shared || shared.is_symlink() {
                return Ok(false);
            }
        } else if target.is_symlink() {
            return Ok(false);
        }
        Ok(fingerprint(target)? == self.files)
    }
    fn place(&self, root: &Path, staging: &Path, target: &Path) -> Result<()> {
        if !self.linked {
            return Ok(fs::rename(staging, target)?);
        }
        let shared = self.shared(root)?;
        let library = root.join(".pica/skill-library");
        ensure!(
            !library.is_symlink() && !shared.is_symlink(),
            "Invalid skill library"
        );
        fs::create_dir_all(library)?;
        if shared.try_exists()? {
            ensure!(
                fingerprint(&shared)? == self.files,
                "Shared skill modified / 共享技能已修改"
            );
        } else {
            fs::rename(staging, &shared)?;
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(shared, target)?;
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(shared, target)
            .context("Enable Developer Mode or select Copy / 请启用开发者模式或选择复制")?;
        Ok(())
    }
}

fn receipt_path(root: &Path, dir: &str, id: &str) -> PathBuf {
    root.join(".pica/skills")
        .join(hex(&Sha256::digest(dir.as_bytes())))
        .join(format!("{id}.json"))
}

fn fingerprint(dir: &Path) -> Result<BTreeMap<String, String>> {
    let mut files = BTreeMap::new();
    let mut pending = vec![(dir.to_owned(), String::new())];
    let mut remaining = MAX_BYTES;
    while let Some((base, prefix)) = pending.pop() {
        for entry in fs::read_dir(base)? {
            let entry = entry?;
            let name = entry
                .file_name()
                .into_string()
                .ok()
                .context("技能文件名无效")?;
            let key = format!("{prefix}{name}");
            ensure!(files.len() < MAX_ENTRIES, "技能文件过多");
            let kind = entry.file_type()?;
            if kind.is_dir() {
                pending.push((entry.path(), format!("{key}/")));
                files.insert(key, String::new());
            } else {
                ensure!(kind.is_file(), "不更新符号链接或特殊文件");
                remaining = remaining
                    .checked_sub(entry.metadata()?.len())
                    .context("技能超过 64 MiB")?;
                let mut hash = Sha256::new();
                let mut file = fs::File::open(entry.path())?;
                let mut buffer = [0; 65536];
                loop {
                    let size = file.read(&mut buffer)?;
                    if size == 0 {
                        break;
                    }
                    hash.update(&buffer[..size]);
                }
                files.insert(key, hex(&hash.finalize()));
            }
        }
    }
    Ok(files)
}

fn revision(files: &BTreeMap<String, String>) -> String {
    let mut hash = Sha256::new();
    for (name, content) in files {
        for item in [name, content] {
            hash.update((item.len() as u64).to_be_bytes());
            hash.update(item.as_bytes());
        }
    }
    hex(&hash.finalize())
}

impl Source {
    fn skill_origin(&self) -> String {
        hex(&Sha256::digest(format!(
            "{}\0{}\0{}",
            self.kind, self.url, self.key
        )))
    }

    pub(crate) fn skill_status(&self, root: &Path, agent: &str, id: &str) -> Result<Assignment> {
        let files = self.skills.get(id).context("找不到技能")?;
        let dir = folder(agent)?;
        let base = root.join(dir).join("skills");
        let target = base.join(id);
        if base.is_symlink() {
            return Ok(Assignment::Local);
        }
        if !target.is_symlink() && !target.try_exists()? {
            return Ok(Assignment::Available);
        }
        let bytes = read(&receipt_path(root, dir, id))?;
        let Ok(receipt) = serde_json::from_slice::<Receipt>(&bytes) else {
            return Ok(Assignment::Local);
        };
        if receipt.origin != self.skill_origin() || !receipt.matches(root, &target).unwrap_or(false)
        {
            return Ok(Assignment::Local);
        }
        Ok(if revision(files) == receipt.revision {
            Assignment::Assigned
        } else {
            Assignment::UpdateAvailable
        })
    }

    pub(crate) fn manage_skill(
        &self,
        root: &Path,
        agent: &str,
        id: &str,
        kind: &str,
        mode: LinkMode,
    ) -> Result<String> {
        valid(id)?;
        let base = root.join(folder(agent)?).join("skills");
        let target = base.join(id);
        let receipt = receipt_path(root, folder(agent)?, id);
        let _lock = skill_lock(root)?;
        let status = self.skill_status(root, agent, id)?;
        ensure!(
            matches!(
                (kind, status),
                ("skill", Assignment::Available)
                    | ("update-skill", Assignment::UpdateAvailable)
                    | (
                        "adopt-skill" | "replace-skill" | "delete-local-skill",
                        Assignment::Local
                    )
                    | (
                        "remove-skill",
                        Assignment::Assigned | Assignment::UpdateAvailable
                    )
            ),
            "技能状态已变化或存在本地副本，未覆盖"
        );
        let local = status == Assignment::Local;
        if local {
            ensure!(
                !base.is_symlink() && !root.join(folder(agent)?).is_symlink(),
                "不能接管链接指向的技能目录"
            );
            ensure!(target.is_symlink() || target.is_dir(), "本地技能目录不存在");
        }
        let remove = matches!(kind, "remove-skill" | "delete-local-skill");
        let files = &self.skills[id];
        fs::create_dir_all(&base)?;
        let staging = tempfile::tempdir_in(&base)?;
        let mut remaining = MAX_BYTES;
        if !remove {
            ensure!(
                files.contains_key("SKILL.md") && files.len() <= MAX_ENTRIES,
                "技能不完整或文件过多"
            );
            for (name, encoded) in files {
                ensure!(
                    name.split('/').all(|part| !matches!(part, "" | "." | "..")
                        && !part.contains(['\\', ':', '\0'])),
                    "技能路径无效"
                );
                let bytes = STANDARD.decode(encoded)?;
                remaining = remaining
                    .checked_sub(bytes.len() as u64)
                    .context("技能超过 64 MiB")?;
                let path = staging.path().join(name);
                ensure!(!path.try_exists()?, "技能文件名冲突");
                write(&path, &bytes)?;
            }
        }
        let next = Receipt {
            linked: !remove && mode == LinkMode::Link,
            origin: self.skill_origin(),
            revision: revision(files),
            files: fingerprint(staging.path())?,
        };
        if kind == "adopt-skill" {
            ensure!(!target.is_symlink(), "不能直接接管外部链接，请使用替换");
            let current = fingerprint(&target)?;
            ensure!(target.join("SKILL.md").is_file(), "本地技能缺少 SKILL.md");
            let mut adopted = next;
            adopted.linked = false;
            if current != adopted.files {
                // Preserve the local contents and offer the source version as an explicit update.
                adopted.revision = revision(&current);
                adopted.files = current;
            }
            write(&receipt, &serde_json::to_vec(&adopted)?)?;
            return Ok(format!("已接管 {}", target.display()));
        }
        let mut backup = None;
        if status != Assignment::Available {
            let saved = backup_skill(root, agent, id, &target)?;
            backup = Some(saved);
        }
        let result = (|| -> Result<()> {
            if !local && let Some(saved) = &backup {
                let prior: Receipt = serde_json::from_slice(&read(&receipt)?)?;
                ensure!(prior.matches(root, saved)?, "技能已被修改");
            }
            if remove {
                if !local || receipt.try_exists()? {
                    fs::remove_file(&receipt)?;
                }
            } else {
                ensure!(!target.is_symlink() && !target.try_exists()?, "目标已存在");
                next.place(root, staging.path(), &target)?;
                if let Err(err) = write(&receipt, &serde_json::to_vec(&next)?) {
                    if next.linked {
                        #[cfg(unix)]
                        fs::remove_file(&target)?;
                        #[cfg(windows)]
                        fs::remove_dir(&target)?;
                    } else {
                        fs::rename(&target, staging.path())?;
                    }
                    return Err(err);
                }
            }
            Ok(())
        })();
        if let Some(saved) = backup {
            if let Err(err) = result {
                ensure!(
                    !target.is_symlink() && !target.try_exists()?,
                    "目标已变化，原技能保存在 {}",
                    saved.display()
                );
                fs::rename(&saved, &target)
                    .with_context(|| format!("原技能保存在 {}", saved.display()))?;
                return Err(err);
            }
            return Ok(format!("{agent} / {id}，原版本保存在 {}", saved.display()));
        }
        result?;
        Ok(format!("已安装 {}", target.display()))
    }
}

fn skill_lock(root: &Path) -> Result<fs::File> {
    let state = root.join(".pica");
    fs::create_dir_all(&state)?;
    let lock = fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(state.join("skills.lock"))?;
    lock.try_lock().context("另一个 Pica 正在修改技能")?;
    Ok(lock)
}

fn backup_skill(root: &Path, agent: &str, id: &str, target: &Path) -> Result<PathBuf> {
    let backups = root.join(".pica").join("skill-backups").join(agent);
    fs::create_dir_all(&backups)?;
    let saved = tempfile::tempdir_in(backups)?.keep().join(id);
    fs::rename(target, &saved)?;
    Ok(saved)
}

impl crate::Store {
    pub(crate) fn auto_update_skills(&self, root: &Path, english: bool) -> Result<String> {
        let prefs = crate::Preferences::load(root)?;
        if !prefs.auto_update_skills {
            return Ok(String::new());
        }
        let scope = crate::management::Management::load(root)?;
        if !scope.enabled("skill") {
            return Ok(String::new());
        }
        let mode = if prefs.link_skills && symlinks_available(root) {
            LinkMode::Link
        } else {
            LinkMode::Copy
        };
        let mut updated = 0;
        let mut failures = Vec::new();
        for agent in crate::agents::all()? {
            if !agent.skills || !scope.manages(agent.id) {
                continue;
            }
            for name in self.sources.keys().chain(
                self.library
                    .keys()
                    .filter(|name| !self.sources.contains_key(*name)),
            ) {
                let Some(source) = self.source(name) else {
                    continue;
                };
                for id in source.skills.keys() {
                    match source.skill_status(root, agent.id, id) {
                        Ok(Assignment::UpdateAvailable) => {
                            match source.apply_skill(root, agent.id, id, "update-skill", mode) {
                                Ok(_) => updated += 1,
                                Err(error) => {
                                    failures.push(format!("{}/{id}: {error:#}", agent.id))
                                }
                            }
                        }
                        Ok(_) => {}
                        Err(error) => failures.push(format!("{}/{id}: {error:#}", agent.id)),
                    }
                }
            }
        }
        if updated == 0 && failures.is_empty() {
            return Ok(String::new());
        }
        let mut report = if updated > 0 && english {
            format!(
                "Auto-updated {updated} {}",
                if updated == 1 { "skill" } else { "skills" }
            )
        } else if updated > 0 {
            format!("已自动更新 {updated} 个技能")
        } else if english {
            "Auto-update failed".into()
        } else {
            "自动更新失败".into()
        };
        if !failures.is_empty() {
            let detail = failures
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join("; ");
            let more = failures.len().saturating_sub(3);
            if more > 0 {
                report.push_str(&format!("; {detail}; +{more}"));
            } else {
                report.push_str(&format!("; {detail}"));
            }
        }
        Ok(report)
    }

    pub fn archive_local_skill(&self, root: &Path, agent: &str, id: &str) -> Result<String> {
        valid(id)?;
        let _lock = skill_lock(root)?;
        ensure!(
            !self
                .sources
                .values()
                .chain(self.library.values())
                .any(|s| s.skills.contains_key(id)),
            "技能来源已变化，请刷新"
        );
        let dir = folder(agent)?;
        let base = root.join(dir).join("skills");
        let target = base.join(id);
        ensure!(
            !root.join(dir).is_symlink() && !base.is_symlink() && target.join("SKILL.md").is_file(),
            "本地技能目录已变化"
        );
        let saved = backup_skill(root, agent, id, &target)?;
        let receipt = receipt_path(root, dir, id);
        if let Err(err) = fs::remove_file(receipt)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            ensure!(
                !target.is_symlink() && !target.try_exists()?,
                "原技能保存在 {}",
                saved.display()
            );
            fs::rename(&saved, &target)?;
            return Err(err.into());
        }
        Ok(format!("{agent} / {id}，原版本保存在 {}", saved.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Preferences, Store};
    use base64::{Engine, engine::general_purpose::STANDARD};

    fn source(version: &str) -> Source {
        let mut source = Source {
            kind: "repository".into(),
            url: "owner/repo".into(),
            ..Source::default()
        };
        source.skills.insert(
            "review".into(),
            BTreeMap::from([("SKILL.md".into(), STANDARD.encode(version))]),
        );
        source
    }

    fn installed(root: &Path) -> Result<String> {
        fs::read_to_string(root.join(folder("codex")?).join("skills/review/SKILL.md"))
            .map_err(Into::into)
    }

    #[test]
    fn update_rechecks_each_agent_and_never_installs_missing_copies() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let mut store = Store::default();
        store.sources.insert("owner/repo".into(), source("v2"));
        let initial = source("v1");
        for agent in ["codex", "claude", "gemini"] {
            initial.apply_skill(root, agent, "review", "skill", LinkMode::Copy)?;
        }
        let batch = SkillBatch {
            targets: ["codex", "claude", "gemini", "opencode"]
                .map(String::from)
                .into(),
            skills: [("owner/repo".into(), "review".into())].into(),
        };
        let path =
            |id| -> Result<PathBuf> { Ok(root.join(folder(id)?).join("skills/review/SKILL.md")) };
        fs::write(path("gemini")?, "local")?;
        assert_eq!(
            batch.execute(root, &store, true, SkillOperation::Update)?,
            "Updated 2 · Kept 2 · Failed 0"
        );
        assert_eq!(
            batch.execute(root, &store, true, SkillOperation::Update)?,
            "Updated 0 · Kept 4 · Failed 0"
        );
        assert_eq!(installed(root)?, "v2");
        assert_eq!(fs::read_to_string(path("claude")?)?, "v2");
        assert_eq!(fs::read_to_string(path("gemini")?)?, "local");
        assert!(!path("opencode")?.exists());
        Ok(())
    }

    #[test]
    fn auto_update_skills_only_updates_managed_copies() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let mut store = Store::default();
        store.sources.insert("owner/repo".into(), source("v1"));
        store
            .source("owner/repo")
            .context("test source")?
            .apply_skill(root, "codex", "review", "skill", LinkMode::Copy)?;
        assert_eq!(installed(root)?, "v1");

        store.sources.insert("owner/repo".into(), source("v2"));
        assert_eq!(store.auto_update_skills(root, true)?, "");
        assert_eq!(installed(root)?, "v1");

        Preferences {
            auto_update_skills: true,
            ..Preferences::default()
        }
        .save(root)?;
        let mut scope = crate::management::Management {
            managed_agents: Some(["claude".into()].into()),
            ..Default::default()
        };
        scope.save(root)?;
        assert_eq!(store.auto_update_skills(root, true)?, "");
        assert_eq!(installed(root)?, "v1");
        scope.managed_agents = None;
        scope.disabled_features.insert("skill".into());
        scope.save(root)?;
        assert_eq!(store.auto_update_skills(root, true)?, "");
        assert_eq!(installed(root)?, "v1");
        crate::management::Management::default().save(root)?;
        let report = store.auto_update_skills(root, true)?;
        assert!(report.contains("Auto-updated 1 skill"), "{report}");
        assert_eq!(installed(root)?, "v2");

        fs::write(
            root.join(folder("codex")?).join("skills/review/SKILL.md"),
            "local",
        )?;
        store.sources.insert("owner/repo".into(), source("v3"));
        assert_eq!(store.auto_update_skills(root, true)?, "");
        assert_eq!(installed(root)?, "local");

        Preferences {
            auto_update_skills: false,
            ..Preferences::default()
        }
        .save(root)?;
        assert_eq!(store.auto_update_skills(root, true)?, "");
        assert_eq!(installed(root)?, "local");
        Ok(())
    }
}
