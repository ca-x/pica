use super::{CATALOG_FILENAME, MODEL_CATALOG_JSON, is_managed_pointer};
use serde_json::Value;
use std::{
    fs,
    io::{Read, Seek},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime},
};
use toml_edit::DocumentMut;

/// Codex's shared app-server keeps the catalog it read at startup. Its PID file
/// is a hint, not proof that the process is alive or that a restart is needed.
#[derive(Debug, PartialEq)]
pub struct StaleCatalog {
    home: PathBuf,
    pid: u32,
    started: SystemTime,
    catalog_updated: SystemTime,
}

#[derive(Debug, PartialEq)]
pub enum RestartError {
    Changed,
    Unavailable,
    Failed,
    Timeout,
}

impl StaleCatalog {
    /// Only inspect local files. In particular, opening settings must not run Codex.
    pub fn detect(root: &Path) -> Option<Self> {
        Self::inspect(root.join(".codex"))
    }

    fn inspect(home: PathBuf) -> Option<Self> {
        let record = home.join("app-server-daemon/daemon.pid");
        let started = record.metadata().ok()?.modified().ok()?;
        let catalog = home.join(CATALOG_FILENAME).metadata().ok()?;
        let catalog_updated = catalog.modified().ok()?;
        if !catalog.is_file() || catalog_updated <= started {
            return None;
        }
        let pid = read_json(&record)?.get("pid")?.as_u64()?.try_into().ok()?;
        let config = fs::read_to_string(home.join("config.toml"))
            .ok()?
            .parse::<DocumentMut>()
            .ok()?;
        let pointer = config.get(MODEL_CATALOG_JSON)?.as_str()?;
        (pid != 0 && is_managed_pointer(pointer, &home)).then_some(Self {
            home,
            pid,
            started,
            catalog_updated,
        })
    }

    /// Call only after explicit user confirmation, off the UI thread. `restart`
    /// can start a stopped daemon, so verify liveness and re-check the instance.
    pub fn restart(self) -> Result<(), RestartError> {
        self.restart_with(run_codex)
    }

    fn restart_with(
        self,
        run: impl Fn(&Path, &str, u64) -> Result<(), RestartError>,
    ) -> Result<(), RestartError> {
        let unchanged = || Self::inspect(self.home.clone()).as_ref() == Some(&self);
        if !unchanged() {
            return Err(RestartError::Changed);
        }
        run(&self.home, "version", 30)?;
        let grace = read_json(&self.home.join("app-server-daemon/settings.json"))
            .and_then(|settings| settings["shutdownGraceSeconds"].as_u64())
            .unwrap_or(60)
            .min(300);
        if !unchanged() {
            return Err(RestartError::Changed);
        }
        run(&self.home, "restart", grace + 75)
    }
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn run_codex(home: &Path, action: &str, seconds: u64) -> Result<(), RestartError> {
    use RestartError::*;
    // A private file avoids blocked pipes and waiting for EOF from a descendant.
    let mut output = tempfile::tempfile().map_err(|_| Unavailable)?;
    let mut command = Command::new("codex");
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x08000000);
    let mut child = command
        .args(["app-server", "daemon", action])
        .env("CODEX_HOME", home)
        .current_dir(home)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(output.try_clone().map_err(|_| Unavailable)?)
        .spawn()
        .map_err(|_| Unavailable)?;
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|_| Failed)? {
            break status;
        }
        if start.elapsed() >= Duration::from_secs(seconds) {
            // Only the CLI command we spawned, never an agent or a PID from disk.
            let _ = child.kill();
            let _ = child.wait();
            return Err(Timeout);
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let mut text = String::new();
    output
        .rewind()
        .and_then(|_| output.take(65536).read_to_string(&mut text))
        .map_err(|_| Failed)?;
    let expected = if action == "version" {
        "running"
    } else {
        "restarted"
    };
    let result = text
        .trim_end()
        .lines()
        .last()
        .and_then(|line| serde_json::from_str::<Value>(line).ok());
    if status.success() && result.is_some_and(|v| v["status"] == expected) {
        Ok(())
    } else if action == "version" {
        Err(Unavailable)
    } else {
        Err(Failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn only_restart_a_live_unchanged_daemon_with_an_older_pica_catalog() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let home = root.path().join(".codex");
        let record = home.join("app-server-daemon/daemon.pid");
        fs::create_dir_all(record.parent().unwrap())?;
        let config = home.join("config.toml");
        let detect = || StaleCatalog::detect(root.path());
        fs::write(home.join(CATALOG_FILENAME), "{}")?;
        fs::write(&config, "model_catalog_json = 'other.json'")?;
        let daemon = |pid| -> std::io::Result<()> {
            fs::write(&record, format!(r#"{{"pid":{pid}}}"#))?;
            fs::File::options()
                .write(true)
                .open(&record)?
                .set_modified(SystemTime::UNIX_EPOCH)
        };
        daemon(1)?;
        assert!(detect().is_none());
        fs::write(
            &config,
            format!("model_catalog_json = '{CATALOG_FILENAME}'"),
        )?;
        let calls = RefCell::new(Vec::new());
        let result = detect().unwrap().restart_with(|dir, action, seconds| {
            assert_eq!(dir, home);
            calls.borrow_mut().push((action.to_owned(), seconds));
            Ok(())
        });
        assert_eq!(result, Ok(()));
        assert_eq!(
            calls.into_inner(),
            [("version".into(), 30), ("restart".into(), 135)]
        );
        let result = detect().unwrap().restart_with(|_, action, _| {
            assert_eq!(action, "version");
            Err(RestartError::Unavailable)
        });
        assert_eq!(result, Err(RestartError::Unavailable));
        let result = detect().unwrap().restart_with(|_, action, _| {
            assert_eq!(action, "version");
            daemon(2).unwrap();
            Ok(())
        });
        assert_eq!(result, Err(RestartError::Changed));
        fs::File::options()
            .write(true)
            .open(&record)?
            .set_modified(SystemTime::now() + Duration::from_secs(1))?;
        assert!(detect().is_none());
        fs::remove_file(record)?;
        assert!(detect().is_none());
        Ok(())
    }
}
