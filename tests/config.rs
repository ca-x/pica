use pica::{Preferences, Source, Store, Theme, agents, plugins, search};

#[test]
fn connection_replacement_is_explicit_and_endpoint_bound() -> anyhow::Result<()> {
    let mut store = Store::default();
    let pages = plugins::pages()?;
    let api = pages[1];
    let address = "https://example.org/v1";
    let input = |address: &str, key: &str, model: &str| plugins::Connection {
        name: "work".into(),
        address: address.into(),
        key: key.into(),
        model: model.into(),
        ..Default::default()
    };
    api.save(&mut store, input(address, "first", "one"), false)?;
    assert!(
        api.save(&mut store, input(address, "other", "two"), false)
            .is_err()
    );
    assert!(
        api.save(
            &mut store,
            input("https://example.org/other", "", "two"),
            true
        )
        .is_err()
    );
    assert!(
        pages[2]
            .save(&mut store, input(address, "", "two"), true)
            .is_err()
    );
    assert!(store.sources["work"].models.contains_key("one"));
    api.save(&mut store, input(address, "", "two"), true)?;
    assert!(store.sources["work"].models.contains_key("two"));
    Ok(())
}

#[test]
fn preferences_and_search() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let prefs = Preferences {
        sync_minutes: 30,
        link_skills: true,
        close_action: pica::CloseAction::Tray,
        english: true,
        theme: Theme::Dark,
        omarchy: true,
        auto_update_skills: false,
    };
    prefs.save(temp.path())?;
    assert!(Preferences::load(temp.path())? == prefs);
    let legacy: Preferences = serde_json::from_str(r#"{"english":true,"theme":"Dark"}"#)?;
    assert!(legacy.close_action == pica::CloseAction::Ask);
    assert!(!legacy.omarchy && legacy.theme == Theme::Dark);
    assert_eq!(legacy.sync_minutes, 5);
    let mut store = Store::default();
    let source = store.sources.entry("main".into()).or_default();
    for id in ["a/gpt-5-mini", "gpt-5", "b/gpt-5"] {
        source.models.insert(id.into(), "OpenAI".into());
    }
    let rows = search::index(&store);
    let hits = search::find(&rows, "gpt-5", "openai", "main");
    assert_eq!(rows[hits[0]].id, "gpt-5");
    assert_eq!(search::find(&rows, "mini GPT5", "", "").len(), 1);
    assert!(search::find(&rows, "", "", "unknown").is_empty());
    store.favorite("main", "b/gpt-5", true)?;
    let rows = search::index(&store);
    assert!(rows[search::find(&rows, "", "", "")[0]].favorite);
    assert_eq!(rows[search::find(&rows, "gpt-5", "", "")[0]].id, "gpt-5");
    store.remove("main")?;
    assert!(store.favorites.is_empty());
    Ok(())
}

#[test]
fn preview_and_save_preserve_user_data() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let mut source = Source::new(
        plugins::pages()?[0],
        "https://example.org/gateway",
        "test".into(),
        "",
    )?;
    source.models.insert("demo".into(), "vendor".into());
    for id in [
        "pi",
        "openclaw",
        "qwen",
        "workbuddy",
        "workbuddy-ai",
        "codebuddy",
        "droid",
    ] {
        let path = agents::get(id)?.path(temp.path(), 0)?;
        let original = br#"{"user":true}"#;
        agents::save(&path, &[], original)?;
        let (_, before, after) = source.preview(temp.path(), id, "model", "demo")?;
        assert_eq!(std::fs::read(&path)?, original);
        agents::save(&path, &before, &after)?;
        assert!(agents::save(&path, &before, b"{}").is_err());
        assert_eq!(
            std::fs::read(path.with_added_extension("pica.bak"))?,
            original
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&after)?["user"],
            true
        );
        assert!(std::str::from_utf8(&after)?.contains("https://example.org/gateway/v1"));
        assert_eq!(source.preview(temp.path(), id, "model", "demo")?.2, after);
    }
    Ok(())
}
