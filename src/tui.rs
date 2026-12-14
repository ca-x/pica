mod inventory;
mod provider;
use anyhow::{Context, Result, ensure};
use crossterm::event::{self, Event, KeyCode::*, KeyEventKind, KeyModifiers};
use pica::{Assignment, SkillBatch, Store, agents, search};
use ratatui::{
    prelude::*,
    widgets::{Block, Paragraph, Tabs, Wrap},
};
use std::{path::Path, process::Command, time::Duration};

const PAGES: [&str; 6] = ["model", "agent", "provider", "skill", "mcp", "prompt"];

impl App<'_> {
    fn hint(&self) -> &'static str {
        match PAGES[self.page] {
            "agent" => self.tr(
                "● 当前  Enter 设为目标  i 详情  e 编辑  Space 多选  b 分配",
                "● Current  Enter Target  i Info  e Edit  Space Mark  b Assign",
            ),
            "provider" => self.tr(
                "n 添加提供商    s 刷新    d 移除    Enter 地址",
                "n Add provider    s Refresh    d Remove    Enter Endpoint",
            ),
            "model" => self.tr(
                "Enter 配置模型    a 选择 Agent    f 收藏    F 只看收藏    s 同步",
                "Enter Configure    a Agent    f Favorite    F Favorites only    s Sync",
            ),
            "skill" => self.tr(
                "[x] 已安装  a 目标  i 详情  Enter 安装/复制/更新  d 移除  Space +多选  b 分配",
                "[x] Installed  a Agent  i Info  Enter Install/copy/update  d Remove  Space +Mark  b Assign",
            ),
            "mcp" => self.tr(
                "Enter 分配    d 移除    a 选择 Agent",
                "Enter Assign    d Remove    a Choose agent",
            ),
            _ => self.tr(
                "Enter 追加到指令文件    a 选择 Agent",
                "Enter Append to instructions    a Choose agent",
            ),
        }
    }
    fn draw(&mut self, frame: &mut Frame) {
        let area = frame.area();
        if area.width < 40 || area.height < 10 {
            frame.render_widget(
                Paragraph::new(self.tr("请放大终端 · q 退出", "Resize terminal · q Quit")),
                area,
            );
            return;
        }
        let compact = area.width < 72;
        let spacing = if area.height < 16 { 1 } else { 2 };
        let [title, tabs, filter, list, hint, footer] = Layout::vertical([
            Constraint::Length(spacing),
            Constraint::Length(spacing),
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(2),
            Constraint::Length(1),
        ])
        .areas(area);
        let mut header = vec![
            "  Pica  ".black().on_cyan().bold(),
            format!("   Agent  {}", self.agent).bold(),
        ];
        if !self.batch.skills.is_empty() || !self.batch.targets.is_empty() {
            header.push(
                format!(
                    "     {} {}  ·  Agent {}    x {}",
                    self.tr("技能", "Skills"),
                    self.batch.skills.len(),
                    self.batch.targets.len(),
                    self.tr("清空", "Clear")
                )
                .yellow(),
            );
        }
        frame.render_widget(Line::from(header), title);
        let labels = if self.english {
            ["Models", "Agents", "Providers", "Skills", "MCP", "Prompts"]
        } else {
            ["模型", "Agent", "提供商", "技能", "MCP", "提示词"]
        };
        let names = labels.iter().enumerate().map(|(idx, name)| {
            if compact && idx != self.page {
                (idx + 1).to_string()
            } else {
                format!("{} {name}", idx + 1)
            }
        });
        frame.render_widget(
            Tabs::new(names)
                .select(self.page)
                .divider(" ")
                .highlight_style(Style::new().cyan().bold().underlined()),
            tabs,
        );
        let query = if self.query.is_empty() && !self.typing {
            self.tr("搜索", "Search")
        } else {
            &self.query
        };
        let star = if self.stars && self.page == 0 {
            "★ "
        } else {
            ""
        };
        let counter = format!(
            "  {star}{} / {}   / ",
            (self.index + 1).min(self.rows.len()),
            self.rows.len()
        );
        let [count, search] = Layout::horizontal([
            Constraint::Length(Line::from(counter.as_str()).width() as u16),
            Constraint::Fill(1),
        ])
        .areas(filter);
        frame.render_widget(counter.cyan(), count);
        let entry = Line::from(format!("{query}{}", if self.typing { "▏" } else { "" }));
        let entry = if entry.width() > search.width as usize {
            entry.right_aligned()
        } else {
            entry
        };
        frame.render_widget(entry.bold(), search);
        let panel = Block::bordered().border_style(if self.typing {
            Style::new().cyan()
        } else {
            Style::new().dark_gray()
        });
        let inside = panel.inner(list);
        frame.render_widget(panel, list);
        let height = inside.height as usize;
        let start = self
            .index
            .saturating_sub(height / 2)
            .min(self.rows.len().saturating_sub(height));
        let kind = PAGES[self.page];
        for (pos, (name, id, detail)) in self.rows.iter().skip(start).take(height).enumerate() {
            let active = start + pos == self.index;
            let key = (name.clone(), id.clone());
            let mark = match kind {
                "model" if self.store.favorites.contains(&key) => " ★ ",
                "skill" if self.inventory.checked.contains(&key) => "[x]",

                "agent" if self.batch.targets.contains(id) => "[x]",
                "agent" if !agents::get(id).is_ok_and(|agent| agent.skills) => "   ",
                "skill" | "agent" => "[ ]",
                _ => "   ",
            };
            let row = Rect::new(inside.x, inside.y + pos as u16, inside.width, 1);
            let style = if active {
                Style::new().black().on_cyan().bold()
            } else {
                Style::default()
            };
            let (source_width, detail_width) = match kind {
                "agent" => (0, 55),
                "skill" if compact => (0, 49),
                "skill" => (19, 40),
                "provider" => (0, 42),
                "prompt" => (32, 0),
                "model" if compact => (33, 0),
                _ => (20, 27),
            };
            let [item, provider, extra] = Layout::horizontal([
                Constraint::Fill(1),
                Constraint::Percentage(source_width),
                Constraint::Percentage(detail_width),
            ])
            .areas(row);
            let meta = if active && kind == "mcp" {
                match self
                    .store
                    .source(name)
                    .context("Missing source")
                    .and_then(|source| source.assignment(self.root, self.agent, kind, id))
                {
                    Ok(Assignment::Available) => self.tr("未分配", "Available"),
                    Ok(Assignment::Assigned) => self.tr("已分配", "Assigned"),
                    Ok(Assignment::Local) => self.tr("本地副本", "Local copy"),
                    Ok(Assignment::UpdateAvailable) => self.tr("可更新", "Update available"),
                    Err(_) => self.tr("不可用", "Unavailable"),
                }
            } else {
                detail
            };
            let pointer = if kind == "skill" && self.batch.skills.contains(&key) {
                "+"
            } else if kind == "agent" && id == self.agent {
                "●"
            } else if active {
                "›"
            } else {
                " "
            };
            frame.render_widget(
                Paragraph::new(format!("{pointer}{mark}  {id}")).style(style),
                item,
            );
            frame.render_widget(
                Paragraph::new(if kind == "provider" {
                    ""
                } else if kind == "skill" && name.is_empty() {
                    self.tr("本地", "Local")
                } else {
                    name
                })
                .style(if active { style } else { style.cyan() }),
                provider,
            );
            frame.render_widget(Paragraph::new(meta).style(style), extra);
        }
        if self.rows.is_empty() {
            frame.render_widget(
                Paragraph::new(if !self.query.is_empty() {
                    self.tr(
                        " 没有匹配项 · Esc 清空搜索",
                        " No results · Esc Clear search",
                    )
                } else if kind == "skill" {
                    self.tr(
                        " 暂无技能 · a 切换 Agent · r 重载",
                        " No skills · a Agent · r Reload",
                    )
                } else if self.store.sources.is_empty() {
                    self.tr(" n 添加提供商", " n Add provider")
                } else {
                    self.tr(" 没有匹配项", " No results")
                }),
                inside,
            );
        }
        let actions = if self.typing {
            self.tr("Enter 保留筛选   Esc 清空", "Enter Keep filter   Esc Clear")
        } else if compact && kind == "skill" {
            self.tr(
                "[x] 已安装 a 目标 i 详情 Enter 操作\nSpace 多选 b 分配 d 移除",
                "[x] Installed a Agent i Info Enter Act\nSpace Mark b Assign d Remove",
            )
        } else {
            self.hint()
        };
        frame.render_widget(
            Paragraph::new(format!("  {actions}"))
                .cyan()
                .wrap(Wrap { trim: false }),
            hint,
        );
        let shortcuts = if self.typing {
            self.tr("  ↑↓ 进入结果列表", "  ↑↓ Browse results")
        } else if compact {
            self.tr(
                " ↑↓移动 Tab切页 /搜索 ?帮助 q退出",
                " ↑↓ Move Tab Page / Find ? Help q Quit",
            )
        } else {
            self.tr(
                "  ↑↓ 选择    Tab 切换    / 搜索    Esc 返回    ? 快捷键    q 退出",
                "  ↑↓ Move    Tab Switch    / Search    Esc Back    ? Help    q Quit",
            )
        };
        frame.render_widget(Paragraph::new(shortcuts).bold(), footer);
        if let Some(form) = &self.form {
            form.draw(self, frame);
        }
        if self.help || !self.message.is_empty() || self.worker.is_some() {
            let message = if self.help {
                format!("{}\n\n{}\n\n{}",self.hint(),self.tr("1–6 切换页面 · j/k 上下 · PgUp/PgDn 翻页 · Home/End 首尾\n/ 输入关键词，Enter 保留筛选，Esc 清空 · r 重载 · n 添加提供商","1–6 Tabs · j/k Move · PgUp/PgDn Page · Home/End Jump\n/ Search · Enter Keep filter · Esc Clear · r Reload · n Add provider"),self.tr("在技能和 Agent 页按空格多选，b 核对并分配，x 清空。\n未勾选 Agent 时使用当前目标。","Space marks skills and agents. Press b to review, x to clear.\nWithout marked agents, the current target is used."))
            } else if self.worker.is_some() {
                if self.form.is_some() {
                    self.tr("连接并保存中…", "Connecting and saving…")
                } else {
                    self.tr("同步中…", "Syncing…")
                }
                .into()
            } else {
                self.message.clone()
            };
            let bottom = if self.worker.is_some() {
                ""
            } else if self.pending.is_some() {
                self.tr(" y 确认 · n 取消 ", " y Confirm · n Cancel ")
            } else {
                " Esc "
            };
            let available = area.inner(Margin::new(2, 1));
            let body = Paragraph::new(message).wrap(Wrap { trim: true });
            let lines = body.line_count(available.width - 2).min(u16::MAX as usize) as u16;
            let height = lines.saturating_add(2).min(available.height);
            let popup = Rect::new(
                available.x,
                available.y + (available.height - height) / 2,
                available.width,
                height,
            );
            let max_scroll = lines.saturating_sub(height - 2);
            self.max_scroll = max_scroll;
            self.scroll = self.scroll.min(max_scroll);
            let mut block = Block::bordered().title_bottom(bottom).cyan();
            if max_scroll > 0 {
                block = block.title(self.tr(" ↑↓ 滚动 ", " ↑↓ Scroll "));
            }
            frame.render_widget(ratatui::widgets::Clear, popup);
            frame.render_widget(body.block(block).scroll((self.scroll, 0)), popup);
        }
    }
    fn edit_agent(&self) -> Result<()> {
        let mut command = Command::new(std::env::current_exe()?);
        command.args(["edit", &self.selected()?.1]);
        ensure!(
            command.status()?.success(),
            self.tr("操作未完成", "Operation failed")
        );
        Ok(())
    }
    fn events(&mut self, terminal: &mut ratatui::DefaultTerminal) -> Result<()> {
        loop {
            let rows = terminal.draw(|frame| self.draw(frame))?.area.height;
            let height = rows.saturating_sub(if rows < 16 { 8 } else { 10 }).max(1);
            if let Some(worker) = self.worker.as_ref() {
                if worker.is_finished() {
                    let result = self
                        .worker
                        .take()
                        .unwrap()
                        .join()
                        .map_err(|_| anyhow::anyhow!("Sync interrupted"))?;
                    self.message = match result {
                        Ok(message) => {
                            if self.form.take().is_some() {
                                self.switch(2);
                            }
                            self.reload()?;
                            message
                        }
                        Err(error) => error.to_string(),
                    };
                } else if event::poll(Duration::from_millis(150))? {
                    event::read()?;
                }
                continue;
            }
            let Event::Key(key) = event::read()? else {
                continue;
            };
            if key.kind == KeyEventKind::Release {
                continue;
            }
            if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == Char('c') {
                break;
            }

            if !self.typing
                && self.message.is_empty()
                && self.pending.is_none()
                && !self.help
                && self.form.is_none()
                && self.page == 1
                && key.code == Char('e')
            {
                ratatui::try_restore()?;
                let result = self.edit_agent();
                crossterm::terminal::enable_raw_mode()?;
                crossterm::execute!(std::io::stdout(), crossterm::terminal::EnterAlternateScreen)?;
                terminal.clear()?;
                self.reload()?;
                self.message = match result {
                    Ok(()) => self.tr("已保存", "Saved").into(),
                    Err(error) => error.to_string(),
                };
                continue;
            }
            match self.key(key.code, height.into()) {
                Ok(false) => break,
                Ok(true) => (),
                Err(error) => self.message = error.to_string(),
            }
        }
        Ok(())
    }
}

pub fn run(root: &Path, english: bool) -> Result<()> {
    let mut app = App::new(root, english)?;
    let mut terminal = ratatui::try_init()?;
    let result = app.events(&mut terminal);
    ratatui::try_restore()?;
    result
}

#[test]
fn keyboard_search_cancel_confirm_and_resize() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    Store::change(root, |store| {
        let mut source = pica::Source::default();
        source
            .skills
            .insert("review".into(), [("SKILL.md".into(), "aGk=".into())].into());
        store.library.insert("owner/repo".into(), source);
        Ok(String::new())
    })?;
    let mut app = App::new(root, true)?;
    for key in [
        Char('4'),
        Char('/'),
        Char('r'),
        Char('e'),
        Enter,
        Char(' '),
        Char('b'),
        Esc,
    ] {
        app.key(key, 12)?;
    }
    assert!(app.batch.targets.is_empty());
    assert!(!root.join(".codex").exists());
    for key in [Char('2'), Char(' '), Down, Char(' '), Char('b'), Char('y')] {
        app.key(key, 12)?;
    }
    for agent in ["codex", "claude"] {
        assert_eq!(pica::local(root, agent)?, ["review"]);
    }
    for (width, height) in [(1, 1), (40, 10), (96, 30)] {
        let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(width, height))?;
        terminal.draw(|frame| app.draw(frame))?;
    }
    Ok(())
}
#[test]
fn compact_navigation_and_dialog_focus() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut app = App::new(temp.path(), true)?;
    let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(40, 10))?;
    app.key(Char('6'), 2)?;
    terminal.draw(|frame| app.draw(frame))?;
    let screen = || {
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
    };
    assert!(screen().contains("6 Prompts") && screen().contains("q Quit"));
    app.key(Char('/'), 2)?;
    app.query = "长搜索词".repeat(20);
    terminal.draw(|frame| app.draw(frame))?;
    assert!(
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .any(|cell| cell.symbol() == "▏")
    );
    app.key(Down, 2)?;
    assert!(!app.typing && !app.query.is_empty());
    app.key(Esc, 2)?;
    app.key(Char('?'), 2)?;
    terminal.draw(|frame| app.draw(frame))?;
    app.key(End, 2)?;
    assert!(app.help && app.scroll > 0);
    app.key(Esc, 2)?;
    app.message = "Saved".into();
    app.key(Char('d'), 2)?;
    assert!(!app.help && app.scroll == 0 && app.message.is_empty());
    Ok(())
}

type Row = (String, String, String);

enum Pending {
    Files(Vec<agents::Change>),
    Skill(&'static str),
    Remove,
    Copy(&'static str, String),
    Batch(SkillBatch),
}

struct App<'home> {
    root: &'home Path,
    english: bool,
    store: Store,
    models: Vec<search::Model>,
    page: usize,
    agent: &'static str,
    query: String,
    typing: bool,
    stars: bool,
    rows: Vec<Row>,
    index: usize,
    batch: SkillBatch,
    message: String,
    scroll: u16,
    max_scroll: u16,
    pending: Option<Pending>,
    help: bool,
    form: Option<provider::Form>,
    inventory: inventory::Inventory,
    return_page: usize,
    worker: Option<std::thread::JoinHandle<Result<String>>>,
}

impl<'home> App<'home> {
    fn new(root: &'home Path, english: bool) -> Result<Self> {
        agents::all()?;
        let mut app = Self {
            root,
            english,
            store: Store::default(),
            models: vec![],
            page: 0,
            agent: "codex",
            query: String::new(),
            typing: false,
            stars: false,
            rows: vec![],
            index: 0,
            batch: SkillBatch::default(),
            message: String::new(),
            scroll: 0,
            max_scroll: 0,
            pending: None,
            help: false,
            form: None,
            inventory: Default::default(),
            return_page: 0,
            worker: None,
        };
        app.reload()?;
        if app.store.sources.is_empty() {
            app.switch(2);
        }
        Ok(app)
    }
    fn tr(&self, zh: &'static str, en: &'static str) -> &'static str {
        if self.english { en } else { zh }
    }
    fn reload(&mut self) -> Result<()> {
        let previous = self.rows.get(self.index).cloned();
        self.store = Store::load(self.root)?;
        self.models = search::index(&self.store);
        self.scan()?;
        if self.page == 3 {
            self.scan_skills();
        }
        self.filter();
        if let Some((name, id, _)) = previous
            && let Some(pos) = self
                .rows
                .iter()
                .position(|row| row.0 == name && row.1 == id)
        {
            self.index = pos;
        }
        Ok(())
    }
    fn switch(&mut self, page: usize) {
        if self.page != 1 {
            self.return_page = self.page;
        }
        self.page = page % PAGES.len();
        if self.page == 3 {
            self.scan_skills();
        }
        self.query.clear();
        self.index = 0;
        self.filter();
    }
    fn filter(&mut self) {
        self.rows.clear();
        let query = self.query.to_lowercase();
        let matches = |label: &str| {
            query
                .split_whitespace()
                .all(|word| label.to_lowercase().contains(word))
        };
        match PAGES[self.page] {
            "model" => {
                for idx in search::find(&self.models, &query, "", "") {
                    let model = &self.models[idx];
                    if !self.stars || model.favorite {
                        self.rows.push((
                            model.source.clone(),
                            model.id.clone(),
                            model.vendor.clone(),
                        ));
                    }
                }
            }
            "agent" | "skill" => {
                let rows = if self.page == 1 {
                    &self.inventory.agents
                } else {
                    &self.inventory.skills
                };
                self.rows.extend(
                    rows.iter()
                        .filter(|(name, id, detail)| matches(&format!("{name} {id} {detail}")))
                        .cloned(),
                );
            }
            kind => {
                for (name, source) in self.store.sources.iter() {
                    if kind == "provider" {
                        if matches(name) {
                            self.rows.push((
                                name.clone(),
                                name.clone(),
                                format!("{} · {}", source.kind, source.models.len()),
                            ));
                        }
                        continue;
                    }
                    let names: Box<dyn Iterator<Item = &String> + '_> = match kind {
                        "mcp" => Box::new(source.mcp.keys()),
                        _ => Box::new(source.prompts.keys()),
                    };
                    for id in names.filter(|id| matches(&format!("{name} {id}"))) {
                        self.rows.push((name.clone(), id.clone(), String::new()));
                    }
                }
            }
        }
        self.index = self.index.min(self.rows.len().saturating_sub(1));
    }
    fn selected(&self) -> Result<Row> {
        self.rows
            .get(self.index)
            .cloned()
            .context(self.tr("没有选中项", "Nothing selected"))
    }
    fn plan(&mut self, remove: bool) -> Result<()> {
        let (source, id, _) = self.selected()?;
        let mut kind = PAGES[self.page];
        if kind == "agent" {
            self.agent = agents::get(&id)?.id;
            self.scan()?;
            self.switch(self.return_page);
            return Ok(());
        }
        if kind == "skill" && source.is_empty() {
            ensure!(!remove, self.tr("保留本地副本", "Local copy protected"));
            let owners = &self.inventory.local[&id];
            if owners.contains(&self.agent) {
                self.message = format!(
                    "{id} · {}\n{}",
                    owners.join(", "),
                    self.root
                        .join(agents::get(self.agent)?.skill_dir()?)
                        .join("skills")
                        .join(&id)
                        .display()
                );
            } else {
                ensure!(
                    agents::get(self.agent)?.skills,
                    self.tr("不支持技能", "Skills not supported")
                );
                self.message = format!(
                    "{} {id} · {} → {}",
                    self.tr("复制", "Copy"),
                    owners[0],
                    self.agent
                );
                self.pending = Some(Pending::Copy(owners[0], id));
            }
            return Ok(());
        }
        let provider = self.store.source(&source).context("Missing source")?;
        let mut detail = String::new();
        let action = match kind {
            "provider" => {
                if !remove {
                    self.message = format!("{} · {}", provider.url, provider.kind);
                    return Ok(());
                }
                self.message = format!("{} {source}?", self.tr("移除提供商", "Remove provider"));
                self.pending = Some(Pending::Remove);
                return Ok(());
            }
            "skill" => {
                kind = match (
                    provider.assignment(self.root, self.agent, kind, &id)?,
                    remove,
                ) {
                    (Assignment::Available, false) => "skill",
                    (Assignment::UpdateAvailable, false) => "update-skill",
                    (Assignment::Assigned | Assignment::UpdateAvailable, true) => "remove-skill",
                    (Assignment::Local, _) => {
                        anyhow::bail!(self.tr("保留本地副本", "Local copy protected"))
                    }
                    _ => anyhow::bail!(self.tr("无需更改", "No change needed")),
                };
                Pending::Skill(kind)
            }
            _ => {
                if remove {
                    kind = "remove-mcp";
                }
                let files = provider.changes(self.root, self.agent, kind, &id)?;
                if kind == "model" {
                    detail = agents::get(self.agent)?.model_endpoint(provider)?;
                }
                for (path, _, _) in &files {
                    detail.push_str(&format!("\n{}", path.display()));
                }
                Pending::Files(files)
            }
        };
        self.message = format!("{kind} · {source}/{id} → {}\n{detail}", self.agent);
        self.pending = Some(action);
        Ok(())
    }
    fn confirm(&mut self, action: Pending) -> Result<()> {
        let done = self.tr("已保存", "Saved");
        self.message = match action {
            Pending::Copy(from, id) => pica::copy_skill(self.root, from, self.agent, &id)?,
            Pending::Batch(batch) => {
                let report = batch.install(self.root, &self.store, self.english)?;
                self.batch = SkillBatch::default();
                report
            }
            Pending::Files(files) => {
                agents::save_all(&files)?;
                done.into()
            }
            Pending::Skill(kind) => {
                let (name, id, _) = self.selected()?;
                self.store
                    .source(&name)
                    .context("Missing source")?
                    .apply(self.root, self.agent, kind, &id)?;
                done.into()
            }
            Pending::Remove => {
                let (name, _, _) = self.selected()?;
                Store::change(self.root, |store| store.remove(&name))?;
                done.into()
            }
        };
        self.reload()
    }
    fn key(&mut self, key: event::KeyCode, height: usize) -> Result<bool> {
        if self.help || !self.message.is_empty() {
            let limit = self.max_scroll;
            let offset = self.scroll.min(limit);
            match key {
                Up | Char('k') => self.scroll = offset.saturating_sub(1),
                Down | Char('j') => self.scroll = offset.saturating_add(1).min(limit),
                Home => self.scroll = 0,
                End => self.scroll = limit,
                _ => {
                    self.scroll = 0;
                    if self.pending.is_none() {
                        self.help = false;
                        self.message.clear();
                        return Ok(true);
                    }
                }
            }
            if matches!(key, Up | Down | Char('j' | 'k') | Home | End) {
                return Ok(true);
            }
        }
        if self.pending.is_some() {
            if matches!(key, Char('y') | Char('n') | Esc) {
                self.message.clear();
                if let Some(action) = self.pending.take()
                    && key == Char('y')
                {
                    self.confirm(action)?;
                }
            }
            return Ok(true);
        }
        if self.form.is_some() {
            self.provider_key(key)?;
            return Ok(true);
        }
        if self.typing {
            match key {
                Char(ch) => self.query.push(ch),
                Backspace => {
                    self.query.pop();
                }
                Esc => {
                    self.query.clear();
                    self.typing = false;
                }
                Enter | Down | Up => {
                    self.typing = false;
                    return Ok(true);
                }
                _ => return Ok(true),
            }
            self.index = 0;
            self.filter();
            return Ok(true);
        }
        self.message.clear();
        let last = self.rows.len().saturating_sub(1);
        let kind = PAGES[self.page];
        match key {
            Char('n') => self.form = Some(provider::Form::new()?),
            Char('q') => return Ok(false),
            Char('?') => self.help = true,
            Char('/') => self.typing = true,
            Esc => {
                self.query.clear();
                self.filter();
            }
            Char('1'..='6') => {
                if let Char(digit) = key {
                    self.switch(digit as usize - '1' as usize);
                }
            }
            Char('i') => {
                let (name, id, detail) = self.selected()?;
                self.message = format!("{id}\n{name}\n{detail}");
                if kind == "agent" {
                    let agent = agents::get(&id)?;
                    for i in 0..agent.files.len() {
                        let path = agent.path(self.root, i)?;
                        let mark = if path.is_file() { "[x]" } else { "[ ]" };
                        self.message
                            .push_str(&format!("\n{mark} {}", path.display()));
                    }
                }
            }
            Char('a') => self.switch(1),
            Tab | Right => self.switch(self.page + 1),
            BackTab | Left => self.switch(self.page + 5),
            Up | Char('k') => self.index = self.index.saturating_sub(1),
            Down | Char('j') => self.index = (self.index + 1).min(last),
            Home => self.index = 0,
            End => self.index = last,
            PageDown => self.index = (self.index + height).min(last),
            PageUp => self.index = self.index.saturating_sub(height),
            Char('F') if kind == "model" => {
                self.stars = !self.stars;
                self.index = 0;
                self.filter();
            }
            Char('f') if kind == "model" => {
                let row = self.selected()?;
                Store::change(self.root, |store| {
                    store.favorite(
                        &row.0,
                        &row.1,
                        !store.favorites.contains(&(row.0.clone(), row.1.clone())),
                    )
                })?;
                self.reload()?;
                if let Some(index) = self.rows.iter().position(|item| item == &row) {
                    self.index = index;
                }
            }
            Char(' ') if matches!(kind, "agent" | "skill") => {
                let (name, id, _) = self.selected()?;
                if kind == "agent" {
                    ensure!(
                        agents::get(&id)?.skills,
                        self.tr("不支持技能", "Skills not supported")
                    );
                    if !self.batch.targets.remove(&id) {
                        self.batch.targets.insert(id);
                    }
                } else if name.is_empty() {
                    self.message = self
                        .tr(
                            "本地技能请按 Enter 查看或复制",
                            "Press Enter to inspect or copy a local skill",
                        )
                        .into();
                } else if !self.batch.skills.remove(&(name.clone(), id.clone())) {
                    self.batch.skills.insert((name, id));
                }
            }
            Char('x') => self.batch = SkillBatch::default(),
            Char('b') => {
                ensure!(
                    !self.batch.skills.is_empty(),
                    self.tr("请在技能页按空格勾选", "Mark skills with Space on tab 4")
                );
                let mut batch = self.batch.clone();
                if batch.targets.is_empty() {
                    batch.targets.insert(self.agent.into());
                }
                self.message = format!(
                    "{}\n{}",
                    self.tr("仅安装未分配的技能", "Install missing skills only"),
                    batch.summary()
                );
                self.pending = Some(Pending::Batch(batch));
            }
            Char('d') if matches!(kind, "provider" | "skill" | "mcp") => self.plan(true)?,
            Enter => self.plan(false)?,
            Char('r') => self.reload()?,
            Char('s') => {
                let root = self.root.to_owned();
                let name = if kind == "provider" {
                    Some(self.selected()?.0)
                } else {
                    None
                };
                self.worker = Some(std::thread::spawn(move || {
                    Store::change(&root, |store| match name {
                        Some(name) => store.refresh_source(&name),
                        None => store.sync(),
                    })
                }));
            }
            _ => (),
        }
        Ok(true)
    }
}

#[test]
fn local_skills_follow_target_without_providers() -> Result<()> {
    let home = tempfile::tempdir()?;
    let root = home.path();
    let dir = root.join(".codex/skills/review");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("SKILL.md"), "local")?;
    std::fs::write(root.join(".codex/config.toml"), "model = 'my-model'")?;
    let mut app = App::new(root, true)?;
    app.key(Char('4'), 10)?;
    let key = (String::new(), "review".to_string());
    assert!(app.inventory.checked.contains(&key));
    assert!(app.selected()?.2.contains("codex"));
    assert!(app.key(Char('d'), 10).is_err());
    app.key(Char('a'), 10)?;
    assert!(app.selected()?.2.contains("my-model"));
    app.key(Down, 10)?;
    app.key(Enter, 10)?;
    assert_eq!((app.page, app.agent), (3, "claude"));
    assert!(!app.inventory.checked.contains(&key));
    for code in [Enter, Esc, Enter, Char('y')] {
        app.key(code, 10)?;
    }
    assert!(app.inventory.checked.contains(&key));
    assert_eq!(pica::local(root, "claude")?, ["review"]);
    Ok(())
}

#[test]
fn provider_picker_masks_input_and_keeps_focus() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut app = App::new(temp.path(), true)?;
    let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(40, 10))?;
    for code in [
        Char('n'),
        Char('1'),
        Char('2'),
        Enter,
        Char('q'),
        Enter,
        Enter,
        Char('e'),
        Char('n'),
        Char('3'),
    ] {
        assert!(app.key(code, 2)?);
    }
    terminal.draw(|frame| app.draw(frame))?;
    let screen = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(screen.contains("•••") && !screen.contains("en3"));
    app.key(Esc, 2)?;
    assert!(app.form.is_none() && app.store.sources.is_empty());
    assert!(!temp.path().join(".pica/state.json").exists());
    Ok(())
}
