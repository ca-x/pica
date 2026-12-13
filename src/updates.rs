use anyhow::{Result, ensure};
use std::{io::Read, path::Path, time::Duration};

pub fn owner(path: &Path) -> Option<String> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    if let Some(package) = option_env!("PICA_AUR_PACKAGE") {
        return Some(package.into());
    }
    let output = std::process::Command::new("/usr/bin/pacman")
        .arg("-Qqo")
        .arg("--")
        .arg(path)
        .output()
        .ok()?;
    let name = String::from_utf8(output.stdout).ok()?.trim().to_string();
    (output.status.success()
        && !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "-._+".contains(ch)))
    .then_some(name)
}
pub fn newer_version() -> Result<Option<String>> {
    let mut bytes = vec![];
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(12))
        .build()?
        .get("https://github.com/ca-x/pica/releases/latest/download/latest.json")
        .send()?
        .error_for_status()?
        .take(1 << 20)
        .read_to_end(&mut bytes)?;
    check_manifest(&bytes)
}

fn check_manifest(bytes: &[u8]) -> Result<Option<String>> {
    let manifest: serde_json::Value = serde_json::from_slice(bytes)?;
    ensure!(manifest["id"] == "org.czyt.pica", "更新清单不属于 Pica");
    let version = semver::Version::parse(manifest["version"].as_str().unwrap_or_default())?;
    Ok((version > semver::Version::parse(env!("CARGO_PKG_VERSION"))?).then(|| version.to_string()))
}

#[test]
fn update_manifest_requires_pica_and_a_newer_version() {
    assert!(check_manifest(br#"{"id":"other","version":"999.0.0"}"#).is_err());
    assert_eq!(
        check_manifest(br#"{"id":"org.czyt.pica","version":"0.0.1"}"#).unwrap(),
        None
    );
    assert_eq!(
        check_manifest(br#"{"id":"org.czyt.pica","version":"999.0.0"}"#)
            .unwrap()
            .as_deref(),
        Some("999.0.0")
    );
}
