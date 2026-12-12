use anyhow::{Context, Result};
use pica::{Assignment, Source, agents, plugins};
use std::fs;

#[test]
fn role_choices_follow_credentials_and_vscode_keeps_other_models() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mut source = Source::new(
        plugins::pages()?[0],
        "https://example.org",
        "demo".into(),
        "",
    )?;
    source.models.insert("first".into(), "vendor".into());
    source.models.insert("second".into(), "vendor".into());
    for model in ["first", "second", "first"] {
        source.apply(root, "vscode", "model", model)?;
    }
    let file = agents::get("vscode")?.path(root, 0)?;
    let groups: serde_json::Value = serde_json::from_slice(&fs::read(file)?)?;
    assert_eq!(groups[0]["models"].as_array().unwrap().len(), 2);
    let (_, _, content) = source.preview(root, "claude", "model", "first")?;
    let doc = String::from_utf8(content)?;
    let mut store = pica::Store::default();
    store.sources.insert("work".into(), source);
    let claude = agents::get("claude")?;
    assert_eq!(
        claude.role_models(&doc, "sonnet", &store),
        ["first", "second"]
    );
    assert!(
        claude
            .role_models(&doc.replace("demo", "other"), "sonnet", &store)
            .is_empty()
    );
    Ok(())
}

#[test]
fn every_registered_capability_can_write_in_isolation() -> Result<()> {
    let mut source = Source::new(
        plugins::pages()?[0],
        "https://gateway.example.org/prefix",
        "demo-key".into(),
        "",
    )?;
    let model = "auto/team/demo.1";
    source.models.insert(model.into(), "vendor".into());
    source.mcp.insert(
        "docs".into(),
        "https://gateway.example.org/prefix/mcp/docs".into(),
    );
    source
        .prompts
        .insert("style".into(), "Use plain language.".into());
    source
        .skills
        .insert("demo".into(), [("SKILL.md".into(), "aGk=".into())].into());
    let mut ids = std::collections::HashSet::new();
    for agent in agents::all()? {
        assert!(ids.insert(agent.id));
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        if !agent.model.is_empty() {
            let (path, _, updated) = source
                .preview(root, agent.id, "model", model)
                .context(agent.id)?;
            assert!(!path.exists());
            let text = std::str::from_utf8(&updated)?;
            assert!(
                text.contains("https://gateway.example.org/prefix")
                    && (agent.id == "gemini" || text.contains(model))
                    && text.contains("demo-key"),
                "{}",
                agent.id
            );
            source
                .apply(root, agent.id, "model", model)
                .context(agent.id)?;
            for (path, _, after) in source.changes(root, agent.id, "model", model)? {
                assert_eq!(fs::read(path)?, after, "{}", agent.id);
            }
            let (_, _, again) = source.preview(root, agent.id, "model", model)?;
            assert_eq!(std::str::from_utf8(&again)?, text, "{}", agent.id);
        }
        if !agent.mcp.is_empty() {
            assert_eq!(
                source.assignment(root, agent.id, "mcp", "docs")?,
                Assignment::Available
            );
            source
                .apply(root, agent.id, "mcp", "docs")
                .context(agent.id)?;
            assert!(source.apply(root, agent.id, "mcp", "docs").is_err());
            assert_eq!(
                source.assignment(root, agent.id, "mcp", "docs")?,
                Assignment::Assigned
            );
            source
                .apply(root, agent.id, "remove-mcp", "docs")
                .context(agent.id)?;
            assert!(source.apply(root, agent.id, "remove-mcp", "docs").is_err());
        }
        if agent.skills {
            assert_eq!(
                source.assignment(root, agent.id, "skill", "demo")?,
                Assignment::Available
            );
            source.apply(root, agent.id, "skill", "demo")?;
            assert_eq!(
                source.assignment(root, agent.id, "skill", "demo")?,
                Assignment::Local
            );
            assert_eq!(pica::local(root, agent.id)?, ["demo"]);
        }
        if let Some(file) = agent.instructions() {
            let path = root.join(agent.dir).join(file);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(&path, "Local instructions")?;
            source.apply(root, agent.id, "prompt", "style")?;
            source.apply(root, agent.id, "prompt", "style")?;
            assert_eq!(
                fs::read_to_string(path)?,
                "Local instructions\n\nUse plain language.\n"
            );
        }
    }
    Ok(())
}

#[test]
fn multi_file_preview_detects_external_changes_before_writing() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut source = Source::new(
        plugins::pages()?[0],
        "https://gateway.example.org",
        "demo-key".into(),
        "",
    )?;
    source.models.insert("example".into(), "vendor".into());
    let root = temp.path();
    fs::create_dir(root.join(".gemini"))?;
    let env = root.join(".gemini/.env");
    fs::write(&env, "KEEP=1\n")?;
    let files = source.changes(root, "gemini", "model", "example")?;
    assert_eq!(files.len(), 2);
    fs::write(root.join(".gemini/settings.json"), "{}")?;
    assert!(agents::save_all(&files).is_err());
    assert_eq!(fs::read_to_string(&env)?, "KEEP=1\n");
    source.apply(root, "gemini", "model", "example")?;
    assert!(
        fs::read_to_string(env)?
            .contains("KEEP=1\nGOOGLE_GEMINI_BASE_URL='https://gateway.example.org'")
    );
    assert!(fs::read_to_string(root.join(".gemini/settings.json"))?.contains("gemini-api-key"));
    Ok(())
}

#[test]
fn mcp_removal_rejects_modified_entries() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut source = Source::new(
        plugins::pages()?[0],
        "https://example.org",
        "test".into(),
        "",
    )?;
    source
        .mcp
        .insert("docs".into(), "https://example.org/mcp/docs".into());
    for agent in ["codex", "claude", "hermes"] {
        let (path, _, _) = source.preview(temp.path(), agent, "mcp", "docs")?;
        source.apply(temp.path(), agent, "mcp", "docs")?;
        let modified = fs::read_to_string(&path)?.replace("example.org", "local.example.org");
        fs::write(&path, &modified)?;
        assert!(
            source
                .apply(temp.path(), agent, "remove-mcp", "docs")
                .is_err()
        );
        assert_eq!(fs::read_to_string(&path)?, modified);
    }
    Ok(())
}

#[test]
fn local_copy_never_replaces_existing_skills() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let skill = root.join(".codex/skills/demo");
    fs::create_dir_all(skill.join("scripts"))?;
    fs::write(skill.join("SKILL.md"), "demo")?;
    fs::write(skill.join("scripts/example"), "one")?;
    pica::copy_skill(root, "codex", "claude", "demo")?;
    fs::write(skill.join("scripts/example"), "two")?;
    assert!(pica::copy_skill(root, "codex", "claude", "demo").is_err());
    assert_eq!(
        fs::read_to_string(root.join(".claude/skills/demo/scripts/example"))?,
        "one"
    );
    assert!(!root.join(".pica/state.json").exists());
    Ok(())
}

#[test]
fn options_validate_and_preserve_unrelated_fields() -> Result<()> {
    let codex = agents::get("codex")?;
    let doc = codex.set_option("# keep\nmodel='original'\n", "context", "128000")?;
    assert_eq!(
        codex.option_value(&doc, "context")?.as_deref(),
        Some("128000")
    );
    assert!(doc.contains("# keep") && doc.contains("model_context_window = 128000"));
    assert!(codex.set_option(&doc, "compact", "150000").is_err());
    assert!(codex.set_option(&doc, "effort", "unknown").is_err());
    let claude = agents::get("claude")?;
    let doc = claude.set_option(r#"{"env":{"LOCAL":"keep"}}"#, "subagent", "vendor/mini")?;
    assert!(doc.contains("CLAUDE_CODE_SUBAGENT_MODEL"));
    let cleared = claude.set_option(&doc, "subagent", "")?;
    assert_eq!(
        claude.option_value(&doc, "subagent")?.as_deref(),
        Some("vendor/mini")
    );
    assert_eq!(claude.option_value(&cleared, "subagent")?, None);
    assert!(cleared.contains("keep") && !cleared.contains("SUBAGENT"));
    Ok(())
}
