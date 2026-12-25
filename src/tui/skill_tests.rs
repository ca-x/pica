use super::*;

fn setup(root: &Path) -> Result<()> {
    Store::change(root, |store| {
        let mut source = pica::Source::default();
        for index in 0..46 {
            let name = format!("demo-{index:02}");
            source
                .skills
                .insert(name.clone(), [("SKILL.md".into(), "aGk=".into())].into());
            for (agent, count) in [("pi", 30), ("codex", 45)] {
                if index < count {
                    source.apply(root, agent, "skill", &name)?;
                }
            }
        }
        store.library.insert("catalog".into(), source);
        Ok(String::new())
    })?;
    Ok(())
}

fn press(app: &mut App<'_>, keys: &str) -> Result<()> {
    for key in keys.chars() {
        app.key(
            match key {
                '\n' => Enter,
                '\x1b' => Esc,
                c => Char(c),
            },
            12,
        )?;
    }
    Ok(())
}

#[test]
fn target_drafts_do_not_cross_agent_boundaries() -> Result<()> {
    let home = tempfile::tempdir()?;
    let root = home.path();
    setup(root)?;
    let mut app = App::new(root, true)?;
    press(&mut app, "4")?;
    assert_eq!(app.inventory.checked.len(), 45);
    press(&mut app, "a/pi\n")?;
    assert_eq!(app.agent, "pi");
    assert_eq!(app.inventory.checked.len(), 30);
    assert_eq!(app.inventory.installed_count, 30);
    press(&mut app, "/demo-00\n \x1b/demo-45\n b")?;
    assert!(
        app.message.contains("- catalog/demo-00") && app.message.contains("+ catalog/demo-45"),
        "{}",
        app.message
    );
    press(&mut app, "na/codex\nb")?;
    assert!(app.pending.is_none());
    assert_eq!(pica::local(root, "pi")?.len(), 30);
    press(&mut app, "\x1ba/pi\nby")?;
    let pi = pica::local(root, "pi")?;
    assert_eq!(pi.len(), 30);
    assert!(pi.contains(&"demo-45".to_owned()) && !pi.contains(&"demo-00".to_owned()));
    let codex = pica::local(root, "codex")?;
    assert_eq!(codex.len(), 45);
    assert!(codex.contains(&"demo-00".to_owned()));
    Ok(())
}

#[test]
fn edit_after_preview_survives_confirmation() -> Result<()> {
    let home = tempfile::tempdir()?;
    let root = home.path();
    setup(root)?;
    let mut app = App::new(root, true)?;
    press(&mut app, "4/demo-01\n b")?;
    let file = root.join(".codex/skills/demo-01/SKILL.md");
    std::fs::write(&file, "changed")?;
    press(&mut app, "y")?;
    assert_eq!(std::fs::read_to_string(file)?, "changed");
    assert_eq!(app.inventory.checked.len(), 45);
    Ok(())
}

#[test]
fn multi_mode_installs_only_missing_skills_on_selected_targets() -> Result<()> {
    let home = tempfile::tempdir()?;
    let root = home.path();
    setup(root)?;
    let mut app = App::new(root, true)?;
    press(&mut app, "4m/demo-4\nA\x1b/demo-40\nIb")?;
    assert_eq!(app.page, 1);
    press(&mut app, "/pi\n \x1b/codex\n b")?;
    assert!(app.message.contains("pi") && app.message.contains("codex"));
    assert_eq!(pica::local(root, "pi")?.len(), 30);
    press(&mut app, "y")?;
    assert_eq!(pica::local(root, "codex")?.len(), 46);
    let pi = pica::local(root, "pi")?;
    assert_eq!(pi.len(), 35);
    assert!(!pi.contains(&"demo-40".to_owned()));
    assert_eq!(pica::local(root, "claude")?, Vec::<String>::new());
    Ok(())
}

#[test]
fn local_batch_preserves_existing_files_and_separates_the_model_picker() -> Result<()> {
    let home = tempfile::tempdir()?;
    let root = home.path();
    let local = root.join(".codex/skills/manual");
    std::fs::create_dir_all(&local)?;
    std::fs::write(local.join("SKILL.md"), "codex")?;
    let pi = root.join(".pi/agent/skills/manual");
    std::fs::create_dir_all(&pi)?;
    std::fs::write(pi.join("SKILL.md"), "pi")?;
    let mut app = App::new(root, true)?;
    press(&mut app, "4mAb/pi\n \x1b/claude\n b")?;
    assert!(app.message.contains("codex/manual"));
    press(&mut app, "y")?;
    assert_eq!(std::fs::read_to_string(pi.join("SKILL.md"))?, "pi");
    assert_eq!(
        std::fs::read_to_string(root.join(".claude/skills/manual/SKILL.md"))?,
        "codex"
    );
    press(&mut app, "\x1b1")?;
    assert!(!app.selection.multi());
    Ok(())
}

#[test]
fn failed_install_retains_removal_draft_and_refreshes_partial_success() -> Result<()> {
    let home = tempfile::tempdir()?;
    let root = home.path();
    setup(root)?;
    Store::change(root, |store| {
        store
            .library
            .get_mut("catalog")
            .unwrap()
            .skills
            .insert("demo-broken".into(), std::collections::BTreeMap::new());
        Ok(String::new())
    })?;
    let mut app = App::new(root, true)?;
    press(&mut app, "4/demo-01\n \x1b/demo-45\n \x1b/demo-broken\n b")?;
    assert!(app.key(Char('y'), 12).is_err());
    assert!(root.join(".codex/skills/demo-01/SKILL.md").is_file());
    assert!(
        app.inventory
            .checked
            .contains(&("catalog".into(), "demo-45".into()))
    );
    let draft = app.draft().unwrap();
    assert_eq!((draft.add.len(), draft.remove.len()), (1, 1));
    Ok(())
}

#[test]
fn multi_target_filter_reset_and_no_implicit_target() -> Result<()> {
    let home = tempfile::tempdir()?;
    let root = home.path();
    setup(root)?;
    let mut app = App::new(root, true)?;
    press(&mut app, "4m/demo-45\nAb")?;
    assert!(app.key(Char('b'), 12).is_err());
    assert!(app.pending.is_none());
    press(&mut app, "/codex\nA")?;
    let targets = app.selection.batch.targets.clone();
    assert!(targets.contains("codex"));
    press(&mut app, "I")?;
    assert_eq!(app.selection.batch.targets.len(), 0);
    press(&mut app, "\x1b\x1b")?;
    assert_eq!(app.page, 3);
    assert_eq!(app.query, "demo-45");
    assert_eq!(app.selection.batch.skills.len(), 1);
    press(&mut app, "m")?;
    assert!(app.draft().is_none());
    assert_eq!(pica::local(root, "codex")?.len(), 45);
    Ok(())
}

fn select_row(app: &mut App<'_>, source: &str, id: &str) -> Result<()> {
    app.index = app
        .rows
        .iter()
        .position(|row| row.0 == source && row.1 == id)
        .context("missing row")?;
    Ok(())
}

fn protected_review(root: &Path) -> Result<()> {
    let dir = root.join(".codex/skills/review");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("SKILL.md"), "local")?;
    Store::change(root, |store| {
        let mut source = pica::Source::default();
        source.skills.insert(
            "review".into(),
            [("SKILL.md".into(), "cHJvdmlkZXI=".into())].into(),
        );
        store.library.insert("catalog".into(), source);
        Ok(String::new())
    })?;
    Ok(())
}

#[test]
fn local_only_skill_is_backed_up_and_removed_from_terminal() -> Result<()> {
    let home = tempfile::tempdir()?;
    let root = home.path();
    let dir = root.join(".codex/skills/manual");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("SKILL.md"), "local")?;
    let mut app = App::new(root, true)?;
    press(&mut app, "4")?;
    select_row(&mut app, "", "manual")?;
    press(&mut app, "\n")?;
    let menu = app.local_choice.as_ref().context("local menu")?;
    assert_eq!(
        menu.options,
        vec![LocalAction::ShowPath, LocalAction::Delete]
    );
    press(&mut app, "j\n")?;
    assert!(matches!(app.pending, Some(Pending::LocalSkill { .. })));
    assert!(app.message.contains("Back up and remove local skill"));
    press(&mut app, "y")?;
    assert!(app.pending.is_none());
    assert!(pica::local(root, "codex")?.is_empty());
    let backups = root.join(".pica/skill-backups/codex");
    let saved = std::fs::read_dir(&backups)?.next().context("backup")??.path();
    assert_eq!(
        std::fs::read_to_string(saved.join("manual/SKILL.md"))?,
        "local"
    );
    Ok(())
}

#[test]
fn protected_local_skill_can_be_adopted_from_terminal() -> Result<()> {
    let home = tempfile::tempdir()?;
    let root = home.path();
    protected_review(root)?;
    let mut app = App::new(root, true)?;
    press(&mut app, "4")?;
    select_row(&mut app, "catalog", "review")?;
    press(&mut app, "\n")?;
    let menu = app.local_choice.as_ref().context("local menu")?;
    assert_eq!(
        menu.options,
        vec![
            LocalAction::ShowPath,
            LocalAction::Adopt,
            LocalAction::Replace,
            LocalAction::Delete
        ]
    );
    press(&mut app, "j\n")?;
    assert!(matches!(app.pending, Some(Pending::LocalSkill { .. })));
    press(&mut app, "y")?;
    assert_eq!(
        std::fs::read_to_string(root.join(".codex/skills/review/SKILL.md"))?,
        "local"
    );
    let store = Store::load(root)?;
    let source = store.source("catalog").context("source")?;
    assert_eq!(
        source.assignment(root, "codex", "skill", "review")?,
        Assignment::UpdateAvailable
    );
    Ok(())
}

#[test]
fn protected_local_skill_can_be_replaced_from_terminal() -> Result<()> {
    let home = tempfile::tempdir()?;
    let root = home.path();
    protected_review(root)?;
    let mut app = App::new(root, true)?;
    press(&mut app, "4")?;
    select_row(&mut app, "catalog", "review")?;
    press(&mut app, "\n")?;
    press(&mut app, "jj\n")?;
    assert!(matches!(app.pending, Some(Pending::LocalSkill { .. })));
    press(&mut app, "y")?;
    assert_eq!(
        std::fs::read_to_string(root.join(".codex/skills/review/SKILL.md"))?,
        "provider"
    );
    let backups = root.join(".pica/skill-backups/codex");
    let saved = std::fs::read_dir(&backups)?.next().context("backup")??.path();
    assert_eq!(
        std::fs::read_to_string(saved.join("review/SKILL.md"))?,
        "local"
    );
    let store = Store::load(root)?;
    let source = store.source("catalog").context("source")?;
    assert_eq!(
        source.assignment(root, "codex", "skill", "review")?,
        Assignment::Assigned
    );
    Ok(())
}

#[test]
fn protected_local_skill_can_be_backed_up_and_removed_from_terminal() -> Result<()> {
    let home = tempfile::tempdir()?;
    let root = home.path();
    protected_review(root)?;
    let mut app = App::new(root, true)?;
    press(&mut app, "4")?;
    select_row(&mut app, "catalog", "review")?;
    press(&mut app, "d")?;
    let menu = app.local_choice.as_ref().context("local menu")?;
    assert_eq!(menu.options[menu.cursor], LocalAction::Delete);
    press(&mut app, "\n")?;
    assert!(matches!(app.pending, Some(Pending::LocalSkill { .. })));
    press(&mut app, "y")?;
    assert!(!root.join(".codex/skills/review").exists());
    let store = Store::load(root)?;
    let source = store.source("catalog").context("source")?;
    assert_eq!(
        source.assignment(root, "codex", "skill", "review")?,
        Assignment::Available
    );
    let backups = root.join(".pica/skill-backups/codex");
    let saved = std::fs::read_dir(&backups)?.next().context("backup")??.path();
    assert_eq!(
        std::fs::read_to_string(saved.join("review/SKILL.md"))?,
        "local"
    );
    Ok(())
}

