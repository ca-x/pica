use crate::{Assignment, Source, apply::folder, read, valid, write};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const MAX_BYTES: u64 = 64 << 20;
const MAX_ENTRIES: usize = 4096;

#[derive(serde::Serialize, serde::Deserialize)]
struct Receipt {
    origin: String,
    revision: String,
    files: BTreeMap<String, String>,
}

fn receipt_path(root: &Path, dir: &str, id: &str) -> PathBuf {
    root.join(".pica/skills")
        .join(format!("{:x}", Sha256::digest(dir.as_bytes())))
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
                std::io::copy(&mut fs::File::open(entry.path())?, &mut hash)?;
                files.insert(key, format!("{:x}", hash.finalize()));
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
    format!("{:x}", hash.finalize())
}

impl Source {
    fn skill_origin(&self) -> String {
        format!(
            "{:x}",
            Sha256::digest(format!("{}\0{}\0{}", self.kind, self.url, self.key))
        )
    }

    pub(crate) fn skill_status(&self, root: &Path, agent: &str, id: &str) -> Result<Assignment> {
        let files = self.skills.get(id).context("找不到技能")?;
        let dir = folder(agent)?;
        let base = root.join(dir).join("skills");
        let target = base.join(id);
        if base.is_symlink() || target.is_symlink() {
            return Ok(Assignment::Local);
        }
        if !target.try_exists()? {
            return Ok(Assignment::Available);
        }
        let bytes = read(&receipt_path(root, dir, id))?;
        let Ok(receipt) = serde_json::from_slice::<Receipt>(&bytes) else {
            return Ok(Assignment::Local);
        };
        if receipt.origin != self.skill_origin()
            || !fingerprint(&target).is_ok_and(|actual| actual == receipt.files)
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
    ) -> Result<String> {
        valid(id)?;
        let base = root.join(folder(agent)?).join("skills");
        let target = base.join(id);
        let receipt = receipt_path(root, folder(agent)?, id);
        let state = root.join(".pica");
        fs::create_dir_all(&state)?;
        let lock = fs::File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(state.join("skills.lock"))?;
        lock.try_lock().context("另一个 Pica 正在修改技能")?;
        let status = self.skill_status(root, agent, id)?;
        ensure!(
            matches!(
                (kind, status),
                ("skill", Assignment::Available)
                    | ("update-skill", Assignment::UpdateAvailable)
                    | (
                        "remove-skill",
                        Assignment::Assigned | Assignment::UpdateAvailable
                    )
            ),
            "技能状态已变化或存在本地副本，未覆盖"
        );
        let files = &self.skills[id];
        fs::create_dir_all(&base)?;
        let staging = tempfile::tempdir_in(&base)?;
        let mut remaining = MAX_BYTES;
        if kind != "remove-skill" {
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
            origin: self.skill_origin(),
            revision: revision(files),
            files: fingerprint(staging.path())?,
        };
        let mut backup = None;
        if status != Assignment::Available {
            let backups = state.join("skill-backups").join(agent);
            fs::create_dir_all(&backups)?;
            let saved = tempfile::tempdir_in(backups)?.keep().join(id);
            fs::rename(&target, &saved)?;
            backup = Some(saved);
        }
        let result = (|| -> Result<()> {
            if let Some(saved) = &backup {
                let prior: Receipt = serde_json::from_slice(&read(&receipt)?)?;
                ensure!(
                    !saved.is_symlink() && fingerprint(saved)? == prior.files,
                    "技能已被修改"
                );
            }
            if kind == "remove-skill" {
                fs::remove_file(&receipt)?;
            } else {
                ensure!(!target.is_symlink() && !target.try_exists()?, "目标已存在");
                fs::rename(staging.path(), &target)?;
                if let Err(err) = write(&receipt, &serde_json::to_vec(&next)?) {
                    fs::rename(&target, staging.path())?;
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
