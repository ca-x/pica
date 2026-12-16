use anyhow::{Context, Result, ensure};
use reqwest::{
    Url,
    blocking::{Client, Response},
    header::{CONTENT_RANGE, RANGE},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

const API: &str = "https://api.github.com/repos/ca-x/pica/releases/latest";
const RELEASES: &str = "https://github.com/ca-x/pica/releases";
const MAX_DOWNLOAD: u64 = 256 << 20;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub automatic: bool,
    pub install: bool,
    pub proxy: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            automatic: true,
            install: false,
            proxy: String::new(),
        }
    }
}

impl Settings {
    pub fn load(root: &Path) -> Result<Self> {
        let bytes = crate::read(&root.join(".pica/updates.json"))?;
        if bytes.is_empty() {
            return Ok(Self::default());
        }
        Ok(serde_json::from_slice(&bytes)?)
    }
    pub fn save(&self, root: &Path) -> Result<()> {
        self.validated_proxy()?;
        crate::write(&root.join(".pica/updates.json"), &serde_json::to_vec(self)?)
    }
    fn client(&self, api: bool) -> Result<Client> {
        let mut builder = Client::builder()
            .https_only(true)
            .user_agent(concat!("Pica/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(if api { 15 } else { 180 }));
        if api {
            builder = builder.redirect(reqwest::redirect::Policy::none());
        }
        if let Some(proxy) = self.validated_proxy()? {
            builder = builder.proxy(proxy);
        }
        Ok(builder.build()?)
    }
    fn validated_proxy(&self) -> Result<Option<reqwest::Proxy>> {
        if !self.proxy.is_empty() {
            let url = Url::parse(&self.proxy)?;
            ensure!(
                matches!(url.scheme(), "http" | "https" | "socks5" | "socks5h")
                    && url.host().is_some()
                    && url.username().is_empty()
                    && url.password().is_none()
                    && matches!(url.path(), "" | "/")
                    && url.query().is_none()
                    && url.fragment().is_none(),
                "Invalid update proxy"
            );
            return Ok(Some(reqwest::Proxy::all(url)?));
        }
        Ok(None)
    }
}

fn command(name: &str) -> Command {
    let mut cmd = Command::new(name);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.stdin(Stdio::null()).stderr(Stdio::null());
    cmd
}

pub fn owner(path: &Path) -> Option<String> {
    if let Some(name) = option_env!("PICA_AUR_PACKAGE") {
        return Some(name.into());
    }
    let display = path.to_string_lossy().replace('\\', "/").to_lowercase();
    for (prefix, manager) in [
        ("/nix/store/", "Nix"),
        ("/cellar/", "Homebrew"),
        ("/caskroom/", "Homebrew"),
        ("/scoop/apps/", "Scoop"),
        ("/chocolatey/lib/", "Chocolatey"),
        ("/winget/packages/", "WinGet"),
        ("/snap/", "Snap"),
        ("/app/bin/", "Flatpak"),
    ] {
        if display.contains(prefix) {
            return Some(manager.into());
        }
    }
    if let Some(dir) = path.parent().and_then(Path::parent)
        && fs::read_to_string(dir.join(".crates.toml"))
            .is_ok_and(|s| s.lines().any(|line| line.starts_with("\"pica ")))
    {
        return Some("cargo".into());
    }
    if cfg!(target_os = "linux") {
        for (exe, args, manager) in [
            ("/usr/bin/pacman", &["-Qqo", "--"][..], "pacman"),
            ("/usr/bin/dpkg-query", &["-S"][..], "dpkg"),
            ("/usr/bin/rpm", &["-qf"][..], "rpm"),
            ("/sbin/apk", &["info", "--who-owns"][..], "apk"),
        ] {
            if let Ok(output) = command(exe).args(args).arg(path).output()
                && output.status.success()
            {
                let name = String::from_utf8_lossy(&output.stdout).trim().to_owned();
                if manager == "pacman" && matches!(name.as_str(), "pica-bin" | "pica-desktop-bin") {
                    return Some(name);
                }
                return Some(manager.into());
            }
        }
    }
    None
}

#[derive(Clone, Copy)]
pub enum Edition {
    Desktop,
    Terminal,
}

impl Edition {
    fn binary(self) -> &'static str {
        match self {
            Self::Desktop => "pica-desktop",
            Self::Terminal => "pica",
        }
    }
    fn asset(self) -> String {
        format!(
            "{}-{}-{}.tar.gz",
            self.binary(),
            std::env::consts::OS,
            std::env::consts::ARCH
        )
    }
}

pub struct Release {
    version: String,
    edition: Edition,
    digest: Option<String>,
}

fn stable(tag: &str) -> Result<Option<String>> {
    let version = semver::Version::parse(tag.strip_prefix('v').unwrap_or(tag))?;
    ensure!(
        version.pre.is_empty() && version.build.is_empty(),
        "Unexpected release tag"
    );
    Ok((version > semver::Version::parse(env!("CARGO_PKG_VERSION"))?).then(|| version.to_string()))
}

fn gh_token() -> Option<String> {
    let output = command("gh")
        .args(["auth", "token", "--hostname", "github.com"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let token = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (!token.is_empty()).then_some(token)
}

fn metadata(response: Response) -> Result<serde_json::Value> {
    ensure!(
        response.status().is_success(),
        "Release metadata unavailable"
    );
    Ok(serde_json::from_reader(response.take(2 << 20))?)
}

pub fn check(settings: &Settings, edition: Edition) -> Result<Option<Release>> {
    let client = settings.client(true)?;
    // Never forward credentials to release downloads, redirect targets or other hosts.
    let mut request = client.get(API);
    if let Some(token) = gh_token() {
        request = request.bearer_auth(token);
    }
    let (version, digest) = match request
        .send()
        .map_err(anyhow::Error::from)
        .and_then(metadata)
    {
        Ok(info) => {
            let version = stable(info["tag_name"].as_str().context("Missing release tag")?)?;
            let asset = edition.asset();
            let digest = info["assets"]
                .as_array()
                .and_then(|assets| assets.iter().find(|item| item["name"] == asset))
                .and_then(|item| item["digest"].as_str())
                .and_then(|s| s.strip_prefix("sha256:"))
                .map(str::to_owned);
            (version, digest)
        }
        Err(_) => {
            let manifest = metadata(
                settings
                    .client(false)?
                    .get(format!("{RELEASES}/latest/download/latest.json"))
                    .timeout(Duration::from_secs(15))
                    .send()?,
            )?;
            ensure!(manifest["id"] == "org.czyt.pica", "Unexpected application");
            (
                stable(manifest["version"].as_str().context("Missing version")?)?,
                None,
            )
        }
    };
    Ok(version.map(|version| Release {
        version,
        edition,
        digest,
    }))
}

/// Starts the installed executable again after an in-place update.
///
/// On Windows the updated build requests administrator rights; a process
/// launched by an older, non-elevated build must go through `ShellExecuteW`
/// (`runas`) or CreateProcess fails with ERROR_ELEVATION_REQUIRED (740).
pub fn restart(exe: &Path) -> Result<()> {
    let mut command = Command::new(exe);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    match command.spawn() {
        Ok(_) => Ok(()),
        #[cfg(windows)]
        Err(err) if err.raw_os_error() == Some(740) => shell_execute_runas(exe),
        Err(err) => Err(err.into()),
    }
}

#[cfg(windows)]
fn shell_execute_runas(exe: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let verb: Vec<u16> = "runas\0".encode_utf16().collect();
    let file: Vec<u16> = exe.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: both UTF-16 buffers are NUL-terminated and outlive the call.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    ensure!(
        result as isize > 32,
        "Could not start the updated program (elevation declined)"
    );
    Ok(())
}

impl Release {
    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn install(self, settings: &Settings) -> Result<()> {
        self.install_before_write(settings, || Ok(()))
    }

    /// Download and verify the update, then call the guard before replacing the executable.
    pub fn install_before_write(
        self,
        settings: &Settings,
        before_write: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let exe = std::env::current_exe()?;
        ensure!(owner(&exe).is_none(), "Managed installation");
        ensure!(stable(&self.version)?.is_some(), "Invalid update");
        let client = settings.client(false)?;
        let base = format!("{RELEASES}/download/v{}", self.version);
        let name = self.edition.asset();
        let expected = if let Some(digest) = self.digest {
            digest
        } else {
            let mut sums = String::new();
            client
                .get(format!("{base}/SHA256SUMS"))
                .send()?
                .error_for_status()?
                .take(1 << 20)
                .read_to_string(&mut sums)?;
            sums.lines()
                .find_map(|line| {
                    let (hash, file) = line.split_once("  ")?;
                    (file == name).then(|| hash.to_owned())
                })
                .context("Missing SHA256")?
        };
        let response = client
            .get(format!("{base}/{name}"))
            .send()?
            .error_for_status()?;
        let temp = tempfile::tempdir()?;
        let file = temp.path().join(format!(
            "{}{}",
            self.edition.binary(),
            std::env::consts::EXE_SUFFIX
        ));
        unpack(response, &expected, &file)?;
        before_write()?;
        self_replace::self_replace(file)?;
        Ok(())
    }
}

fn unpack(input: impl Read, expected: &str, file: &Path) -> Result<()> {
    let mut archive = tempfile::tempfile()?;
    let mut hash = Sha256::new();
    let mut input = input.take(MAX_DOWNLOAD + 1);
    let mut buffer = [0; 65536];
    loop {
        let size = input.read(&mut buffer)?;
        if size == 0 {
            break;
        }
        ensure!(input.limit() > 0, "Update too large");
        archive.write_all(&buffer[..size])?;
        hash.update(&buffer[..size]);
    }
    ensure!(
        format!("{:x}", hash.finalize()) == expected,
        "SHA256 mismatch"
    );
    std::io::Seek::rewind(&mut archive)?;
    let reader = flate2::read::GzDecoder::new(archive).take(512 << 20);
    for entry in tar::Archive::new(reader).entries()? {
        let mut entry = entry?;
        if entry.path()?.as_ref() == Path::new(file.file_name().context("Missing file name")?) {
            ensure!(
                entry.header().entry_type().is_file()
                    && entry.size() > 0
                    && entry.size() <= 512 << 20,
                "Invalid executable"
            );
            let written = std::io::copy(&mut entry, &mut fs::File::create_new(file)?)?;
            ensure!(written == entry.size(), "Incomplete executable");
            return Ok(());
        }
    }
    anyhow::bail!("Missing executable")
}

pub fn download(
    settings: &Settings,
    url: &str,
    from: u64,
    sink: &mut (impl FnMut(u64, &[u8], Option<u64>) -> Result<(), String> + ?Sized),
) -> Result<()> {
    let mut request = settings.client(false)?.get(url);
    if from > 0 {
        request = request.header(RANGE, format!("bytes={from}-"));
    }
    let mut response = request.send()?.error_for_status()?;
    let mut offset = 0;
    if response.status() == reqwest::StatusCode::PARTIAL_CONTENT {
        let range = response
            .headers()
            .get(CONTENT_RANGE)
            .context("Missing range")?
            .to_str()?;
        ensure!(
            range.starts_with(&format!("bytes {from}-")),
            "Invalid range"
        );
        offset = from;
    }
    let total = response
        .content_length()
        .and_then(|len| len.checked_add(offset));
    let mut buffer = [0; 65536];
    loop {
        let n = response.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        sink(offset, &buffer[..n], total).map_err(anyhow::Error::msg)?;
        offset += n as u64;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_policy_and_proxy_roundtrip() -> Result<()> {
        assert!(stable("v0.0.1")?.is_none());
        assert!(stable("v999.0.0")?.is_some());
        assert!(stable("v999.0.0-beta").is_err());
        assert!(stable("v999.0.0/other").is_err());
        assert!(owner(Path::new("/opt/homebrew/Cellar/pica/1/bin/pica")).is_some());
        assert!(owner(Path::new("/nix/store/foo/bin/pica")).is_some());
        let temp = tempfile::tempdir()?;
        let mut settings = Settings::load(temp.path())?;
        assert!(settings.automatic && !settings.install);
        settings.install = true;
        for proxy in [
            "http://127.0.0.1:7890",
            "socks5h://localhost:1080",
            "https://proxy.example",
        ] {
            settings.proxy = proxy.into();
            settings.save(temp.path())?;
            let saved = Settings::load(temp.path())?;
            assert!(saved.install && saved.proxy == proxy);
        }
        for proxy in [
            "file:///tmp/f",
            "https://proxy.example/repo",
            "http://user@localhost:7890",
        ] {
            settings.proxy = proxy.into();
            assert!(settings.save(temp.path()).is_err());
        }
        Ok(())
    }

    #[test]
    fn verify_before_extracting_only_the_expected_program() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut archive = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::fast(),
        ));
        for name in ["LICENSE", "pica"] {
            let mut header = tar::Header::new_gnu();
            header.set_size(4);
            header.set_mode(0o755);
            header.set_cksum();
            archive.append_data(&mut header, name, &b"test"[..])?;
        }
        let bytes = archive.into_inner()?.finish()?;
        let path = temp.path().join("pica");
        assert!(unpack(&bytes[..], "invalid", &path).is_err());
        assert!(!path.exists());
        let hash = format!("{:x}", Sha256::digest(&bytes));
        assert!(unpack(&bytes[..], &hash, &temp.path().join("pica-desktop")).is_err());
        unpack(&bytes[..], &hash, &path)?;
        assert_eq!(fs::read(path)?, b"test");
        assert!(!temp.path().join("LICENSE").exists());
        Ok(())
    }
}
