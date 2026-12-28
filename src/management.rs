//! Desktop management choices. Kept separate from the shared, copyable CLI preferences.
use crate::{agents, write};
use anyhow::{Result, ensure};
use std::{collections::BTreeSet, fs, io::ErrorKind, path::Path};

const FILE: &str = ".pica/management.json";

/// An absent allowlist includes future agents. Unknown feature IDs survive downgrades.
#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Management {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub managed_agents: Option<BTreeSet<String>>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub disabled_features: BTreeSet<String>,
}

impl Management {
    pub fn manages(&self, id: &str) -> bool {
        self.managed_agents
            .as_ref()
            .is_none_or(|ids| ids.contains(id))
    }

    pub fn enabled(&self, feature: &str) -> bool {
        !self.disabled_features.contains(feature)
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            agents::all()?.iter().any(|agent| self.manages(agent.id)),
            "Keep at least one agent enabled / 请至少启用一个 Agent"
        );
        Ok(())
    }

    pub fn load(root: &Path) -> Result<Self> {
        let data = match fs::read(root.join(FILE)) {
            Ok(data) => data,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(err.into()),
        };
        let scope: Self = serde_json::from_slice(&data)?;
        scope.validate()?;
        Ok(scope)
    }

    pub fn save(&self, root: &Path) -> Result<()> {
        self.validate()?;
        write(&root.join(FILE), &serde_json::to_vec(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_manage_everything_and_preserve_unknown_features() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let mut scope = Management::load(root)?;
        assert!(scope.manages("codex") && scope.enabled("skill"));
        scope.disabled_features.insert("future".into());
        scope.managed_agents = Some(["claude".into()].into());
        scope.save(root)?;
        crate::Preferences::default().save(root)?;
        let loaded = Management::load(root)?;
        assert!(!loaded.manages("codex") && loaded.manages("claude"));
        assert!(!loaded.enabled("future"));
        Ok(())
    }

    #[test]
    fn invalid_settings_do_not_restore_default_access() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        for invalid in ["", "{", r#"{"managedAgents":["unknown"]}"#] {
            write(&root.join(FILE), invalid.as_bytes())?;
            assert!(Management::load(root).is_err());
        }
        Management::default().save(root)?;
        assert_eq!(fs::read_to_string(root.join(FILE))?, "{}");
        Ok(())
    }

    #[test]
    fn cannot_remove_last_known_agent() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        for ids in [BTreeSet::new(), ["unknown".into()].into()] {
            let scope = Management {
                managed_agents: Some(ids),
                ..Management::default()
            };
            assert!(scope.save(root).is_err());
        }
        assert!(Management::load(root)?.manages("codex"));
        Ok(())
    }
}
