use pica::{Source, Store, plugins};

#[test]
fn batch_deduplicates_shared_directories_and_protects_edits() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mut source = Source::default();
    for id in ["review", "docs"] {
        source
            .skills
            .insert(id.into(), [("SKILL.md".into(), "aGk=".into())].into());
    }
    let mut store = Store::default();
    store.sources.insert("remote".into(), source);
    let batch = pica::SkillBatch {
        targets: ["codex".into(), "goose".into(), "bub".into()].into(),
        skills: [
            ("remote".into(), "docs".into()),
            ("remote".into(), "review".into()),
        ]
        .into(),
    };
    let local = root.join(".codex/skills/docs");
    fs::create_dir_all(&local)?;
    fs::write(local.join("SKILL.md"), "local")?;
    assert_eq!(
        batch.install(root, &store, true)?,
        "Installed 3 · Kept 1 · Failed 0"
    );
    let edited = root.join(".agents/skills/review/SKILL.md");
    fs::write(&edited, "edited")?;
    assert_eq!(
        batch.apply(root, &store, true, true)?,
        "Removed 2 · Kept 2 · Failed 0"
    );
    assert_eq!(fs::read_to_string(edited)?, "edited");
    assert_eq!(fs::read_to_string(local.join("SKILL.md"))?, "local");
    Ok(())
}

#[cfg(unix)]
#[test]
fn links_share_only_the_same_revision_and_preserve_foreign_links() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    pica::Preferences {
        link_skills: true,
        ..Default::default()
    }
    .save(root)?;
    let mut source = Source::default();
    source
        .skills
        .insert("docs".into(), [("SKILL.md".into(), "aGk=".into())].into());
    for agent in ["codex", "claude"] {
        source.apply(root, agent, "skill", "docs")?;
    }
    let codex = root.join(".codex/skills/docs");
    let claude = root.join(".claude/skills/docs");
    assert_eq!(fs::read_link(&codex)?, fs::read_link(&claude)?);
    source
        .skills
        .get_mut("docs")
        .unwrap()
        .insert("SKILL.md".into(), "bmV3".into());
    source.apply(root, "codex", "update-skill", "docs")?;
    assert_eq!(fs::read_to_string(codex.join("SKILL.md"))?, "new");
    assert_eq!(fs::read_to_string(claude.join("SKILL.md"))?, "hi");
    source.apply(root, "codex", "remove-skill", "docs")?;
    assert!(!codex.is_symlink());
    std::os::unix::fs::symlink(&claude, &codex)?;
    assert!(source.apply(root, "codex", "skill", "docs").is_err());
    assert!(source.apply(root, "codex", "remove-skill", "docs").is_err());
    Ok(())
}

#[test]
fn shared_skills_only_update_unmodified_managed_directories() -> anyhow::Result<()> {
    use pica::Assignment;
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mut source = Source::new(
        plugins::pages()?[0],
        "https://example.org",
        "test".into(),
        "",
    )?;
    source.skills.insert(
        "docs".into(),
        [
            ("SKILL.md".into(), "aGk=".into()),
            ("old".into(), "YQ==".into()),
        ]
        .into(),
    );
    source.apply(root, "goose", "skill", "docs")?;
    let path = root.join(".agents/skills/docs");
    assert_eq!(
        source.assignment(root, "bub", "skill", "docs")?,
        Assignment::Assigned
    );
    assert!(source.apply(root, "goose", "skill", "docs").is_err());
    source
        .skills
        .insert("docs".into(), [("SKILL.md".into(), "???".into())].into());
    assert!(source.apply(root, "bub", "update-skill", "docs").is_err());
    assert_eq!(fs::read_to_string(path.join("SKILL.md"))?, "hi");
    source
        .skills
        .insert("docs".into(), [("SKILL.md".into(), "bmV3".into())].into());
    assert_eq!(
        source.assignment(root, "goose", "skill", "docs")?,
        Assignment::UpdateAvailable
    );
    fs::write(path.join(".local"), "keep")?;
    assert_eq!(
        source.assignment(root, "goose", "skill", "docs")?,
        Assignment::Local
    );
    for kind in ["remove-skill", "update-skill"] {
        assert!(source.apply(root, "goose", kind, "docs").is_err());
    }
    fs::remove_file(path.join(".local"))?;
    source.apply(root, "bub", "update-skill", "docs")?;
    assert!(!path.join("old").exists());
    assert_eq!(fs::read_to_string(path.join("SKILL.md"))?, "new");
    let backup = fs::read_dir(root.join(".pica/skill-backups/bub"))?
        .next()
        .unwrap()?
        .path();
    assert_eq!(fs::read_to_string(backup.join("docs/old"))?, "a");
    source.apply(root, "goose", "remove-skill", "docs")?;
    assert!(!path.exists());
    Ok(())
}
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    thread,
};

#[test]
fn sync_then_apply_offline() -> anyhow::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = format!("http://{}/gateway", listener.local_addr()?);
    let server = thread::spawn(move || {
        for round in 0..2 {
            for (path, body) in [
                (
                    "models",
                    r#"{"data":[{"id":"auto/team/model","owned_by":"team"}]}"#,
                ),
                (
                    "magpie/mcp",
                    r#"{"servers":[{"name":"web","path":"/mcp/magpie/web"}],"signedIn":[{"name":"docs","url":"https://other.invalid","path":"/mcp/docs"}]}"#,
                ),
                (
                    "magpie/library",
                    r#"{"texts":{"main":"hello"},"skills":[{"name":"tool","files":{"SKILL.md":"aGk="}}]}"#,
                ),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let headers = BufReader::new(&stream)
                    .lines()
                    .map(Result::unwrap)
                    .take_while(|line| !line.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n");
                assert!(headers.starts_with(&format!("GET /gateway/v1/{path} ")));
                assert!(
                    headers
                        .to_lowercase()
                        .contains("authorization: bearer test")
                );
                if round == 1 && path == "magpie/library" {
                    assert!(headers.to_lowercase().contains("if-none-match: \"one\""));
                    write!(
                        stream,
                        "HTTP/1.1 304 Not Modified\r\nConnection: close\r\n\r\n"
                    )
                    .unwrap();
                } else {
                    write!(stream,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"one\"\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
                }
            }
        }
    });
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let source = Source::new(
        plugins::pages()?[0],
        &format!("{address}/v1"),
        "test".into(),
        "",
    )?;
    Store::change(root, |store| {
        store.sources.insert("home".into(), source);
        store.sync()
    })?;
    Store::change(root, Store::sync)?;
    server.join().unwrap();
    let store = Store::load(root)?;
    let source = &store.sources["home"];
    assert_eq!(source.prompts["main"], "hello");
    assert_eq!(source.models["auto/team/model"], "team");
    assert_eq!(source.mcp["docs"], format!("{address}/mcp/docs"));
    fs::create_dir(root.join(".codex"))?;
    let file = root.join(".codex/config.toml");
    fs::write(&file, "# keep\n[custom]\nx = 5\n")?;
    source.apply(root, "codex", "model", "auto/team/model")?;
    source.apply(root, "codex", "mcp", "docs")?;
    let doc = fs::read_to_string(&file)?;
    assert!(
        doc.contains("# keep")
            && doc.contains("http_headers")
            && doc.contains(&format!("{address}/v1"))
    );
    assert!(file.with_added_extension("pica.bak").exists());
    source.apply(root, "claude", "model", "auto/team/model")?;
    source.apply(root, "claude", "mcp", "web")?;
    assert!(fs::read_to_string(root.join(".claude.json"))?.contains("mcpServers"));
    source.apply(root, "codex", "skill", "tool")?;
    let skill = root.join(".codex/skills/tool/SKILL.md");
    assert_eq!(fs::read_to_string(&skill)?, "hi");
    fs::write(&skill, "local")?;
    assert!(source.apply(root, "codex", "skill", "tool").is_err());
    assert_eq!(fs::read_to_string(skill)?, "local");
    assert!(Store::change(root, Store::sync).is_err());
    assert_eq!(Store::load(root)?.sources["home"].skills.len(), 1);
    Ok(())
}

#[test]
fn offline_source_does_not_block_other_sources() -> anyhow::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = format!("http://{}", listener.local_addr()?);
    let server = thread::spawn(move || {
        for status in ["503 Unavailable", "200 OK"] {
            let (mut stream, _) = listener.accept().unwrap();
            let _headers = BufReader::new(&stream)
                .lines()
                .map(Result::unwrap)
                .take_while(|line| !line.is_empty())
                .collect::<Vec<_>>();
            let body = r#"{"data":[{"id":"new"}]}"#;
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    let temp = tempfile::tempdir()?;
    let page = plugins::pages()?[0];
    let report = Store::change(temp.path(), |store| {
        for name in ["down", "up"] {
            let mut source = Source::new(page, &address, "test".into(), "")?;
            source.skip_library = true;
            source.skip_mcp = true;
            source.models.insert("cached".into(), "vendor".into());
            store.sources.insert(name.into(), source);
        }
        store.sync()
    })?;
    server.join().unwrap();
    let store = Store::load(temp.path())?;
    assert!(report.contains("503"));
    assert!(store.sources["down"].models.contains_key("cached"));
    assert!(store.sources["up"].models.contains_key("new"));
    Ok(())
}

#[test]
fn rejects_unsafe_paths_and_invalid_config() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mut source = Source::default();
    source.skills.insert(
        "bad".into(),
        [
            ("SKILL.md".into(), "".into()),
            ("../escape".into(), "".into()),
        ]
        .into(),
    );
    assert!(source.apply(root, "claude", "skill", "bad").is_err());
    assert!(!root.join(".claude/skills/escape").exists());
    let path = root.join(".claude.json");
    fs::write(&path, "invalid")?;
    source
        .mcp
        .insert("test".into(), "https://example.org".into());
    assert!(source.apply(root, "claude", "mcp", "test").is_err());
    assert_eq!(fs::read_to_string(path)?, "invalid");
    Ok(())
}

#[test]
fn desktop_save_is_local_and_optional_endpoints_are_independent() -> anyhow::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = format!("http://{}", listener.local_addr()?);
    let page = plugins::pages()?[0];
    let mut store = Store::default();
    let input = || plugins::Connection {
        address: address.clone(),
        name: "test".into(),
        key: "secret".into(),
        ..Default::default()
    };
    page.save_local(&mut store, input(), false, true)?;
    listener.set_nonblocking(true)?;
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    listener.set_nonblocking(false)?;
    let server = thread::spawn(move || {
        for _ in 0..4 {
            let (mut stream, _) = listener.accept().unwrap();
            let headers = BufReader::new(&stream)
                .lines()
                .map(Result::unwrap)
                .take_while(|line| !line.is_empty())
                .collect::<Vec<_>>();
            let body = match headers[0].split_whitespace().nth(1).unwrap() {
                "/favicon.ico" => {
                    assert!(!headers.join("").contains("secret"));
                    "\x00\x00\x01\x00"
                }
                "/v1/models" => r#"{"data":[{"id":"demo"}]}"#,
                "/v1/magpie/mcp" => r#"{"servers":[{"name":"web","path":"/mcp/web"}]}"#,
                "/v1/magpie/library" => "{}",
                path => panic!("unexpected request {path}"),
            };
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    let source = store.sources.get_mut("test").unwrap();
    page.initialize(source)?;
    server.join().unwrap();
    assert!(source.models.contains_key("demo"));
    assert!(source.mcp.contains_key("web"));
    assert!(!source.capabilities.unwrap().library);
    assert!(!source.favicon.is_empty());
    page.save_local(&mut store, input(), true, false)?;
    let source = &store.sources["test"];
    assert!(!source.sync_enabled());
    assert!(source.mcp.is_empty());
    assert!(source.models.contains_key("demo"));
    Ok(())
}

#[test]
fn local_skills_require_explicit_management_and_keep_backups() -> anyhow::Result<()> {
    use pica::Assignment;
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let local = root.join(".codex/skills/review");
    let file = local.join("SKILL.md");
    fs::create_dir_all(&local)?;
    fs::write(&file, "original")?;
    let mut source = Source::default();
    source
        .skills
        .insert("review".into(), [("SKILL.md".into(), "aGk=".into())].into());
    let apply = |kind| source.apply(root, "codex", kind, "review");
    let status = || source.assignment(root, "codex", "skill", "review");
    assert!(apply("skill").is_err());
    assert!(apply("remove-skill").is_err());
    apply("adopt-skill")?;
    assert_eq!(fs::read_to_string(&file)?, "original");
    assert_eq!(status()?, Assignment::UpdateAvailable);
    assert!(apply("delete-local-skill").is_err());
    fs::write(&file, "edited")?;
    assert_eq!(status()?, Assignment::Local);
    apply("replace-skill")?;
    assert_eq!(fs::read_to_string(&file)?, "hi");
    assert_eq!(status()?, Assignment::Assigned);
    fs::write(&file, "edited again")?;
    apply("delete-local-skill")?;
    assert_eq!(status()?, Assignment::Available);
    let mut backups = fs::read_dir(root.join(".pica/skill-backups/codex"))?
        .map(|entry| fs::read_to_string(entry?.path().join("review/SKILL.md")))
        .collect::<std::io::Result<Vec<_>>>()?;
    backups.sort();
    assert_eq!(backups, ["edited", "edited again"]);
    #[cfg(unix)]
    {
        let external = root.join("external");
        fs::create_dir(&external)?;
        fs::write(external.join("SKILL.md"), "external")?;
        std::os::unix::fs::symlink(&external, &local)?;
        assert!(apply("adopt-skill").is_err());
        apply("delete-local-skill")?;
        assert_eq!(fs::read_to_string(external.join("SKILL.md"))?, "external");
    }
    Ok(())
}

#[test]
fn agent_inventory_includes_local_only_skills_and_archives_one_copy() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    for dir in [".codex", ".claude"] {
        let path = root.join(dir).join("skills/local");
        fs::create_dir_all(&path)?;
        fs::write(path.join("SKILL.md"), "local")?;
    }
    fs::create_dir_all(root.join(".codex/skills/empty"))?;
    assert_eq!(pica::local(root, "codex")?, ["local"]);
    let store = Store::default();
    store.archive_local_skill(root, "codex", "local")?;
    assert!(pica::local(root, "codex")?.is_empty());
    assert_eq!(pica::local(root, "claude")?, ["local"]);
    let backup = fs::read_dir(root.join(".pica/skill-backups/codex"))?
        .next()
        .unwrap()?
        .path();
    assert_eq!(fs::read_to_string(backup.join("local/SKILL.md"))?, "local");
    Ok(())
}
