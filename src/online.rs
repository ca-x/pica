use crate::{Source, Store, valid};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::blocking::Client;
use std::{collections::BTreeMap, io::Read, path::Path, time::Duration};

const LIMIT: u64 = 64 << 20;
type Files = BTreeMap<String, String>;

#[derive(Clone, PartialEq, serde::Deserialize)]
pub struct Hit {
    pub source: String,
    #[serde(rename = "skillId")]
    pub id: String,
    /// The skill's description, when the search result or repository has one.
    #[serde(default)]
    pub description: String,
}

impl Store {
    pub fn forget_skill(&mut self, name: &str, id: &str) -> Result<String> {
        let source = self.library.get_mut(name).context("Unknown repository")?;
        source.skills.remove(id).context("Missing skill")?;
        if source.skills.is_empty() {
            self.library.remove(name);
        }
        Ok(format!("{name} / {id}"))
    }
    pub fn source(&self, name: &str) -> Option<&Source> {
        self.sources.get(name).or_else(|| self.library.get(name))
    }
}

fn repository(input: &str) -> Result<(String, String)> {
    let input = input.trim().trim_end_matches('/').trim_end_matches(".git");
    let gitlab = input.starts_with("https://gitlab.com/");
    let path = input
        .strip_prefix("https://github.com/")
        .or_else(|| input.strip_prefix("https://gitlab.com/"))
        .unwrap_or(input);
    let parts: Vec<_> = path.split('/').collect();
    ensure!(
        parts.len() == 2
            && parts
                .iter()
                .all(|part| valid(part).is_ok() && part.is_ascii() && !part.contains(' ')),
        "Expected owner/repo / 请输入仓库地址"
    );
    Ok(if gitlab {
        (
            format!("https://gitlab.com/{path}"),
            format!(
                "https://gitlab.com/{path}/-/archive/HEAD/{}-HEAD.tar.gz",
                parts[1]
            ),
        )
    } else {
        (
            path.into(),
            format!("https://codeload.github.com/{path}/tar.gz/HEAD"),
        )
    })
}

fn archive(input: impl Read) -> Result<BTreeMap<String, Files>> {
    let stream = flate2::read::GzDecoder::new(input.take(LIMIT)).take(LIMIT + 1);
    let mut archive = tar::Archive::new(stream);
    let mut files = BTreeMap::new();
    for (index, entry) in archive.entries()?.enumerate() {
        ensure!(index < 16384, "Repository too large");
        let mut entry = entry?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let path = entry
            .path()?
            .to_str()
            .context("Invalid UTF-8 path")?
            .to_owned();
        let Some((_, relative)) = path.split_once('/') else {
            continue;
        };
        ensure!(
            relative.len() <= 4096
                && relative.split('/').count() <= 64
                && !relative.contains(['\\', ':', '\0'])
                && relative
                    .split('/')
                    .all(|part| !matches!(part, "" | "." | "..")),
            "Unsafe archive path"
        );
        let mut bytes = vec![];
        entry.read_to_end(&mut bytes)?;
        ensure!(
            files
                .insert(relative.to_owned(), STANDARD.encode(bytes))
                .is_none(),
            "Duplicate path"
        );
    }
    ensure!(archive.into_inner().limit() > 0, "Repository too large");
    let mut groups = BTreeMap::new();
    for (path, contents) in &files {
        let Some(prefix) = path
            .strip_suffix("SKILL.md")
            .filter(|prefix| prefix.is_empty() || prefix.ends_with('/'))
        else {
            continue;
        };
        let id = if prefix.is_empty() {
            metadata(contents, "name")
        } else {
            prefix
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .into()
        };
        if valid(&id).is_err() {
            continue;
        }
        ensure!(groups.insert(prefix, id).is_none(), "Duplicate skill");
    }
    let mut results = BTreeMap::new();
    for id in groups.values() {
        ensure!(
            results.insert(id.clone(), Files::new()).is_none(),
            "Duplicate skill: {id}"
        );
    }
    for (path, contents) in &files {
        let mut prefix = path.as_str();
        loop {
            prefix = prefix.rfind('/').map_or("", |end| &prefix[..=end]);
            if let Some(id) = groups.get(&prefix) {
                let skill = results.get_mut(id).context("Missing skill")?;
                ensure!(skill.len() < 4096, "Too many files");
                skill.insert(path[prefix.len()..].to_owned(), contents.clone());
                break;
            }
            if prefix.is_empty() {
                break;
            }
            prefix = prefix.trim_end_matches('/');
        }
    }
    Ok(results)
}

// Only the YAML header is needed, even for skills with large examples.
const HEADER_BYTES: usize = 24 * 1024;

fn metadata(encoded: &str, key: &str) -> String {
    encoded
        .get(..encoded.len().min(HEADER_BYTES / 3 * 4))
        .and_then(|prefix| STANDARD.decode(prefix).ok())
        .and_then(|bytes| header_field(&bytes, key))
        .unwrap_or_default()
}

fn header_field(bytes: &[u8], key: &str) -> Option<String> {
    let text = String::from_utf8_lossy(bytes).replace("\r\n", "\n");
    let front = text
        .trim_start_matches('\u{feff}')
        .strip_prefix("---\n")?
        .split_once("\n---")?
        .0;
    let doc: serde_yaml::Value = serde_yaml::from_str(front).ok()?;
    Some(
        doc[key]
            .as_str()?
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// Read an installed skill's description, leaving unreadable or missing metadata blank.
pub fn local_description(root: &Path, agent: &str, id: &str) -> String {
    let read = || -> Option<String> {
        valid(id).ok()?;
        let dir = crate::agents::get(agent).ok()?.skill_dir().ok()?;
        let path = root.join(dir).join("skills").join(id).join("SKILL.md");
        if !path.is_file() {
            return None;
        }
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .ok()?
            .take(HEADER_BYTES as u64)
            .read_to_end(&mut bytes)
            .ok()?;
        header_field(&bytes, "description")
    };
    read().unwrap_or_default()
}

pub fn description(source: &Source, id: &str) -> String {
    source
        .skills
        .get(id)
        .and_then(|files| files.get("SKILL.md"))
        .map(|value| metadata(value, "description"))
        .unwrap_or_default()
}

fn client() -> Result<Client> {
    Ok(Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(45))
        .user_agent("Pica")
        .build()?)
}

pub fn find(input: &str) -> Result<Vec<Hit>> {
    let input = input.trim();
    ensure!(!input.is_empty(), "Enter a keyword / 请输入关键词");
    if input.contains('/') {
        let (source, url) = repository(input)?;
        let skills = archive(client()?.get(url).send()?.error_for_status()?)?;
        return Ok(skills
            .into_iter()
            .map(|(id, files)| {
                let description = files
                    .get("SKILL.md")
                    .map(|value| metadata(value, "description"))
                    .unwrap_or_default();
                Hit {
                    source: source.clone(),
                    id,
                    description,
                }
            })
            .collect());
    }
    #[derive(serde::Deserialize)]
    struct Results {
        skills: Vec<Hit>,
    }
    let response = client()?
        .get("https://skills.sh/api/search")
        .query(&[("q", input), ("limit", "30")])
        .send()?
        .error_for_status()?;
    let results: Results = serde_json::from_reader(response.take(1 << 20))?;
    Ok(results
        .skills
        .into_iter()
        .filter(|hit| repository(&hit.source).is_ok() && valid(&hit.id).is_ok())
        .collect())
}

pub fn install(root: &Path, hit: &Hit) -> Result<String> {
    valid(&hit.id)?;
    let (name, url) = repository(&hit.source)?;
    let files = archive(client()?.get(url).send()?.error_for_status()?)?
        .remove(&hit.id)
        .context("Skill not found / 仓库中没有此技能")?;
    Store::change(root, |store| {
        let source = store.library.entry(name.clone()).or_insert_with(|| Source {
            kind: "repository".into(),
            url: name.clone(),
            ..Default::default()
        });
        source.skills.insert(hit.id.clone(), files);
        Ok(format!("{name} / {}", hit.id))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};

    #[test]
    fn imports_nested_skills_separately_and_skips_links() -> Result<()> {
        let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
        for (path, contents) in [
            ("repo/SKILL.md", "---\nname: root\n---\n"),
            ("repo/skills/review/SKILL.md", "review"),
            ("repo/skills/review/notes/info.md", "notes"),
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_size(contents.len() as u64);
            header.set_mode(0o644);
            tar.append_data(&mut header, path, contents.as_bytes())?;
        }
        let mut header = tar::Header::new_gnu();
        header.set_size(0);
        header.set_entry_type(tar::EntryType::Symlink);
        tar.append_link(&mut header, "repo/skills/review/link", "../../SKILL.md")?;
        let bytes = tar.into_inner()?.finish()?;
        let mut skills = archive(bytes.as_slice())?;
        assert_eq!(skills["root"].len(), 1);
        assert_eq!(skills["review"].len(), 2);
        assert_eq!(skills["review"]["notes/info.md"], STANDARD.encode("notes"));
        let temp = tempfile::tempdir()?;
        let mut store = Store::default();
        let source = store.library.entry("owner/repo".into()).or_default();
        source.skills = std::mem::take(&mut skills);
        source.apply(temp.path(), "codex", "skill", "review")?;
        store.forget_skill("owner/repo", "review")?;
        assert!(
            temp.path()
                .join(".codex/skills/review/notes/info.md")
                .is_file()
        );
        assert!(store.library["owner/repo"].skills.contains_key("root"));
        Ok(())
    }

    #[test]
    fn restricts_repository_hosts_and_paths() -> Result<()> {
        assert_eq!(
            repository("https://github.com/owner/repo.git")?,
            repository("owner/repo")?
        );
        assert!(
            repository("https://gitlab.com/owner/repo")?
                .1
                .starts_with("https://gitlab.com/")
        );
        for input in [
            "https://example.org/owner/repo",
            "owner/..",
            "owner/repo?ref=main",
            "../repo",
        ] {
            assert!(repository(input).is_err());
        }
        Ok(())
    }
}
