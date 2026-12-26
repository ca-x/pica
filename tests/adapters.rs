use anyhow::{Context, Result};
use pica::{Assignment, Source, agents, plugins};
use std::fs;

#[test]
fn upstream_inventory_and_direct_profiles() -> Result<()> {
    let inventory = "claude cc-haha claude-desktop claude-science codex gemini agy dim antigravity opencode openchamber mimocode deveco pi stepcode mothx penguin aside omo prime-agent mu feynman goose cursor cursor-local zed vscode vscode-insiders vscodium zoo-code copilot-jetbrains air air-ide copilot copilot-app crush dsh ds-bot reasonix commandcode fx omp devin hermes morph kimi qwen muse oi empryo nanobot miniq paimon ante astrbot qwenpaw openclaw jcode vibe bub minimax-code droid cline qoder qoder-cn grok kigi grok-app zcode workbuddy workbuddy-ai codebuddy pencil infinitary paseo openpencil openbot craft-agents obsidian tuanjie-cowork newmax popagent pi-desktop liveagent raycast tinycast wox juggler nextai-translator kirocrew t3code orca openmausbot avibe kun nowledge-mem hanako atomcode open-code-review snow alma shelley cindy aionui cherrystudio lody";
    let mut unique = std::collections::HashSet::new();
    for name in inventory.split_whitespace() {
        assert!(unique.insert(agents::get(name).context(name)?.id));
    }
    assert_eq!(unique.len(), 106);
    let plugins = "claude claude-desktop codex gemini grokbuild opencode openclaw hermes pi mcode kimi dsh agy omp copilot workbuddy codebuddy zcode qoder";
    let mut source = Source::new(
        plugins::pages()?[0],
        "https://example.org/path",
        "test-key".into(),
        "",
    )?;
    source.models.insert("test-model".into(), "custom".into());
    for name in plugins.split_whitespace() {
        let temp = tempfile::tempdir()?;
        let changes = source
            .changes(temp.path(), name, "model", "test-model")
            .context(name)?;
        assert!(
            changes
                .iter()
                .all(|(path, _, _)| path.starts_with(temp.path()) && !path.exists())
        );
        agents::save_all(&changes)?;
        if name == "dsh" {
            let home = temp.path().join(".dsh");
            assert!(home.join("profiles/desktop/cordis.patch.yml").exists());
            assert!(!home.join("profiles/headless").exists());
            assert!(
                !fs::read_to_string(home.join("profiles/web/cordis.patch.yml"))?
                    .contains("test-key")
            );
            assert!(
                fs::read_to_string(home.join(".credentials.yaml"))?
                    .contains("PICA_DSH_KEY: test-key")
            );
        } else if name == "claude-desktop" {
            let meta: serde_json::Value = serde_json::from_slice(&fs::read(&changes[1].0)?)?;
            assert_eq!(
                changes[0].0.file_stem().unwrap().to_str(),
                meta["appliedId"].as_str()
            );
            assert_eq!(meta["entries"][0]["id"], meta["appliedId"]);
        }
    }
    Ok(())
}

#[test]
fn protocol_switches_keep_unrelated_settings_and_remove_stale_keys() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let pages = plugins::pages()?;
    let provider = |kind: &str, url: &str, model: &str| {
        Source::new(
            *pages.iter().find(|page| page.id == kind).unwrap(),
            url,
            format!("{kind}-secret"),
            model,
        )
    };
    let google = provider(
        "gemini",
        "https://generativelanguage.googleapis.com/v1beta",
        "models/flash",
    )?;
    let chat = provider("chat", "https://example.org/api/v1", "chat-model")?;
    let responses = provider("openai", "https://example.org/api/v1", "new-model")?;
    let messages = provider("anthropic", "https://example.org/claude", "sonnet")?;
    let doc = |agent| -> Result<serde_json::Value> {
        Ok(serde_json::from_slice(&fs::read(
            agents::get(agent)?.path(root, 0)?,
        )?)?)
    };
    google.apply(root, "agy", "model", "flash")?;
    assert_eq!(doc("agy")?["gateway"]["apiKey"], "");
    assert_eq!(
        doc("agy")?["gateway"]["customHeaders"]["x-goog-api-key"],
        "gemini-secret"
    );
    chat.apply(root, "agy", "model", "chat-model")?;
    assert_eq!(doc("agy")?["gateway"]["url"], "https://example.org/api");
    assert!(!doc("agy")?.to_string().contains("gemini-secret"));
    responses.apply(root, "copilot", "model", "new-model")?;
    assert_eq!(doc("copilot")?["providers"][0]["wireApi"], "responses");
    messages.apply(root, "copilot", "model", "sonnet")?;
    let copilot = doc("copilot")?;
    assert_eq!(copilot["providers"][0]["type"], "anthropic");
    assert!(copilot["providers"][0].get("wireApi").is_none());
    assert!(!copilot.to_string().contains("new-model"));
    assert!(chat.changes(root, "codex", "model", "chat-model").is_err());
    for (source, model, api) in [
        (&google, "flash", "google-generative-ai"),
        (&responses, "new-model", "openai-responses"),
        (&messages, "sonnet", "anthropic-messages"),
    ] {
        source.apply(root, "pi", "model", model)?;
        assert_eq!(doc("pi")?["providers"]["pica"]["api"], api);
    }
    Ok(())
}

#[test]
fn companion_options_round_trip() -> Result<()> {
    for (agent, original, option, value) in [
        (
            "kimi",
            "[models.worker]\nmodel='keep'\n[thinking]\nenabled=false\n",
            "subagent",
            "worker",
        ),
        (
            "cline",
            r#"{"lastUsedProvider":"keep","providers":{"keep":{"settings":{}}}}"#,
            "effort",
            "none",
        ),
        ("snow", r#"{"keep":true}"#, "effort", "high"),
        ("omp", "keep: true", "advisor_review", "off"),
        ("omp", "keep: true", "advisor_wait", "3"),
        ("hermes", "keep: true", "vision", "image-model"),
        ("codex", "# keep\n", "review_model", "review"),
    ] {
        let plugin = agents::get(agent)?;
        let updated = plugin.set_option(original, option, value)?;
        assert_eq!(
            plugin.option_value(&updated, option)?.as_deref(),
            Some(value),
            "{agent}"
        );
        let removed = plugin.set_option(&updated, option, "")?;
        assert_eq!(plugin.option_value(&removed, option)?, None);
        assert!(removed.contains("keep"));
    }
    assert!(
        agents::get("kimi")?
            .set_option("", "subagent", "unknown")
            .is_err()
    );
    Ok(())
}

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
    for name in [
        "claude", "codex", "opencode", "gemini", "pi", "copilot", "omp",
    ] {
        let agent = agents::get(name)?;
        store.sources["work"].apply(root, name, "model", "second")?;
        let (provider, model) = agent.configured_model(root, &store).context(name)?;
        assert_eq!(model, "second", "{name}");
        if matches!(name, "claude" | "codex" | "opencode") {
            assert_eq!(provider.as_deref(), Some("work"));
            let mut changed = pica::Store::default();
            changed.sources.insert(
                "work".into(),
                Source::new(
                    plugins::pages()?[0],
                    "https://example.org",
                    "other".into(),
                    "",
                )?,
            );
            assert_eq!(agent.configured_model(root, &changed).unwrap().0, None);
        }
    }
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
fn every_form_field_can_be_saved_and_reset() -> Result<()> {
    let mut source = Source::new(
        plugins::pages()?[0],
        "https://example.org",
        "demo-key".into(),
        "",
    )?;
    source.models.insert("test-model".into(), "vendor".into());
    source.models.insert("other-model".into(), "vendor".into());
    for agent in agents::all()?
        .iter()
        .filter(|agent| !agent.options().is_empty())
    {
        let temp = tempfile::tempdir()?;
        let path = agent.path(temp.path(), agent.option_file())?;
        let mut initial = if !agent.model.is_empty() {
            source.apply(temp.path(), agent.id, "model", "test-model")?;
            fs::read_to_string(&path)?
        } else if agent.id == "commandcode" {
            r#"{"model":"test-model"}"#.to_owned()
        } else {
            String::new()
        };
        if agent.id == "kimi" {
            initial = agent.set_option(&initial, "subagent", "pica/test-model")?;
        }
        for field in agent.options() {
            let label = format!("{} / {}", agent.id, field.id);
            let fallback = match field.id {
                "context" | "compact" => "10000",
                _ if field.numeric() => "4",
                "subagent" if agent.id == "kimi" => "pica/test-model",
                _ => "test-model",
            };
            let values = if field.choices.is_empty() {
                std::slice::from_ref(&fallback)
            } else {
                field.choices
            };
            let mut content = initial.clone();
            for &value in values {
                content = agent
                    .set_option(&content, field.id, value)
                    .context(label.clone())?;
                assert_eq!(
                    agent.option_value(&content, field.id)?.as_deref(),
                    Some(value),
                    "{label}"
                );
                let reset = agent
                    .set_option(&content, field.id, "")
                    .context(label.clone())?;
                assert_eq!(agent.option_value(&reset, field.id)?, None, "{label}");
            }
            if !agent.model.is_empty() {
                // Exercise both quick settings and the multi-file form. Per-model
                // preferences must still be present when we switch back.
                fs::write(&path, &initial)?;
                agent
                    .save_option(temp.path(), field.id, values.last().unwrap())
                    .context(label.clone())?;
                source
                    .apply(temp.path(), agent.id, "model", "other-model")
                    .context(label.clone())?;
                let files = source
                    .model_changes(
                        temp.path(),
                        agent.id,
                        "test-model",
                        Some(&|text| Ok(text.to_owned())),
                    )
                    .context(label.clone())?;
                assert_eq!(files[0].0, path, "{label}");
                assert_eq!(
                    agent.option_value(std::str::from_utf8(&files[0].2)?, field.id)?,
                    agent.option_value(&content, field.id)?,
                    "{label}"
                );
                fs::write(&path, &initial)?;
            }
        }
    }
    Ok(())
}

#[test]
fn every_model_action_matches_the_written_configuration() -> Result<()> {
    use agents::ModelAction;
    let mut store = pica::Store::default();
    let mut source = Source::new(
        plugins::pages()?[0],
        "https://example.org",
        "first-key".into(),
        "",
    )?;
    let models = ["auto/first.1", "auto/second.2"];
    for id in models {
        source.models.insert(id.into(), "vendor".into());
    }
    store.sources.insert("work".into(), source);
    let mut alternate = Source::new(
        plugins::pages()?[0],
        "https://example.org",
        "different-key".into(),
        "",
    )?;
    alternate.models.clone_from(&store.sources["work"].models);
    store.sources.insert("alternate".into(), alternate);
    for agent in agents::all()? {
        let temp = tempfile::tempdir()?;
        assert_eq!(agent.configured_model(temp.path(), &store), None);
        let action = agent.model_action();
        if !agent.options().is_empty() {
            agent
                .path(temp.path(), agent.option_file())
                .context(agent.id)?;
        }
        assert_eq!(action == ModelAction::Manual, agent.model.is_empty());
        if action == ModelAction::Manual {
            continue;
        }
        for model in models {
            if !agent.options().is_empty() {
                let options = agent.path(temp.path(), agent.option_file())?;
                assert!(
                    store.sources["work"]
                        .changes(temp.path(), agent.id, "model", model)?
                        .iter()
                        .any(|file| file.0 == options),
                    "{}",
                    agent.id
                );
            }
            store.sources["work"]
                .apply(temp.path(), agent.id, "model", model)
                .context(agent.id)?;
            if agent.id == "claude" {
                let path = agent.path(temp.path(), 0)?;
                let settings: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
                fs::write(path, serde_json::to_vec(&settings)?)?;
            }
            let expected = (action == ModelAction::Switch)
                .then(|| (Some("work".to_owned()), model.to_owned()));
            assert_eq!(
                agent.configured_model(temp.path(), &store),
                expected,
                "{}",
                agent.id
            );
        }
    }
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
                    && text.contains(model)
                    && source
                        .changes(root, agent.id, "model", model)?
                        .iter()
                        .any(|(_, _, bytes)| String::from_utf8_lossy(bytes).contains("demo-key")),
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
                Assignment::Assigned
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
fn json_form_preserves_native_types_and_sibling_settings() -> Result<()> {
    let gemini = agents::get("gemini")?;
    let existing = r#"{"model":{"name":"keep"},"general":{"checkpointing":{"enabled":true}}}"#;
    let changed = gemini.set_option(existing, "checkpoints", "off")?;
    let changed = gemini.set_option(&changed, "session_turns", "-1")?;
    let doc: serde_json::Value = serde_json::from_str(&changed)?;
    assert_eq!(doc["general"]["checkpointing"]["enabled"], false);
    assert_eq!(doc["model"]["name"], "keep");
    assert_eq!(doc["model"]["maxSessionTurns"], -1);
    let claw = agents::get("openclaw")?;
    for invalid in ["0", "-1", "2.5", "many"] {
        assert!(claw.set_option("", "concurrency", invalid).is_err());
    }
    let changed = claw.set_option("", "concurrency", "3")?;
    let doc: serde_json::Value = serde_json::from_str(&changed)?;
    assert_eq!(doc["agents"]["defaults"]["maxConcurrent"], 3);
    let claude = agents::get("claude")?;
    let content = claude.set_option("", "context", "32000")?;
    let content = claude.set_option(&content, "compact", "22000")?;
    let content = claude.set_option(&content, "ultracode", "off")?;
    let doc: serde_json::Value = serde_json::from_str(&content)?;
    assert_eq!(doc["env"]["CLAUDE_CODE_MAX_CONTEXT_TOKENS"], "32000");
    assert_eq!(doc["env"]["CLAUDE_CODE_AUTO_COMPACT_WINDOW"], "22000");
    assert_eq!(doc["ultracode"], false);
    for (id, text) in [
        (
            "cline",
            r#"{"lastUsedProvider":"p","providers":{"p":{"settings":{"reasoning":{"budget":4096}}}}}"#,
        ),
        ("snow", r#"{"snowcfg":{"chatThinking":{"budget":4096}}}"#),
    ] {
        let agent = agents::get(id)?;
        let changed = agent.set_option(text, "effort", "high")?;
        let reset = agent.set_option(&changed, "effort", "")?;
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&reset)?,
            serde_json::from_str::<serde_json::Value>(text)?
        );
    }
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

#[test]
fn codex_generates_a_model_catalog_for_its_own_selector() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mut source = Source::new(
        plugins::pages()?[0],
        "https://example.org",
        "demo-key".into(),
        "",
    )?;
    for model in ["vendor/first", "vendor/second"] {
        source.models.insert(model.into(), "vendor".into());
    }
    source
        .labels
        .insert("vendor/first".into(), "First Model".into());
    source.labels.insert("vendor/second".into(), "  ".into());
    for invalid in ["", "  ", "bad\nentry"] {
        source.models.insert(invalid.into(), "vendor".into());
        assert!(source.changes(root, "codex", "model", invalid).is_err());
    }
    let changes = source.changes(root, "codex", "model", "vendor/first")?;
    assert_eq!(changes.len(), 2, "config.toml 和模型目录");
    let catalog_path = root.join(".codex").join("pica-model-catalog.json");
    assert_eq!(changes[1].0, catalog_path);
    let config: toml_edit::DocumentMut = std::str::from_utf8(&changes[0].2)?.parse()?;
    let pointer = catalog_path.to_string_lossy().into_owned();
    assert_eq!(
        config["model_catalog_json"].as_str(),
        Some(pointer.as_str())
    );
    agents::save_all(&changes)?;

    let catalog: serde_json::Value = serde_json::from_slice(&fs::read(&catalog_path)?)?;
    let models = catalog["models"].as_array().context("models 不是数组")?;
    assert_eq!(models.len(), 2);
    assert_eq!(models[1]["slug"], "vendor/second");
    assert_eq!(models[1]["display_name"], "vendor/second");
    assert_eq!(models[1]["visibility"], "list");
    assert_eq!(
        models[1]["priority"],
        models[0]["priority"].as_u64().unwrap() + 1
    );
    assert!(!catalog.to_string().contains("demo-key"));
    let entry = &models[0];
    assert_eq!(entry["slug"], "vendor/first");
    assert_eq!(entry["display_name"], "First Model");
    for key in [
        "base_instructions",
        "default_reasoning_level",
        "supported_reasoning_levels",
        "shell_type",
        "visibility",
        "supported_in_api",
        "priority",
        "supports_reasoning_summaries",
        "supports_parallel_tool_calls",
        "context_window",
        "max_context_window",
        "truncation_policy",
        "input_modalities",
        "supports_search_tool",
    ] {
        assert!(!entry[key].is_null(), "缺少目录字段 {key}");
    }
    assert!(
        entry["supported_reasoning_levels"]
            .as_array()
            .context("推理档位不是数组")?
            .iter()
            .any(|level| level["effort"] == "ultra")
    );
    assert_eq!(entry["default_reasoning_level"], "high");

    let repeated = source.changes(root, "codex", "model", "vendor/first")?;
    assert!(
        repeated
            .iter()
            .all(|(path, before, after)| path == &catalog_path || before == after)
    );
    assert!(!repeated.iter().any(|(path, _, _)| path == &catalog_path));

    source.apply(root, "codex", "model", "vendor/second")?;
    let catalog: serde_json::Value = serde_json::from_slice(&fs::read(&catalog_path)?)?;
    assert_eq!(catalog["models"][0]["slug"], "vendor/second");
    assert_eq!(catalog["models"][1]["slug"], "vendor/first");
    let path = &changes[0].0;
    let mut config: toml_edit::DocumentMut = fs::read_to_string(path)?.parse()?;
    assert_eq!(config["model"].as_str(), Some("vendor/second"));
    // A switch inside Codex changes config.toml but does not reorder Pica's file.
    config["model"] = toml_edit::value("vendor/first");
    fs::write(path, config.to_string())?;
    let mut store = pica::Store::default();
    store.sources.insert("work".into(), source);
    assert_eq!(
        agents::get("codex")?.configured_model(root, &store),
        Some((Some("work".into()), "vendor/first".into()))
    );
    let source = store.sources.get_mut("work").unwrap();
    source.models.remove("vendor/second");
    source.apply(root, "codex", "model", "vendor/first")?;
    let catalog: serde_json::Value = serde_json::from_slice(&fs::read(&catalog_path)?)?;
    assert_eq!(catalog["models"].as_array().unwrap().len(), 1);
    Ok(())
}

#[test]
fn codex_form_snapshots_the_catalog_and_uses_final_options() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mut source = Source::new(
        plugins::pages()?[0],
        "https://example.org",
        "key".into(),
        "",
    )?;
    for id in ["first", "second"] {
        source.models.insert(id.into(), "vendor".into());
    }
    source.apply(root, "codex", "model", "first")?;
    let snapshot = source.model_changes(root, "codex", "first", Some(&|text| Ok(text.into())))?;
    assert_eq!(snapshot[1].1, snapshot[1].2);
    let edit = |text: &str| agents::get("codex")?.set_option(text, "context", "23456");
    let changes = source.model_changes(root, "codex", "second", Some(&edit))?;
    assert_eq!(changes[1].0, snapshot[1].0);
    assert_eq!(changes[1].1, snapshot[1].1);
    let catalog: serde_json::Value = serde_json::from_slice(&changes[1].2)?;
    assert_eq!(catalog["models"][0]["slug"], "second");
    assert_eq!(catalog["models"][0]["context_window"], 23456);
    assert_eq!(catalog["models"][1]["context_window"], 23456);
    fs::write(&changes[1].0, b"{}")?;
    assert!(agents::save_all(&changes).is_err());
    assert_eq!(fs::read(&changes[0].0)?, changes[0].1);
    Ok(())
}

#[test]
fn codex_keeps_user_model_catalog_and_undoes_generated_files() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let config_path = root.join(".codex").join("config.toml");
    fs::create_dir_all(root.join(".codex"))?;
    fs::write(&config_path, "model_catalog_json = '/custom/models.json'\n")?;
    let mut source = Source::new(
        plugins::pages()?[0],
        "https://example.org",
        "demo-key".into(),
        "",
    )?;
    source.models.insert("vendor/model".into(), "vendor".into());
    let changes = source.changes(root, "codex", "model", "vendor/model")?;
    assert_eq!(changes.len(), 1, "不应生成 Pica 目录");
    agents::save_all(&changes)?;
    let config: toml_edit::DocumentMut = fs::read_to_string(&config_path)?.parse()?;
    assert_eq!(
        config["model_catalog_json"].as_str(),
        Some("/custom/models.json")
    );
    assert!(!root.join(".codex").join("pica-model-catalog.json").exists());

    fs::write(
        &config_path,
        "model_catalog_json = '/custom/pica-model-catalog.json'\n",
    )?;
    source.apply(root, "codex", "model", "vendor/model")?;
    let config: toml_edit::DocumentMut = fs::read_to_string(&config_path)?.parse()?;
    assert_eq!(
        config["model_catalog_json"].as_str(),
        Some("/custom/pica-model-catalog.json")
    );
    assert!(!root.join(".codex").join("pica-model-catalog.json").exists());

    let clean = tempfile::tempdir()?;
    let root = clean.path();
    let files = source.changes(root, "codex", "model", "vendor/model")?;
    let undo = agents::ModelUndo::save(files)?;
    let catalog = root.join(".codex").join("pica-model-catalog.json");
    assert!(catalog.exists());
    undo.restore()?;
    assert!(!catalog.exists());
    assert!(!root.join(".codex/config.toml").exists());
    Ok(())
}

#[test]
fn reasoning_options_follow_agent_support() -> Result<()> {
    let codex = agents::get("codex")?;
    for option in ["effort", "subagent_effort"] {
        let updated = codex.set_option("", option, "ultra")?;
        assert_eq!(
            codex.option_value(&updated, option)?.as_deref(),
            Some("ultra")
        );
    }
    let copilot = agents::get("copilot")?;
    assert!(copilot.options().iter().all(|field| field.id != "effort"));
    assert!(copilot.set_option("", "effort", "high").is_err());
    Ok(())
}

#[test]
fn grok_model_entry_includes_context_window() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mut source = Source::new(
        plugins::pages()?[0],
        "https://example.org",
        "demo-key".into(),
        "",
    )?;
    source.models.insert("vendor/model".into(), "vendor".into());
    source.apply(root, "grokbuild", "model", "vendor/model")?;
    let config = fs::read_to_string(agents::get("grokbuild")?.path(root, 0)?)?;
    let doc: toml_edit::DocumentMut = config.parse()?;
    let default = doc["models"]["default"].as_str().context("缺少默认模型")?;
    assert_eq!(
        doc["model"][default]["context_window"].as_integer(),
        Some(128000)
    );
    Ok(())
}

#[test]
fn switching_sources_clears_stale_pica_models() -> Result<()> {
    let pages = plugins::pages()?;
    let source = |url: &str| -> Result<Source> {
        let mut source = Source::new(pages[0], url, "pica-key".into(), "")?;
        for model in ["old-model", "new-model"] {
            source.models.insert(model.into(), "vendor".into());
        }
        Ok(source)
    };
    let first = source("https://first.example.org")?;
    let second = source("https://second.example.org")?;
    for agent in [
        "zcode",
        "mcode",
        "tuanjie-cowork",
        "workbuddy",
        "droid",
        "copilot-jetbrains",
    ] {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        first
            .apply(root, agent, "model", "old-model")
            .with_context(|| agent.to_owned())?;
        second
            .apply(root, agent, "model", "new-model")
            .with_context(|| agent.to_owned())?;
        let content = fs::read_to_string(agents::get(agent)?.path(root, 0)?)?;
        assert!(content.contains("new-model"), "{agent}: {content}");
        assert!(!content.contains("old-model"), "{agent}: {content}");
    }
    Ok(())
}

#[test]
fn same_source_models_accumulate_while_user_entries_survive() -> Result<()> {
    let pages = plugins::pages()?;
    let mut source = Source::new(pages[0], "https://same.example.org", "pica-key".into(), "")?;
    for model in ["first", "second"] {
        source.models.insert(model.into(), "vendor".into());
    }
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    for agent in ["mcode", "workbuddy", "droid", "copilot-jetbrains", "zcode"] {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        source.apply(root, agent, "model", "first")?;
        source.apply(root, agent, "model", "second")?;
        let content = fs::read_to_string(agents::get(agent)?.path(root, 0)?)?;
        assert!(
            content.contains("first") && content.contains("second"),
            "{agent}: {content}"
        );
    }

    let zcode = agents::get("zcode")?;
    let path = zcode.path(root, 0)?;
    fs::create_dir_all(path.parent().context("配置目录")?)?;
    fs::write(
        &path,
        r#"{"schemaVersion":1,"config":{"providerConfigRules":{"providerRules":[{"providerId":"other","providerName":"Other","enabled":true,"config":{"personalModelIds":["keep-model"],"modelOrder":["keep-model"]}}]},"modelConfigRules":{"providerModelRules":[{"providerId":"other","modelId":"keep-model"}],"manualProviderModelRules":[]}}}"#,
    )?;
    source.apply(root, "zcode", "model", "second")?;
    let doc: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
    let rules = &doc["config"]["modelConfigRules"]["providerModelRules"];
    assert!(
        rules
            .as_array()
            .context("规则不是数组")?
            .iter()
            .any(|rule| rule["providerId"] == "other" && rule["modelId"] == "keep-model")
    );
    assert!(
        doc["config"]["providerConfigRules"]["providerRules"][0]["config"]["personalModelIds"]
            .as_array()
            .context("模型列表不是数组")?
            .iter()
            .any(|model| model == "keep-model")
    );
    Ok(())
}

#[test]
fn picker_catalogs_follow_the_source_not_the_last_selection() -> Result<()> {
    use serde_json::Value;
    let mut source = Source::new(
        plugins::pages()?[0],
        "https://example.org",
        "key".into(),
        "",
    )?;
    for slug in ["vendor/one", "vendor/two"] {
        source.models.insert(slug.into(), "Vendor".into());
    }
    source.labels.insert("vendor/one".into(), "One".into());
    let mut replacement = source.clone();
    replacement.models.remove("vendor/one");
    for agent in agents::all()? {
        if agent.model_action() != agents::ModelAction::Switch {
            continue;
        }
        let (file, pointer, key) = match agent.model {
            "opencode" => (0, "/provider/pica/models", ""),
            "openclaw" => (0, "/models/providers/pica/models", "id"),
            "pi" | "omp" | "mothx" | "crush" | "qwen" => (0, "/providers/pica/models", "id"),
            "hermes" => (0, "/providers/pica/models", ""),
            "qoder" => (0, "/providers/pica/models", "model"),
            "copilot" => (0, "/models", "id"),
            "agy" => (0, "/models/list", "modelId"),
            "cline" => (2, "/providers/openai-compatible/models", ""),
            "dsh" => (0, "/0/config/providers/pica/models", "id"),
            _ => continue,
        };
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        for (provider, selected, count) in [
            (&source, "vendor/two", 2),
            (&source, "vendor/one", 2),
            (&replacement, "vendor/two", 1),
        ] {
            // Cline shares a namespace with manually configured models; it only upserts.
            if agent.model == "cline" && count == 1 {
                continue;
            }
            provider
                .apply(root, agent.id, "model", selected)
                .context(agent.id)?;
            let doc: Value = serde_yaml::from_slice(&fs::read(agent.path(root, file)?)?)?;
            let models = doc.pointer(pointer).context(agent.id)?;
            let ids: Vec<_> = if key.is_empty() {
                models
                    .as_object()
                    .context(agent.id)?
                    .keys()
                    .map(String::as_str)
                    .collect()
            } else {
                models
                    .as_array()
                    .context(agent.id)?
                    .iter()
                    .filter_map(|entry| entry[key].as_str())
                    .collect()
            };
            assert_eq!(ids.len(), count, "{}", agent.id);
            assert!(
                ids.contains(&selected) && ids.contains(&"vendor/two"),
                "{}",
                agent.id
            );
            if count == 2 {
                assert!(ids.contains(&"vendor/one"), "{}", agent.id);
                if agent.model != "hermes" {
                    assert!(models.to_string().contains("One"), "{}", agent.id);
                }
            }
        }
    }
    Ok(())
}

#[test]
fn catalog_sync_preserves_local_tuning_and_restricted_pickers() -> Result<()> {
    use serde_json::{Value, json};
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mut source = Source::new(
        plugins::pages()?[0],
        "https://example.org",
        "key".into(),
        "",
    )?;
    for id in ["alpha", "beta"] {
        source.models.insert(id.into(), "vendor".into());
    }
    let put = |agent: &str, index, value: Value| -> Result<_> {
        let path = agents::get(agent)?.path(root, index)?;
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, serde_json::to_vec(&value)?)?;
        Ok(path)
    };
    let read =
        |path: &std::path::Path| -> Result<Value> { Ok(serde_json::from_slice(&fs::read(path)?)?) };
    let pi = put(
        "pi",
        0,
        json!({"providers":{"local":{"key":"keep"},"pica":{"baseUrl":"https://example.org/v1", "api":"openai-completions","models":[{"id":"alpha","name":"My Alpha","contextWindow":1024}]}}}),
    )?;
    let settings = put("pi", 2, json!({"enabledModels":["local/model"]}))?;
    source.apply(root, "pi", "model", "beta")?;
    assert_eq!(read(&pi)?["providers"]["local"]["key"], "keep");
    assert_eq!(
        read(&pi)?["providers"]["pica"]["models"][0],
        json!({"id":"alpha","name":"My Alpha","contextWindow":1024})
    );
    assert_eq!(
        read(&settings)?["enabledModels"],
        json!(["local/model", "pica/beta"])
    );
    let claw = put("openclaw", 0, json!({"agents":{"defaults":{"models":{}}}}))?;
    source.apply(root, "openclaw", "model", "beta")?;
    assert_eq!(read(&claw)?["agents"]["defaults"]["models"], json!({}));
    put(
        "openclaw",
        0,
        json!({"agents":{"defaults":{"models":{"local/x":{"alias":"X"}}}}}),
    )?;
    source.apply(root, "openclaw", "model", "beta")?;
    assert_eq!(
        read(&claw)?["agents"]["defaults"]["models"],
        json!({"local/x":{"alias":"X"},"pica/beta":{}})
    );
    let code = put(
        "opencode",
        0,
        json!({"provider":{"local":{"name":"keep"},"pica":{"npm":"@ai-sdk/openai","options":{"baseURL":"https://example.org/v1"},"models":{"alpha":{"name":"Custom","limit":{"context":23456}}}}}}),
    )?;
    source.apply(root, "opencode", "model", "beta")?;
    let doc = read(&code)?;
    assert_eq!(doc["provider"]["local"]["name"], "keep");
    assert_eq!(
        doc["provider"]["pica"]["models"]["alpha"],
        json!({"name":"Custom","limit":{"context":23456}})
    );
    let copilot = put(
        "copilot",
        0,
        json!({"models":[{"provider":"other","id":"alpha"}]}),
    )?;
    source.apply(root, "copilot", "model", "beta")?;
    assert_eq!(read(&copilot)?["models"][0]["provider"], "other");
    for agent in ["workbuddy", "workbuddy-ai", "codebuddy"] {
        let path = put(agent, 0, json!({"availableModels":["local"]}))?;
        for _ in 0..2 {
            source.apply(root, agent, "model", "beta")?;
        }
        assert_eq!(read(&path)?["availableModels"], json!(["local", "beta"]));
        put(agent, 0, json!({"availableModels":[]}))?;
        source.apply(root, agent, "model", "beta")?;
        assert_eq!(read(&path)?["availableModels"], json!([]));
    }
    for agent in ["pencil", "infinitary", "vscode"] {
        let (_, _, content) = source.preview(root, agent, "model", "beta")?;
        assert!(!String::from_utf8(content)?.contains("alpha"), "{agent}");
    }
    Ok(())
}

#[test]
fn claude_desktop_respects_the_picker_limit_and_retains_the_selected_model() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut source = Source::new(
        plugins::pages()?[0],
        "https://example.org",
        "key".into(),
        "",
    )?;
    for i in 0..210 {
        source
            .models
            .insert(format!("claude-{i:03}"), "Anthropic".into());
    }
    source
        .models
        .insert("a-different-route".into(), "other".into());
    let (_, _, content) = source.preview(temp.path(), "claude-desktop", "model", "claude-209")?;
    let doc: serde_json::Value = serde_json::from_slice(&content)?;
    let models = doc["inferenceModels"].as_array().unwrap();
    assert_eq!(models.len(), 200);
    assert_eq!(models[0], "claude-209");
    assert_eq!(models[1], "claude-000");
    Ok(())
}

#[test]
fn agy_keeps_the_default_visible_in_a_truncated_menu() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut source = Source::new(
        plugins::pages()?[0],
        "https://example.org",
        "key".into(),
        "",
    )?;
    for i in 0..100 {
        source
            .models
            .insert(format!("demo-{i:02}"), "vendor".into());
    }
    let path = agents::get("agy")?.path(temp.path(), 0)?;
    for chosen in ["demo-42", "demo-99"] {
        source.apply(temp.path(), "agy", "model", chosen)?;
        let doc: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
        let models = &doc["models"];
        assert_eq!(models["defaultModelId"], chosen);
        assert_eq!(models["list"][0]["modelId"], chosen);
        assert_eq!(models["list"].as_array().unwrap().len(), 100);
    }
    Ok(())
}

#[test]
fn quick_codex_settings_sync_only_the_managed_catalog() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let agent = agents::get("codex")?;
    let mut source = Source::new(
        plugins::pages()?[0],
        "https://example.org",
        "key".into(),
        "",
    )?;
    for id in ["a", "b"] {
        source.models.insert(id.into(), "vendor".into());
    }
    source.apply(root, "codex", "model", "b")?;
    agent.save_option(root, "context", "32000")?;
    agent.save_option(root, "effort", "low")?;
    agent.save_option(root, "verbosity", "high")?;
    let files = agent.option_changes(root, None)?;
    assert_eq!(files.len(), 2);
    let catalog: serde_json::Value = serde_json::from_slice(&files[1].1)?;
    assert_eq!(catalog["models"][0]["slug"], "b");
    for model in catalog["models"].as_array().unwrap() {
        assert_eq!(model["default_reasoning_level"], "low");
        assert_eq!(model["support_verbosity"], true);
        assert_eq!(model["context_window"], 32000);
        assert_eq!(model["max_context_window"], 32000);
    }
    assert_eq!(source.changes(root, "codex", "model", "b")?.len(), 1);
    for key in ["effort", "verbosity", "context"] {
        agent.save_option(root, key, "")?;
    }
    assert_eq!(source.changes(root, "codex", "model", "b")?.len(), 1);
    let before = fs::read(&files[1].0)?;
    fs::write(&files[0].0, "model_catalog_json = 'custom.json'\n")?;
    agent.save_option(root, "context", "45678")?;
    assert_eq!(fs::read(&files[1].0)?, before);
    assert!(!root.join(".codex/custom.json").exists());
    Ok(())
}

#[test]
fn pi_thinking_follows_the_selection_without_overriding_local_capabilities() -> Result<()> {
    use serde_json::{Value, json};
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let agent = agents::get("pi")?;
    let mut source = Source::new(
        plugins::pages()?[0],
        "https://example.org",
        "key".into(),
        "",
    )?;
    for id in ["a", "b"] {
        source.models.insert(id.into(), "vendor".into());
    }
    let path = agent.path(root, 0)?;
    let settings = agent.path(root, 2)?;
    let catalog = || -> Result<Value> { Ok(serde_json::from_slice(&fs::read(&path)?)?) };
    // Saving an untouched form on a new installation has no files to patch.
    let untouched = agent.option_changes(root, Some(&|text| Ok(text.to_owned())))?;
    assert_eq!(untouched.len(), 1);
    assert_eq!(untouched[0].1, untouched[0].2);
    assert!(!path.exists() && !settings.exists());
    fs::create_dir_all(settings.parent().unwrap())?;
    fs::write(&settings, r#"{"enabledModels":null}"#)?;
    source.apply(root, "pi", "model", "b")?;
    assert!(!fs::read_to_string(&settings)?.contains("enabledModels"));
    agent.save_option(root, "effort", "high")?;
    let doc = catalog()?;
    let models = &doc["providers"]["pica"]["models"];
    assert!(models[0].get("reasoning").is_none());
    assert_eq!(models[1]["reasoning"], true);
    let edit = |s: &str| agent.set_option(s, "effort", "xhigh");
    let changes = source.model_changes(root, "pi", "a", Some(&edit))?;
    agents::save_all(&changes)?;
    let mut doc = catalog()?;
    let a = &mut doc["providers"]["pica"]["models"][0];
    assert_eq!(a["reasoning"], true);
    assert_eq!(a["thinkingLevelMap"]["xhigh"], "xhigh");
    a["thinkingLevelMap"] = json!({"max":"very-high", "low":null});
    fs::write(&path, serde_json::to_vec(&doc)?)?;
    agent.save_option(root, "effort", "max")?;
    assert_eq!(catalog()?, doc);
    let before = fs::read(&settings)?;
    assert!(agent.save_option(root, "effort", "low").is_err());
    assert_eq!(fs::read(&settings)?, before);
    doc["providers"]["pica"]["models"][1]["reasoning"] = json!(false);
    fs::write(&path, serde_json::to_vec(&doc)?)?;
    assert!(source.apply(root, "pi", "model", "b").is_err());
    assert_eq!(fs::read(&settings)?, before);
    assert_eq!(catalog()?, doc);
    agent.save_option(root, "effort", "off")?;
    source.apply(root, "pi", "model", "b")?;
    assert_eq!(catalog()?, doc);
    Ok(())
}

#[test]
fn opencode_respects_jsonc_and_provider_filters() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mut source = Source::new(
        plugins::pages()?[0],
        "https://example.org",
        "key".into(),
        "",
    )?;
    source.models.insert("a".into(), "vendor".into());
    for id in ["opencode", "mimocode", "deveco"] {
        let agent = agents::get(id)?;
        let path = agent.path(root, 0)?;
        fs::create_dir_all(path.parent().unwrap())?;
        for text in [
            r#"{"disabled_providers":["pica"]}"#,
            r#"{"enabled_providers":[]}"#,
        ] {
            fs::write(&path, text)?;
            assert!(source.apply(root, id, "model", "a").is_err());
            assert!(agent.save_option(root, "small", "pica/a").is_err());
            assert_eq!(fs::read_to_string(&path)?, text);
        }
        fs::write(&path, r#"{"enabled_providers":["pica"]}"#)?;
        source.apply(root, id, "model", "a")?;
        fs::write(agent.path(root, 1)?, "// custom\n{}")?;
        assert!(agent.option_changes(root, None).is_err());
        assert!(agent.save_option(root, "small", "pica/a").is_err());
        assert!(source.apply(root, id, "model", "a").is_err());
    }
    Ok(())
}
