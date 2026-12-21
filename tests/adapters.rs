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
            let value = match field.id {
                "context" | "compact" => "10000",
                _ if field.numeric() => "4",
                "subagent" if agent.id == "kimi" => "pica/test-model",
                _ => field.choices.first().copied().unwrap_or("test-model"),
            };
            let changed = agent
                .set_option(&initial, field.id, value)
                .context(label.clone())?;
            assert_eq!(
                agent.option_value(&changed, field.id)?.as_deref(),
                Some(value),
                "{label}"
            );
            let reset = agent
                .set_option(&changed, field.id, "")
                .context(label.clone())?;
            assert_eq!(agent.option_value(&reset, field.id)?, None, "{label}");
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
    assert_eq!(models.len(), 1);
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
