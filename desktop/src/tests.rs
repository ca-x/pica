use super::*;

fn test_config() -> nsh_engine::EngineConfig {
    let mut config = nsh_engine::EngineConfig::new(bundle());
    config.ui_sets = ui_sets();
    config
}

fn select_agent(app: &mut nsh_testing::Headless, title: &str) -> Result<(), String> {
    // Returning from the editor and opening the searchable picker render in separate batches.
    app.wait_for("更多 Agent")?;
    let tab = format!("role:radio[{title}]");
    if app.screen().matches(&tab)? {
        return app.press(&tab);
    }
    app.press("更多 Agent")?;
    app.wait_for("label:搜索")?;
    app.type_text("搜索", title)?;
    app.wait_for(title)?;
    app.press(title)?;
    app.wait_for_gone("label:搜索", Duration::from_secs(5))?;
    app.wait_for(&tab)
}

#[test]
fn browse() -> Result<(), String> {
    let temp = tempfile::tempdir().map_err(|err| err.to_string())?;
    TEST_ROOT.set(temp.path().to_owned()).unwrap();
    let config = temp.path().join(".codex/config.toml");
    pica::agents::save(&config, b"", b"model = 'before'\n").map_err(|err| err.to_string())?;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/v1", listener.local_addr().unwrap());
    Store::change(temp.path(), |store| {
        let mut source = Source::new(plugins::pages()?[1], &address, "mock".into(), "demo-0000")?;
        for model in ["agy-cli/claude", "agy-cli/gemini"] {
            source.models.insert(model.into(), "agy-cli".into());
        }
        for index in 3..1400 {
            source
                .models
                .insert(format!("demo-{index:04}"), "example".into());
        }
        source.skills.insert(
            "review".into(),
            [(
                "SKILL.md".into(),
                "LS0tCmRlc2NyaXB0aW9uOiBSZXZpZXcgUnVzdCBjaGFuZ2VzCi0tLQo=".into(),
            )]
            .into(),
        );
        source.prompts.insert(
            "review-notes".into(),
            "Inspect the changes.\nRecord the evidence.\nList the fixes.".into(),
        );
        store.sources.insert("test".into(), source);
        Ok(String::new())
    })
    .map_err(|err| err.to_string())?;
    let mut config_ui = test_config();
    config_ui.environment.os = nsh_core::platform::Os::Linux;
    config_ui.viewport = nsh_core::Size::new(px(960.), px(720.));
    let mut app = nsh_testing::Headless::start(config_ui).map_err(|err| err.to_string())?;
    app.wait_for("模型与提供商")?;
    let search = app
        .screen()
        .layout("label:搜索模型、别名或提供商")?
        .ok_or("model search box missing from layout")?;
    assert!(
        search.bounds.size.height.0 <= 60.0,
        "model search box stretched to {}px",
        search.bounds.size.height.0
    );
    assert!(
        search.bounds.size.width.0 <= 600.0,
        "model search box spans {}px",
        search.bounds.size.width.0
    );
    app.set_viewport(nsh_core::Size::new(px(1440.), px(900.)))?;
    let wide = app
        .screen()
        .layout("label:搜索模型、别名或提供商")?
        .ok_or("model search box missing on wide layout")?;
    assert!(
        wide.bounds.size.width.0 <= 600.0,
        "model search box grows to {}px on wide windows",
        wide.bounds.size.width.0
    );
    app.set_viewport(nsh_core::Size::new(px(960.), px(720.)))?;
    app.answer_dialogs_myself();
    app.press_window_close("main")?;
    assert_eq!(
        app.pending_dialog()
            .and_then(|dialog| dialog.title.as_deref()),
        Some("关闭窗口时如何处理？")
    );
    app.answer_dialog(nsh_testing::DialogAnswer::Press("取消".into()))?;
    app.wait_for("agy-cli/claude")?;
    app.press("agy-cli   2")?;
    app.wait_for_gone("agy-cli/claude", Duration::from_secs(2))?;
    app.type_text("搜索模型、别名或提供商", "agy-cli/claude")?;
    app.wait_for("agy-cli/claude")?;
    app.clear("搜索模型、别名或提供商")?;
    app.wait_for("agy-cli   2")?;
    app.press("展开全部路径")?;
    app.wait_for("agy-cli/gemini")?;
    app.type_text("搜索模型、别名或提供商", "demo-1399")?;
    app.wait_for("匹配 1 / 1400 个模型")?;
    app.press("测试")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press("取消".into()))?;
    let model_listener = listener.try_clone().unwrap();
    let model_server = std::thread::spawn(move || {
        use std::io::{BufRead, BufReader, Read, Write};
        let (mut stream, _) = model_listener.accept().unwrap();
        let mut reader = BufReader::new(&stream);
        let headers = reader
            .by_ref()
            .lines()
            .map(Result::unwrap)
            .take_while(|line| !line.is_empty())
            .collect::<Vec<_>>();
        assert!(headers[0].starts_with("POST /v1/responses "));
        let length = headers
            .iter()
            .find_map(|line| {
                line.to_lowercase()
                    .strip_prefix("content-length: ")?
                    .parse()
                    .ok()
            })
            .unwrap();
        let mut request = vec![0; length];
        reader.read_exact(&mut request).unwrap();
        assert!(String::from_utf8(request).unwrap().contains("demo-1399"));
        let body = r#"{"id":"resp_1","object":"response","created_at":1,"model":"demo-1399","status":"completed","output":[{"type":"message","id":"msg_1","status":"completed","role":"assistant","content":[{"type":"output_text","text":"OK","annotations":[]}]}],"usage":{"input_tokens":3,"output_tokens":1,"total_tokens":4}}"#;
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    });
    app.press("测试")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press("Responses".into()))?;
    app.wait_until("model test result", Duration::from_secs(5), |screen| {
        screen
            .texts()
            .iter()
            .any(|text| text.starts_with("✓ openai · demo-1399 · "))
    })?;
    model_server.join().unwrap();
    app.press("收起侧栏")?;
    app.press("展开侧栏")?;
    app.wait_for("匹配 1 / 1400 个模型")?;
    app.press("demo-1399")?;
    app.wait_for("当前模型：before")?;
    app.press("已安装技能 · 0")?;
    app.wait_for("Codex 的技能")?;
    app.press("从其他 Agent 复制")?;
    app.wait_for("其他 Agent")?;
    app.press("从其他 Agent 复制")?;

    app.press("可安装 · 1")?;
    app.wait_for("Review Rust changes")?;
    app.press("选择")?;
    app.press("全部")?;
    app.press("安装")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press("取消".into()))?;
    app.press("结束选择")?;
    assert!(!temp.path().join(".codex/skills/review").exists());
    app.press("安装")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press(
        "分配 1 个技能给 1 个 Agent".into(),
    ))?;
    app.wait_for("已安装技能 · 1")?;
    app.press("已安装技能 · 1")?;
    app.wait_for("review")?;
    app.press("移除技能")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press("移除技能".into()))?;
    app.wait_for("已安装技能 · 0")?;
    app.press("返回 Agent 配置")?;
    app.wait_for("当前模型：before")?;
    app.press("配置")?;
    app.wait_for("主模型")?;
    app.wait_for("思考等级")?;
    app.wait_for("复制地址")?;
    assert!(!app.shows("mock"));
    app.press("返回模型列表")?;
    app.wait_for("当前模型：before")?;
    assert!(!app.shows("重启 Codex 后台"));
    let pid = temp.path().join(".codex/app-server-daemon/daemon.pid");
    std::fs::create_dir_all(pid.parent().unwrap()).unwrap();
    std::fs::write(&pid, r#"{"pid":1234}"#).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&pid)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    app.press("切换")?;
    app.wait_for("使用中")?;
    assert!(
        std::fs::read_to_string(&config)
            .unwrap()
            .contains("demo-1399")
    );
    let catalog_path = temp.path().join(".codex/pica-model-catalog.json");
    let catalog = || -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(&catalog_path).unwrap()).unwrap()
    };
    let first = catalog();
    assert_eq!(first["models"].as_array().unwrap().len(), 1400);
    assert_eq!(first["models"][0]["slug"], "demo-1399");
    app.wait_for("重启 Codex 后台")?;
    app.press("重启 Codex 后台")?;
    let warning = app
        .pending_dialog()
        .and_then(|dialog| dialog.message.as_deref())
        .unwrap();
    assert!(warning.contains("排队") && warning.contains("codex --no-daemon"));
    app.answer_dialog(nsh_testing::DialogAnswer::Press("取消".into()))?;
    assert_eq!(catalog(), first);
    std::fs::remove_file(pid).unwrap();
    app.press("撤销模型切换")?;
    app.wait_for("已撤销模型切换")?;
    assert!(!app.shows("重启 Codex 后台"));
    assert!(!catalog_path.exists());
    assert_eq!(
        std::fs::read_to_string(&config).unwrap(),
        "model = 'before'\n"
    );
    app.press("切换")?;
    app.wait_for("使用中")?;
    app.press("编辑配置")?;
    app.wait_for("预览上次备份")?;
    app.press("预览上次备份")?;
    app.wait_for("正在查看备份，尚未写入。")?;
    app.press("恢复编辑内容")?;
    app.wait_for_gone("正在查看备份，尚未写入。", Duration::from_secs(2))?;
    app.press("预览上次备份")?;
    app.press("校验并保存")?;
    assert_eq!(
        std::fs::read_to_string(&config).unwrap(),
        "model = 'before'\n"
    );
    app.press("模型设置")?;
    // The catalog also has an effort picker; wait for the async editor itself.
    app.wait_for("label:上下文窗口")?;
    app.wait_for("思考等级")?;
    app.type_text("上下文窗口", "12345")?;
    app.press("取消")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press("继续编辑".into()))?;
    assert_eq!(app.screen().input_field_text("上下文窗口")?, Some("12345"));
    app.press("取消")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press("放弃改动".into()))?;

    assert_eq!(
        std::fs::read_to_string(&config).unwrap(),
        "model = 'before'\n"
    );
    app.press("模型设置")?;
    app.wait_for("保存设置")?;
    app.type_text("上下文窗口", "12345")?;
    app.submit("上下文窗口")?;
    app.wait_for("设置已保存")?;
    assert!(
        std::fs::read_to_string(&config)
            .unwrap()
            .contains("model_context_window = 12345")
    );
    app.press("思考等级")?;
    app.press("高")?;
    app.wait_for("Codex · 思考等级 高")?;
    assert!(
        std::fs::read_to_string(&config)
            .unwrap()
            .contains("model_reasoning_effort = \"high\"")
    );
    app.press("Claude Code")?;
    app.press("模型设置")?;
    app.wait_for("Haiku 模型")?;
    app.wait_for("Sonnet 模型")?;
    app.wait_for("Opus 模型")?;
    app.wait_for("Fable 模型")?;
    app.type_text("Sonnet 模型", "custom-sonnet")?;
    app.type_text("Opus 模型", "custom-opus")?;
    app.press("保存设置")?;
    app.wait_for("模型设置")?;
    let claude = std::fs::read_to_string(temp.path().join(".claude/settings.json")).unwrap();
    assert!(claude.contains("custom-sonnet") && claude.contains("custom-opus"));
    app.press("Codex")?;
    app.press("配置")?;
    app.wait_for("保存并切换")?;
    app.type_text("自动压缩阈值", "10000")?;
    app.press("保存并切换")?;
    app.wait_for("使用中")?;
    // Re-applying a model already marked active must repair a legacy single-entry catalog.
    let mut legacy = catalog();
    legacy["models"].as_array_mut().unwrap().truncate(1);
    std::fs::write(&catalog_path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    app.press("配置")?;
    app.wait_for("保存并切换")?;
    app.press("保存并切换")?;
    app.wait_for("使用中")?;
    assert_eq!(catalog()["models"].as_array().unwrap().len(), 1400);
    app.press("思考等级")?;
    app.press("低")?;
    app.wait_for("Codex · 思考等级 低")?;
    assert_eq!(catalog()["models"][0]["default_reasoning_level"], "low");
    let saved = std::fs::read_to_string(&config).unwrap();
    assert_eq!(catalog()["models"][0]["context_window"], 12345);
    assert!(
        saved.contains("demo-1399") && saved.contains("model_auto_compact_token_limit = 10000")
    );
    app.press("高级配置")?;
    app.press("编辑当前配置")?;
    app.wait_for("保存并切换")?;
    let external = format!("{saved}\n# external\n");
    std::fs::write(&config, &external).unwrap();
    app.press("保存并切换")?;
    app.wait_for("配置已被其他程序修改。请返回模型列表，重新打开配置。")?;
    app.wait_for("思考等级")?;
    app.press("返回模型列表")?;
    assert_eq!(std::fs::read_to_string(&config).unwrap(), external);
    app.press("role:radio[Gemini CLI]")?;
    app.press("模型设置")?;
    app.wait_for("启用会话恢复点")?;
    app.wait_for("显示内存占用")?;
    app.type_text("会话轮数上限（-1 不限）", "8")?;
    app.press("保存设置")?;
    app.wait_for("设置已保存")?;
    let settings = std::fs::read_to_string(temp.path().join(".gemini/settings.json")).unwrap();
    assert!(settings.contains("\"maxSessionTurns\": 8"));
    select_agent(&mut app, "OpenClaw")?;
    app.press("配置")?;
    app.wait_for("最大并发数")?;
    app.type_text("最大并发数", "3")?;
    app.type_text("超时时间（秒）", "0")?;
    app.press("保存并切换")?;
    app.wait_for("超时时间（秒）: 请填写正整数")?;
    app.press("复制详情")?;
    app.wait_for("已复制详情")?;
    app.press("关闭错误")?;
    app.wait_for_gone("复制详情", Duration::from_secs(2))?;

    let claw = temp.path().join(".openclaw/openclaw.json");
    assert!(!claw.exists());
    app.type_text("超时时间（秒）", "60")?;
    app.press("保存并切换")?;
    app.wait_for("使用中")?;
    let settings = std::fs::read_to_string(claw).unwrap();
    assert!(
        settings.contains("\"maxConcurrent\": 3") && settings.contains("\"timeoutSeconds\": 60")
    );
    select_agent(&mut app, "Cherry Studio")?;
    app.press("连接信息")?;
    app.wait_for("复制模型 ID")?;
    app.wait_for("复制地址")?;
    app.press("返回模型列表")?;
    app.press("Codex")?;
    app.press("提供商")?;
    app.press("添加提供商")?;
    app.wait_for("自动同步可用的 MCP、技能和提示词")?;
    assert!(!app.shows("检测同步能力"));
    assert!(!app.shows("获取网站图标"));
    app.clear("提供商名称")?;
    app.type_text("提供商名称", "saved-draft")?;
    app.press("模型")?;
    app.press("提供商")?;
    app.press("添加提供商")?;
    assert_eq!(
        app.screen().input_field_text("提供商名称")?,
        Some("saved-draft")
    );

    app.press_key("mod+6")?;
    app.wait_for("review-notes")?;
    app.press("展开提示词")?;
    app.wait_for("收起提示词")?;
    app.press("分配给 Codex")?;
    app.wait_for("写入")?;
    app.press_key("mod+s")?;
    app.wait_for("已追加")?;

    // The catalog has a newer revision than both managed copies.
    let current = Store::load(temp.path()).unwrap().sources["test"].clone();
    let mut previous = current.clone();
    previous
        .skills
        .get_mut("review")
        .unwrap()
        .insert("SKILL.md".into(), "b2xk".into());
    for id in ["codex", "claude"] {
        previous.apply(temp.path(), id, "skill", "review").unwrap();
    }
    app.press("技能")?;
    app.wait_for("更新技能")?;
    assert_eq!(
        app.screen()
            .texts()
            .iter()
            .filter(|&&s| s == "更新技能")
            .count(),
        1
    );
    app.press("展开技能详情 · review")?;
    app.wait_for("收起技能详情 · review")?;
    app.press("收起技能详情 · review")?;
    app.press("更新技能")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press("取消".into()))?;
    for id in ["codex", "claude"] {
        assert_eq!(
            current
                .assignment(temp.path(), id, "skill", "review")
                .unwrap(),
            pica::Assignment::UpdateAvailable
        );
    }
    app.press("更新技能")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press("更新技能".into()))?;
    app.wait_for("已更新 2 · 已保留 0 · 失败 0")?;
    assert!(!app.shows("更新技能"));
    for id in ["codex", "claude"] {
        assert_eq!(
            current
                .assignment(temp.path(), id, "skill", "review")
                .unwrap(),
            pica::Assignment::Assigned
        );
        current
            .apply(temp.path(), id, "remove-skill", "review")
            .unwrap();
    }
    app.press("MCP")?;
    app.press("技能")?;
    app.press("test   1")?;
    app.wait_for_gone("review", Duration::from_secs(2))?;
    app.press("test   1")?;

    app.wait_for("review")?;
    app.press("选择")?;
    app.wait_for("已选 0 个")?;
    app.press("全部 1")?;
    app.wait_for("已选 1 个")?;
    app.press("按 Agent")?;
    app.wait_for("Claude Code")?;
    app.press("Claude Code")?;
    app.press("启用")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press("取消".into()))?;
    assert!(!temp.path().join(".claude/skills/review").exists());
    app.press("启用")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press(
        "分配 1 个技能给 1 个 Agent".into(),
    ))?;
    app.wait_for("已安装 1 · 已保留 0 · 失败 0")?;
    assert!(temp.path().join(".claude/skills/review/SKILL.md").exists());
    app.press_key("Escape")?;
    assert!(!app.shows("✓"));
    app.press("Claude Code · 已分配 · 停用")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press("移除分配".into()))?;
    app.wait_for("已移除 1 · 已保留 0 · 失败 0")?;
    let local = temp.path().join(".claude/skills/review");
    assert!(!local.exists());
    std::fs::create_dir_all(&local).unwrap();
    std::fs::write(local.join("SKILL.md"), "local").unwrap();
    app.press("MCP")?;
    app.press("技能")?;
    app.press("Claude Code · 本地同名，已保留")?;
    app.wait_for("接管并保留本地内容")?;
    app.wait_for("替换为提供商版本")?;
    app.press("备份并移除本地技能")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press("取消".into()))?;
    assert_eq!(
        std::fs::read_to_string(local.join("SKILL.md")).unwrap(),
        "local"
    );
    app.press_key("Escape")?;
    std::fs::remove_file(local.join("SKILL.md")).unwrap();
    std::fs::remove_dir(local).unwrap();
    let batch = ["local-a", "local-b"].map(|id| temp.path().join(".claude/skills").join(id));
    for dir in &batch {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            dir.join("SKILL.md"),
            "---\ndescription: Inspect changes\n---\n",
        )
        .unwrap();
    }
    app.press("Agent 配置")?;
    app.press("Claude Code")?;
    app.wait_for("已安装技能 · 2")?;
    app.press("已安装技能 · 2")?;
    app.wait_for("local-a")?;
    app.press("选择")?;
    app.wait_for("已选 0 个")?;
    app.press("全部")?;
    app.wait_for("已选 2 个")?;
    app.type_text("搜索技能名称、用途或提供商", "Inspect")?;
    app.wait_for("local-a")?;
    app.clear("搜索技能名称、用途或提供商")?;
    app.type_text("搜索技能名称、用途或提供商", "local-b")?;
    app.wait_for("已选 1 个")?;
    app.clear("搜索技能名称、用途或提供商")?;
    app.wait_for("已选 2 个")?;
    app.press("备份并移除本地技能")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press(
        "备份并移除本地技能".into(),
    ))?;
    app.wait_for("已移除 2 个本地技能")?;
    assert!(batch.iter().all(|dir| !dir.exists()));
    app.press("返回 Agent 配置")?;
    app.press("Codex")?;
    app.press("设置")?;
    app.wait_for("label:开机启动开关")?;
    for section in ["界面与语言", "启动与窗口", "自动同步", "技能管理"] {
        app.wait_for(section)?;
    }
    app.wait_for("自动更新已安装技能")?;
    app.press("自动更新已安装技能")?;
    assert!(
        pica::Preferences::load(temp.path())
            .unwrap()
            .auto_update_skills
    );
    app.press("15 分钟")?;
    assert_eq!(
        pica::Preferences::load(temp.path()).unwrap().sync_minutes,
        15
    );
    app.press("启用自动同步")?;
    assert_eq!(
        pica::Preferences::load(temp.path()).unwrap().sync_minutes,
        0
    );
    app.press("label:开机启动开关")?;
    app.wait_until("launch at login enabled", Duration::from_secs(5), |_| {
        temp.path().join("mock-startup").exists()
    })?;
    std::fs::remove_file(temp.path().join("mock-startup")).unwrap();
    app.press("技能")?;
    app.press("设置")?;
    app.wait_for("label:开机启动开关")?;
    app.press("label:开机启动开关")?;
    app.wait_until(
        "launch at login enabled again",
        Duration::from_secs(5),
        |_| temp.path().join("mock-startup").exists(),
    )?;
    #[cfg(unix)]
    {
        app.press("软链接")?;
        app.press("技能")?;
        app.press("Claude Code · 启用")?;
        app.answer_dialog(nsh_testing::DialogAnswer::Press(
            "分配 1 个技能给 1 个 Agent".into(),
        ))?;
        app.wait_for("已安装 1 · 已保留 0 · 失败 0")?;
        assert!(!app.shows("✓"));
        let target = temp.path().join(".claude/skills/review");
        assert!(target.is_symlink());
        app.wait_for("全部 Agent")?;
        assert!(
            app.screen()
                .texts()
                .iter()
                .any(|text| text.starts_with("已启用 1/"))
        );
        app.press("Claude Code · 已分配 · 停用")?;
        app.answer_dialog(nsh_testing::DialogAnswer::Press("移除分配".into()))?;
        app.wait_for("已移除 1 · 已保留 0 · 失败 0")?;
        assert!(!target.is_symlink());
        app.press("设置")?;
        app.wait_for("label:开机启动开关")?;
        assert!(temp.path().join("mock-startup").exists());
    }
    app.set_viewport(nsh_core::Size::new(px(390.), px(844.)))?;
    app.wait_for("展开侧栏")?;
    app.press("English")?;
    app.wait_for("Automatic sync")?;
    app.wait_for("Appearance")?;
    app.press("role:radio[Omarchy]")?;
    app.wait_for("Follow Omarchy")?;
    app.press("Light")?;
    app.wait_for("Current palette: Flexoki Light")?;
    assert!(pica::Preferences::load(temp.path()).unwrap().omarchy);
    app.wait_for("Auto-update installed skills")?;
    app.wait_for("Preferences saved")?;
    app.wait_for("label:Launch at login toggle")?;
    app.press("label:Launch at login toggle")?;
    app.wait_until("launch at login disabled", Duration::from_secs(5), |_| {
        !temp.path().join("mock-startup").exists()
    })?;
    assert!(!app.shows("Check for updates"));
    app.press("About")?;
    app.wait_for("About Pica")?;
    app.wait_for(concat!("Pica ", env!("CARGO_PKG_VERSION")))?;
    app.wait_for("Release notes")?;
    app.wait_for("Check for updates")?;
    app.press("Check for updates")?;
    app.wait_for("Up to date")?;
    assert!(app.pending_dialog().is_none());
    app.set_viewport(nsh_core::Size::new(px(760.), px(640.)))?;
    app.press("Settings")?;
    let saved_close = || pica::Preferences::load(temp.path()).unwrap().close_action;
    app.press("Quit")?;
    assert!(saved_close() == pica::CloseAction::Quit);
    app.press("Ask next time")?;
    assert!(saved_close() == pica::CloseAction::Ask);
    app.press("Dark")?;
    app.wait_for("Current palette: Tokyo Night")?;
    app.press("role:radio[Pica]")?;
    app.wait_for("System")?;
    assert!(!app.shows("Current palette: Tokyo Night"));
    let saved = pica::Preferences::load(temp.path()).unwrap();
    assert!(!saved.omarchy && saved.theme == pica::Theme::Dark);
    app.press("System")?;
    app.press("简体中文")?;
    app.wait_for("主题")?;
    assert!(!app.shows("检查更新"));
    app.press("关于")?;
    app.wait_for("关于 Pica")?;
    app.press("自动下载、安装并重启")?;
    app.type_text("更新代理（留空使用系统设置）", "http://127.0.0.1:7890")?;
    app.press("保存更新设置")?;
    let update_settings = pica::updates::Settings::load(temp.path()).unwrap();
    assert!(update_settings.automatic && update_settings.install);
    assert_eq!(update_settings.proxy, "http://127.0.0.1:7890");
    app.wait_for("反馈问题")?;
    app.press("检查更新")?;
    app.wait_for("已是最新版本")?;
    assert!(app.pending_dialog().is_none());
    app.press("提供商")?;
    app.press("添加提供商")?;
    app.wait_for("保存提供商")?;
    app.press("提供商")?;
    app.press("编辑提供商")?;
    app.wait_for("API 密钥（地址不变时可留空沿用）")?;
    for label in [
        "API 基础地址，含 /v1",
        "API 密钥（地址不变时可留空沿用）",
        "模型 ID（留空自动获取）",
    ] {
        let caption = app
            .screen()
            .layout(&format!("text:{label}"))?
            .ok_or_else(|| format!("missing visible caption: {label}"))?;
        assert!(caption.bounds.size.height.0 > 0.0);
    }
    app.type_text("API 密钥（地址不变时可留空沿用）", "new")?;
    app.wait_for("自动同步可用的 MCP、技能和提示词")?;
    // The listener deliberately never responds. Save and removal must still work.
    app.press("保存提供商")?;
    app.wait_for("模型与提供商")?;
    assert!(
        Store::load(temp.path())
            .unwrap()
            .sources
            .contains_key("test")
    );
    app.press("提供商")?;
    app.press("移除")?;
    app.press("确认移除")?;
    app.wait_for_gone("确认移除", Duration::from_secs(5))?;
    app.wait_for("已移除 test，已写入 Agent 的配置不变")?;
    app.wait_for("添加提供商")?;
    drop(listener);
    assert!(
        !Store::load(temp.path())
            .unwrap()
            .sources
            .contains_key("test")
    );
    app.press("模型")?;
    app.wait_for("模型与提供商")?;
    app.press("Agent 配置")?;
    app.press("高级配置")?;
    app.wait_for("编辑 config.toml")?;
    app.press("MCP")?;
    app.wait_for("MCP 服务器")?;
    app.press_window_close("main")?;
    app.answer_dialog(nsh_testing::DialogAnswer::Press("最小化到托盘".into()))?;
    assert!(saved_close() == pica::CloseAction::Tray);
    assert!(!app.window_state("main")?.unwrap().visible);
    app.reopen()?;
    let restored = app.window_state("main")?.unwrap();
    assert!(restored.visible && restored.focused);
    app.press("设置")?;
    app.wait_for("主题")?;
    app.press_window_close("main")?;
    assert!(!app.window_state("main")?.unwrap().visible);
    app.reopen()?;
    assert!(app.window_state("main")?.unwrap().visible);
    drop(app);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    Store::change(temp.path(), |store| {
        let mut source = Source::new(
            plugins::pages()?[0],
            &endpoint,
            "private-test-key".into(),
            "",
        )?;
        source.skip_mcp = true;
        source.skip_library = true;
        for model in ["first", "second"] {
            source.models.insert(model.into(), "test".into());
        }
        store.sources.insert("work".into(), source);
        Ok(String::new())
    })
    .map_err(|err| err.to_string())?;
    let mut timed = test_config();
    timed.clock = nsh_engine::Clock::manual(std::time::SystemTime::UNIX_EPOCH);
    let mut app = nsh_testing::Headless::start(timed).map_err(|err| err.to_string())?;
    app.wait_for("立即同步")?;
    app.fast_forward(Duration::from_secs(301))?;
    app.press("设置")?;
    app.wait_for("自动同步")?;
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    listener.set_nonblocking(false).unwrap();
    let (start, started) = std::sync::mpsc::channel();
    let (resume, paused) = std::sync::mpsc::channel();
    let server = std::thread::spawn(move || {
        use std::io::{BufRead, BufReader, Write};
        for (index, body) in [
            r#"{"data":[{"id":"timed"}]}"#,
            r#"{"data":[{"id":"timed"},{"id":"second"}]}"#,
        ]
        .into_iter()
        .enumerate()
        {
            let (mut stream, _) = listener.accept().unwrap();
            let mut lines = BufReader::new(&stream).lines().map(Result::unwrap);
            assert!(lines.next().unwrap().starts_with("GET /v1/models "));
            lines.take_while(|line| !line.is_empty()).for_each(drop);
            if index == 1 {
                start.send(()).unwrap();
                paused.recv_timeout(Duration::from_secs(20)).unwrap();
            }
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    app.press("1 分钟")?;
    app.fast_forward(Duration::from_secs(61))?;
    app.wait_for("work：已同步 1 个模型、0 个技能、0 个 MCP、0 组提示词")?;
    app.press("启用自动同步")?;
    app.wait_for("偏好已保存")?;
    app.fast_forward(Duration::from_secs(121))?;
    app.press("立即同步")?;
    started
        .recv_timeout(Duration::from_secs(5))
        .map_err(|error| error.to_string())?;
    app.press("模型")?;
    app.type_text("搜索模型、别名或提供商", "timed")?;
    app.press("收藏")?;
    app.wait_for("取消收藏")?;
    app.press("Agent 配置")?;
    app.press("切换")?;
    app.wait_for("使用中")?;
    assert!(std::fs::read_to_string(&config).unwrap().contains("timed"));
    resume.send(()).unwrap();

    app.wait_for("work：已同步 2 个模型、0 个技能、0 个 MCP、0 组提示词")?;
    assert!(
        Store::load(temp.path())
            .unwrap()
            .favorites
            .contains(&("work".into(), "timed".into()))
    );
    server.join().unwrap();
    std::fs::write(&config, "model = 'before'\n").map_err(|error| error.to_string())?;

    drop(app);
    let mut config_ui = test_config();
    config_ui.viewport = nsh_core::Size::new(px(960.), px(720.));
    let mut app = nsh_testing::Headless::start(config_ui).map_err(|err| err.to_string())?;
    app.wait_for("模型与提供商")?;
    app.wait_for("立即同步")?;
    app.press("Agent 配置")?;
    app.wait_for("2 个模型")?;
    app.set_viewport(nsh_core::Size::new(px(390.), px(844.)))?;
    let compact = app
        .screen()
        .layout("role:radio[Gemini CLI]")?
        .ok_or("agent tab missing on the narrow layout")?;
    assert!(
        compact.bounds.size.width.0 <= 64.0,
        "agent tab stays {}px wide on a narrow window",
        compact.bounds.size.width.0
    );
    app.set_viewport(nsh_core::Size::new(px(960.), px(720.)))?;
    app.press("按提供商分组")?;
    app.wait_for("second")?;
    app.press("按提供商分组")?;
    for agent in pica::agents::all().map_err(|err| err.to_string())? {
        use pica::agents::ModelAction;
        select_agent(&mut app, agent.title).map_err(|err| format!("{}: {err}", agent.id))?;
        let action = match agent.model_action() {
            ModelAction::Switch => "切换",
            ModelAction::Add => "添加模型",
            ModelAction::Export => "生成导入文件",
            ModelAction::Manual => "连接信息",
        };
        app.wait_for(action)
            .map_err(|err| format!("{}: {err}", agent.id))?;
        app.press(if agent.model_action() == ModelAction::Manual {
            action
        } else {
            "配置"
        })?;
        app.wait_for("主模型")
            .map_err(|err| format!("{}: {err}", agent.id))?;
        app.wait_for("复制地址")?;
        assert!(!app.shows("private-test-key"), "{}", agent.id);
        if agent.model_action() == ModelAction::Manual {
            app.wait_for("复制模型 ID")?;
        } else if !agent.options().is_empty() {
            app.wait_for("保存并切换")?;
        }
        app.press("返回模型列表")?;
    }
    drop(app);
    customize(temp.path())
}

fn customize(root: &std::path::Path) -> Result<(), String> {
    let start = || {
        let mut config = test_config();
        config.viewport = nsh_core::Size::new(px(960.), px(720.));
        nsh_testing::Headless::start(config).map_err(|err| err.to_string())
    };
    let config = root.join(".codex/config.toml");
    let original = std::fs::read(&config).unwrap();
    let mut app = start()?;
    app.wait_for("模型与提供商")?;
    app.press("Agent 配置")?;
    // Hidden filters and grouping must not leave a blank switcher.
    app.press("按提供商分组")?;
    app.type_text("搜索模型、别名或提供商", "not-a-model")?;
    app.press("设置")?;
    app.press("应用与功能")?;
    app.press("选择 Agent")?;
    app.press("仅保留 Codex")?;
    app.wait_for("已启用 1 个 Agent")?;
    app.type_text("搜索 Agent 名称或 ID", "claude")?;
    app.press("label:Claude Code")?;
    app.wait_for("已启用 2 个 Agent")?;
    app.press("label:Claude Code")?;
    app.wait_for("已启用 1 个 Agent")?;
    app.press("返回应用与功能")?;
    app.press("label:技能管理与自动更新")?;
    assert!(!app.shows("label:技能"));
    app.press("仅切换提供商")?;
    app.wait_for("切换提供商")?;
    let saved = Management::load(root).unwrap();
    assert!(scope::minimal(&saved) && saved.manages("codex") && !saved.manages("claude"));
    app.press_key("Escape")?;
    app.wait_for("界面与语言")?;
    assert!(!app.shows("自动更新已安装技能"));
    app.press("切换提供商")?;
    app.wait_for("2 个模型")?;
    for label in [
        "模型",
        "技能",
        "MCP",
        "提示词",
        "更多 Agent",
        "高级配置",
        "按提供商分组",
        "配置",
    ] {
        assert!(
            !app.shows(&format!("label:{label}")),
            "unexpected action {label}"
        );
    }
    for key in ["mod+1", "mod+4", "mod+5", "mod+6"] {
        app.press_key(key)?;
        app.wait_for("管理提供商")?;
    }
    app.press("管理提供商")?;
    app.wait_for("添加提供商")?;
    app.press("work")?;
    app.wait_for("2 个模型")?;
    drop(app);

    let mut app = start()?;
    app.wait_for("管理提供商")?;
    app.wait_for("2 个模型")?;
    assert_eq!(std::fs::read(&config).unwrap(), original);
    app.press("切换")?;
    app.wait_for("使用中")?;
    assert_ne!(std::fs::read(&config).unwrap(), original);
    app.press("撤销模型切换")?;
    app.wait_for("已撤销模型切换")?;
    assert_eq!(std::fs::read(&config).unwrap(), original);
    app.set_viewport(nsh_core::Size::new(px(390.), px(844.)))?;
    app.press("设置")?;
    app.press("应用与功能")?;
    app.press("启用全部功能")?;
    app.press("选择 Agent")?;
    app.press("label:Claude Code")?;
    app.press("label:Codex")?;
    app.wait_for("仅保留 Claude Code")?;
    app.press("Agent 配置")?;
    app.wait_for("Claude Code")?;
    assert!(!app.shows("更多 Agent"));
    app.press("设置")?;
    app.press("应用与功能")?;
    app.press("选择 Agent")?;
    app.press("启用全部 Agent")?;
    app.press("Agent 配置")?;
    app.wait_for("更多 Agent")?;
    app.wait_for("高级配置")?;
    assert!(Management::load(root).unwrap() == Management::default());
    drop(app);

    // A broken file must not grant access, but the agent picker can repair it.
    let path = root.join(".pica/management.json");
    std::fs::write(&path, "{").unwrap();
    let mut app = start()?;
    app.wait_for("关闭错误")?;
    assert!(!app.shows("label:Agent 配置"));
    app.press("关闭错误")?;
    app.press("设置")?;
    app.wait_for("已启用 0 个 Agent")?;
    app.press("应用与功能")?;
    app.press("选择 Agent")?;
    app.press("启用全部 Agent")?;
    app.wait_for("仅保留 Codex")?;
    app.press("Agent 配置")?;
    app.wait_for("高级配置")?;
    assert!(Management::load(root).unwrap() == Management::default());
    drop(app);

    // Two aliases for the same connection must not both claim to be active.
    saved.save(root).unwrap();
    Store::change(root, |store| {
        let work = store.sources["work"].clone();
        store.sources.insert("duplicate".into(), work);
        Ok(String::new())
    })
    .map_err(|err| err.to_string())?;
    let mut app = start()?;
    app.wait_for("duplicate")?;
    app.press("切换 >> nth=0")?;
    app.wait_for("撤销模型切换")?;
    assert!(!app.shows("使用中"));
    app.wait_for("切换 >> nth=1")?;
    app.press("撤销模型切换")?;
    app.wait_for("已撤销模型切换")?;
    assert_eq!(std::fs::read(&config).unwrap(), original);
    drop(app);

    // Even with no providers, minimal mode opens on the switcher with an add action.
    std::fs::remove_file(root.join(".pica/state.json")).unwrap();
    let mut app = start()?;
    app.wait_for("管理提供商")?;
    app.wait_for("此 Agent 暂无兼容的提供商。")?;
    app.press("添加提供商")?;
    app.wait_for("自动同步提供商资源")?;
    app.press_key("Escape")?;
    app.wait_for("暂无提供商。点击“添加提供商”开始连接。")?;
    app.press_key("Escape")?;
    app.wait_for("管理提供商")?;
    Ok(())
}
