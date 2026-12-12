use pica::{Source, Store, plugins};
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
