mod inventory;
mod provider;
mod selection;
use anyhow::{Context, Result, ensure};
use crossterm::event::{self, Event, KeyCode::*, KeyEvent, KeyEventKind, KeyModifiers};
use pica::plugins::codex::{RestartError, StaleCatalog};
use pica::{Assignment, SkillBatch, Store, agents, search, updates};
use ratatui::{
    prelude::*,
    widgets::{
        Block, Cell, Clear, List, ListItem, ListState, Paragraph, Row as TableRow, Scrollbar,
        ScrollbarOrientation, ScrollbarState, Table, TableState, Tabs, Wrap,
    },
};
use std::{
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

const PAGES: [&str; 6] = ["model", "agent", "provider", "skill", "mcp", "prompt"];

const ACCENT: Color = Color::Cyan;
const MUTED: Color = Color::DarkGray;

fn accent_style() -> Style {
    Style::new().fg(ACCENT)
}

fn muted_style() -> Style {
    Style::new().fg(MUTED)
}

fn selected_style() -> Style {
    Style::new().add_modifier(ratatui::style::Modifier::REVERSED | ratatui::style::Modifier::BOLD)
}

fn too_small(area: Rect) -> bool {
    area.width < 40 || area.height < 10
}

fn command_modifiers(key: KeyEvent) -> bool {
    key.modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
}

fn delete_word(value: &mut String) {
    let trimmed = value.trim_end();
    value.truncate(
        trimmed
            .rfind(char::is_whitespace)
            .map_or(0, |index| index + 1),
    );
}

// Preview only known model fields and sanitized URLs. Arbitrary environment
// values, headers and command arguments can carry credentials.
fn preview_line(line: &str) -> String {
    let line = line.trim();
    let Some((name, value)) = line.split_once(['=', ':']) else {
        return if line
            .chars()
            .all(|ch| matches!(ch, '{' | '}' | '[' | ']' | ','))
        {
            line.to_owned()
        } else {
            "••••".into()
        };
    };
    let name = name.trim().trim_matches(['"', '\'']);
    if name.is_empty()
        || !name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'))
    {
        return "••••".into();
    }
    let value = value.trim().trim_end_matches(',').trim_matches(['"', '\'']);
    if matches!(
        name,
        "base_url" | "baseURL" | "url" | "apiBase" | "GOOGLE_GEMINI_BASE_URL"
    ) && let Ok(mut url) = reqwest::Url::parse(value)
        && matches!(url.scheme(), "http" | "https")
    {
        let _ = url.set_username("");
        let _ = url.set_password(None);
        url.set_query(None);
        url.set_fragment(None);
        return format!("{name}: {url}");
    }
    if matches!(name, "model" | "model_provider" | "GEMINI_MODEL")
        && value
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_' | '/' | '.' | ':'))
    {
        return format!("{name}: {value}");
    }
    if matches!(value, "{" | "[" | "}" | "]") {
        return format!("{name}: {value}");
    }
    format!("{name}: ••••")
}

// Keep the confirmation scroll gate useful even for gateways with thousands of
// entries. Only collapse the known picker field, never the actual pending bytes.
fn picker_preview(adapter: &str, path: &Path, data: &[u8]) -> Option<(usize, Vec<u8>)> {
    use serde_json::Value;
    if adapter == "codex" && path.ends_with("pica-model-catalog.json") {
        #[derive(serde::Deserialize)]
        struct Catalog {
            models: Vec<serde::de::IgnoredAny>,
        }
        let catalog: Catalog = serde_json::from_slice(data).ok()?;
        return Some((catalog.models.len(), Vec::new()));
    }
    let pointer = match adapter {
        "opencode" => "/provider/pica/models",
        "openclaw" => "/models/providers/pica/models",
        "pi" | "qoder" | "qwen" | "omp" | "mothx" | "crush" | "hermes" => "/providers/pica/models",
        "cline" => "/providers/openai-compatible/models",
        "agy" => "/models/list",
        "copilot" => "/models",
        "claude-desktop" => "/inferenceModels",
        "dsh" if path.ends_with("cordis.patch.yml") => "/config/providers/pica/models",
        _ => return None,
    };
    let yaml = path
        .extension()
        .is_some_and(|ext| ext == "yaml" || ext == "yml");
    let mut doc: Value = if yaml {
        serde_yaml::from_slice(data).ok()?
    } else {
        serde_json::from_slice(data).ok()?
    };
    let root = if adapter == "dsh" {
        doc.as_array_mut()?
            .iter_mut()
            .find(|row| row["id"] == "llm-pi-ai")?
    } else {
        &mut doc
    };
    let field = root.pointer_mut(pointer)?;
    let count = match field {
        Value::Array(items) => items.len(),
        Value::Object(items) => items.len(),
        _ => return None,
    };
    *field = Value::Null;
    let rest = if yaml {
        serde_yaml::to_string(&doc).ok()?.into_bytes()
    } else {
        serde_json::to_vec_pretty(&doc).ok()?
    };
    Some((count, rest))
}

fn preview_changes(files: &[agents::Change], adapter: &str) -> String {
    use std::fmt::Write as _;
    let mut diff = String::new();
    for (path, before, after) in files {
        let _ = writeln!(diff, "\n{}", path.display());
        let old = picker_preview(adapter, path, before);
        let new = picker_preview(adapter, path, after);
        let (before, after) = match (&old, &new) {
            (old, Some((count, rest)))
                if adapter == "codex"
                    || *count > 8
                    || old.as_ref().is_some_and(|(n, _)| *n > 8) =>
            {
                let _ = writeln!(
                    diff,
                    "  models: {} → {count}",
                    old.as_ref().map_or(0, |(n, _)| *n)
                );
                (old.as_ref().map_or(before, |(_, bytes)| bytes), rest)
            }
            _ => (before, after),
        };
        let before = String::from_utf8_lossy(before);
        let after = String::from_utf8_lossy(after);
        let before: Vec<_> = before.lines().collect();
        let after: Vec<_> = after.lines().collect();
        let prefix = before
            .iter()
            .zip(&after)
            .take_while(|(a, b)| a == b)
            .count();
        let suffix = before[prefix..]
            .iter()
            .rev()
            .zip(after[prefix..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        for (lines, prefix_marker) in [(&before, '-'), (&after, '+')] {
            for line in &lines[prefix..lines.len() - suffix] {
                let _ = writeln!(diff, "{prefix_marker} {}", preview_line(line));
            }
        }
    }
    diff
}

impl App<'_> {
    fn page_keys(&self) -> Vec<(&'static str, &'static str)> {
        let tr = |zh, en| self.tr(zh, en);
        match PAGES[self.page] {
            "agent" if self.picker.is_some() => vec![
                ("Enter", tr("选目标", "Choose")),
                ("Esc", tr("返回", "Back")),
            ],
            "agent" if self.selection.multi() => vec![
                ("Space", tr("勾选", "Mark")),
                ("b", tr("预览", "Review")),
                ("Esc", tr("返回", "Back")),
                ("A", tr("全选", "Select all")),
                ("I", tr("反选", "Invert")),
                ("x", tr("清除选择", "Clear selection")),
            ],
            "agent" => vec![
                ("Enter", tr("设置", "Settings")),
                ("i", tr("详情", "Info")),
                ("e", tr("编辑", "Edit")),
                ("t", tr("思考等级", "Thinking")),
                ("m", tr("多目标技能", "Multi-agent skills")),
                ("F", tr("只看已检测", "Detected only")),
            ],
            "provider" => vec![
                ("n", tr("添加", "Add")),
                ("s", tr("刷新", "Refresh")),
                ("d", tr("移除", "Remove")),
                ("Enter", tr("地址", "Endpoint")),
            ],
            "model" => vec![
                ("Enter", tr("配置", "Apply")),
                ("@", tr("快速应用", "Quick apply")),
                ("a", tr("目标", "Agent")),
                ("f", tr("收藏", "Star")),
                ("F", tr("只看收藏", "Starred only")),
                ("Space", tr("勾选", "Mark")),
                ("A", tr("全选", "Select all")),
                ("I", tr("反选", "Invert")),
                ("x", tr("清除选择", "Clear selection")),
            ],
            "skill" => vec![
                ("Space", tr("勾选", "Mark")),
                (
                    "b",
                    if self.selection.multi() {
                        tr("选目标", "Choose agents")
                    } else {
                        tr("预览", "Review")
                    },
                ),
                ("a", tr("目标", "Agent")),
                ("u", tr("自动更新", "Auto-update")),
                ("i", tr("详情", "Info")),
                ("m", tr("切换多目标", "Toggle multi-agent")),
                ("Enter", tr("操作", "Action")),
                ("d", tr("暂存移除", "Stage removal")),
                ("@", tr("快速应用", "Quick apply")),
                ("A", tr("全选", "Select all")),
                ("I", tr("反选", "Invert")),
                ("x", tr("清除选择或改动", "Clear selection or changes")),
            ],
            "mcp" => vec![
                ("Enter", tr("分配", "Assign")),
                ("d", tr("移除", "Remove")),
                ("a", tr("目标", "Agent")),
                ("i", tr("详情", "Info")),
            ],
            _ => vec![
                ("Enter", tr("追加", "Append")),
                ("a", tr("目标", "Agent")),
                ("i", tr("详情", "Info")),
            ],
        }
    }

    fn search_keys(&self) -> [(&'static str, &'static str); 3] {
        [
            (
                "Enter",
                if self.picker.is_some() {
                    self.tr("选目标", "Choose")
                } else {
                    self.tr("保留筛选", "Keep filter")
                },
            ),
            ("Ctrl+U", self.tr("清空", "Clear")),
            ("Ctrl+W", self.tr("删词", "Delete word")),
        ]
    }

    fn help_lines(&self) -> Text<'static> {
        let global = [
            ("↑↓ / j k", self.tr("移动", "Move")),
            ("Tab / 1–6", self.tr("切换页面", "Switch page")),
            ("/", self.tr("搜索", "Search")),
            (
                "Esc",
                self.tr("关闭、返回或清空搜索", "Close, go back or clear search"),
            ),
            ("PgUp / PgDn", self.tr("翻页", "Page up or down")),
            ("Home / End", self.tr("跳首尾", "Jump to start or end")),
            ("r", self.tr("重载", "Reload")),
            ("L", self.tr("切换语言", "Switch language")),
            ("q", self.tr("退出", "Quit")),
        ];
        let mut lines = vec![Line::from(self.tr("全局", "Global")).bold()];
        for (key, label) in global {
            lines.push(Line::from(vec![
                Span::styled(format!("{key:<13}"), accent_style()),
                Span::raw(label),
            ]));
        }
        lines.push(Line::default());
        lines.push(Line::from(self.tr("本页", "This page")).bold());
        for (key, label) in self.page_keys() {
            lines.push(Line::from(vec![
                Span::styled(format!("{key:<13}"), accent_style()),
                Span::raw(label),
            ]));
        }
        Text::from(lines)
    }

    fn shortcut_line(
        keys: impl IntoIterator<Item = (&'static str, &'static str)>,
    ) -> Line<'static> {
        let mut parts = Vec::new();
        for (key, label) in keys {
            parts.extend([
                Span::raw("  "),
                Span::styled(
                    key,
                    accent_style().add_modifier(ratatui::style::Modifier::BOLD),
                ),
                Span::raw(format!(" {label}")),
            ]);
        }
        Line::from(parts)
    }

    fn table_widths(&self, width: u16) -> Vec<Constraint> {
        match PAGES[self.page] {
            "agent" => vec![
                Constraint::Fill(1),
                Constraint::Length((width / 5).min(16)),
                Constraint::Length((width / 2).min(48)),
            ],
            "provider" => vec![Constraint::Fill(1), Constraint::Length((width / 2).min(48))],
            "model" => vec![
                Constraint::Fill(1),
                Constraint::Length((width / 4).min(22)),
                Constraint::Length(if width < 60 { 0 } else { (width / 5).min(22) }),
            ],
            "skill" => vec![
                Constraint::Fill(1),
                Constraint::Length(if width < 60 { 0 } else { (width / 6).min(22) }),
                Constraint::Length((width / 2).min(66)),
            ],
            "prompt" => vec![Constraint::Fill(1), Constraint::Length((width / 3).min(25))],
            _ => vec![
                Constraint::Fill(1),
                Constraint::Length((width / 4).min(25)),
                Constraint::Length((width / 4).min(28)),
            ],
        }
    }

    fn is_current_model(&self, provider: &str, model: &str) -> bool {
        self.inventory
            .current_model
            .as_ref()
            .is_some_and(|(source, current)| {
                current == model && source.as_deref().is_none_or(|source| source == provider)
            })
    }

    fn draw(&mut self, frame: &mut Frame) {
        let area = frame.area();
        if too_small(area) {
            frame.render_widget(
                Paragraph::new(self.tr(
                    "终端至少需要 40×10 · 请放大 · q 退出",
                    "Terminal needs 40×10 · Resize · q Quit",
                )),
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
        let mut agent_header = format!("   {}  {}", self.tr("Agent", "Agent"), self.agent);
        if let Some(level) = self.inventory.thinking.get(self.agent) {
            agent_header.push_str(&format!(
                " · {} {}",
                self.tr("思考", "Thinking"),
                self.thinking_label(level.as_deref())
            ));
        }
        let mut header = vec![
            Span::styled("  Pica  ", selected_style()),
            agent_header.bold(),
        ];
        if self.picker.is_some() {
            let page = match PAGES[self.return_page] {
                "model" => self.tr("模型", "Models"),
                "provider" => self.tr("提供商", "Providers"),
                "skill" => self.tr("技能", "Skills"),
                "mcp" => "MCP",
                _ => self.tr("提示词", "Prompts"),
            };
            let prompt = if self.english {
                format!("Choose Agent for {page} · Esc Back")
            } else {
                format!("为{page}选择 Agent · Esc 返回")
            };
            header.truncate(1);
            header.push(prompt.bold());
        } else if self.page == 0 && !self.marked_models.is_empty() {
            header.push(
                format!(
                    "   +{}   f {}   x {}",
                    self.marked_models.len(),
                    self.tr("批量收藏", "Favorites"),
                    self.tr("清空", "Clear")
                )
                .yellow(),
            );
        } else if self.selection.multi() && matches!(self.page, 1 | 3) {
            let batch = &self.selection.batch;
            header.truncate(1);
            header.push(
                format!(
                    " {} {} · {} {} · {} {}",
                    self.tr("多目标", "Multi"),
                    if self.page == 3 { "1/2" } else { "2/2" },
                    self.tr("技能", "Skills"),
                    batch.skills.len(),
                    self.tr("目标", "Agents"),
                    batch.targets.len()
                )
                .yellow(),
            );
        } else if self.page == 3 {
            let (add, remove) = self
                .draft()
                .map_or((0, 0), |draft| (draft.add.len(), draft.remove.len()));
            header.push(
                format!(
                    "  {} {}  +{add} -{remove}  {} {}",
                    self.tr("已装", "Installed"),
                    self.inventory.installed_count,
                    self.tr("自动更新", "Auto-update"),
                    if self.auto_update {
                        self.tr("开", "On")
                    } else {
                        self.tr("关", "Off")
                    }
                )
                .yellow(),
            );
        }
        if self.page == 0
            && !compact
            && let Some((source, model)) = &self.inventory.current_model
        {
            let label = source
                .as_ref()
                .map_or_else(|| model.clone(), |source| format!("{source}/{model}"));
            header.push(Span::raw(format!(
                "   {} {label}",
                self.tr("当前模型", "Current model")
            )));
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
                .highlight_style(accent_style().add_modifier(
                    ratatui::style::Modifier::BOLD | ratatui::style::Modifier::UNDERLINED,
                )),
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
            "{star}{} / {}",
            (self.index + 1).min(self.rows.len()),
            self.rows.len()
        );
        let [prefix, search, count] = Layout::horizontal([
            Constraint::Length(3),
            Constraint::Fill(1),
            Constraint::Length((Line::from(counter.as_str()).width() + 1) as u16),
        ])
        .areas(filter);
        frame.render_widget(Paragraph::new(" / ").style(accent_style()), prefix);
        frame.render_widget(Paragraph::new(counter).right_aligned(), count);
        let entry = Line::from(format!("{query}{}", if self.typing { "▏" } else { "" }));
        let entry = if entry.width() > search.width as usize {
            entry.right_aligned()
        } else {
            entry
        };
        frame.render_widget(entry.bold(), search);
        let panel = Block::bordered().border_style(if self.typing {
            accent_style()
        } else {
            muted_style()
        });
        let inner = panel.inner(list);
        let kind = PAGES[self.page];
        let labels: Vec<&str> = match kind {
            "model" => vec![
                self.tr("模型", "Model"),
                self.tr("提供商", "Provider"),
                self.tr("厂商", "Vendor"),
            ],
            "agent" => vec![
                self.tr("Agent", "Agent"),
                self.tr("思考等级", "Thinking level"),
                if self.detected_only {
                    self.tr("仅已检测", "Detected only")
                } else {
                    self.tr("状态", "Status")
                },
            ],
            "provider" => vec![
                self.tr("提供商", "Provider"),
                self.tr("协议 / 模型数", "Protocol / Models"),
            ],
            "skill" => vec![
                self.tr("技能", "Skill"),
                self.tr("提供商", "Provider"),
                self.tr("状态与说明", "Status and description"),
            ],
            "mcp" => vec![
                "MCP",
                self.tr("提供商", "Provider"),
                self.tr("状态", "Status"),
            ],
            _ => vec![self.tr("提示词", "Prompt"), self.tr("提供商", "Provider")],
        };
        let header = TableRow::new(labels.into_iter().enumerate().map(|(index, label)| {
            Cell::from(if index == 0 {
                format!("      {label}")
            } else {
                label.to_owned()
            })
        }))
        .style(accent_style().add_modifier(ratatui::style::Modifier::BOLD));
        let height = inner.height.saturating_sub(1) as usize;
        let start = self
            .index
            .saturating_sub(height / 2)
            .min(self.rows.len().saturating_sub(height));
        let rows: Vec<TableRow> = self
            .rows
            .iter()
            .skip(start)
            .take(height)
            .enumerate()
            .map(|(pos, (name, id, detail))| {
                let active = start + pos == self.index;
                let key = (name.clone(), id.clone());
                let (change, skill_mark) = if kind == "skill" {
                    self.skill_mark(&key)
                } else {
                    (" ", "")
                };
                let mark = match kind {
                    "model" if self.store.favorites.contains(&key) => " ★ ",
                    "skill" => skill_mark,
                    "agent"
                        if self.selection.multi() && self.selection.batch.targets.contains(id) =>
                    {
                        "[x]"
                    }
                    "agent" if self.selection.multi() => "[ ]",
                    _ => "   ",
                };
                let meta = if active && kind == "mcp" {
                    match self
                        .store
                        .source(name)
                        .context(self.tr("提供商不存在", "Provider unavailable"))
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
                let pointer = match kind {
                    "skill" if change != " " => change,
                    "model" if self.marked_models.contains(&key) => "+",
                    "agent" if !self.selection.multi() && id == self.agent => "●",
                    _ if active => "›",
                    _ => " ",
                };
                let current = if kind == "model" && self.is_current_model(name, id) {
                    "●"
                } else {
                    " "
                };
                let item = format!("{pointer}{mark}{current} {id}");
                let middle = if kind == "agent" {
                    self.inventory
                        .thinking
                        .get(id.as_str())
                        .map_or_else(String::new, |level| self.thinking_label(level.as_deref()))
                } else if kind == "skill" && name.is_empty() {
                    self.tr("本地", "Local").to_owned()
                } else {
                    name.clone()
                };
                let cells = match kind {
                    "provider" => vec![Cell::from(item), Cell::from(meta)],
                    "prompt" => vec![Cell::from(item), Cell::from(middle)],
                    _ => vec![Cell::from(item), Cell::from(middle), Cell::from(meta)],
                };
                TableRow::new(cells)
            })
            .collect();
        let selected =
            (height > 0 && !self.rows.is_empty()).then(|| self.index.saturating_sub(start));
        let table = Table::new(rows, self.table_widths(inner.width))
            .header(header)
            .column_spacing(2)
            .row_highlight_style(selected_style())
            .block(panel);
        let mut state = TableState::default().with_selected(selected);
        frame.render_stateful_widget(table, list, &mut state);
        if self.rows.is_empty() {
            let body = Rect::new(
                inner.x,
                inner.y.saturating_add(1),
                inner.width,
                inner.height.saturating_sub(1),
            );
            let [_, middle, _] = Layout::vertical([
                Constraint::Fill(1),
                Constraint::Length(1),
                Constraint::Fill(1),
            ])
            .areas(body);
            let message = if !self.query.is_empty() {
                self.tr("没有匹配项 · Esc 清空搜索", "No results · Esc Clear search")
            } else if kind == "skill" {
                self.tr(
                    "暂无技能 · a 切换Agent · r 重载",
                    "No skills · a Agent · r Reload",
                )
            } else if self.store.sources.is_empty() {
                self.tr("n 添加提供商", "n Add provider")
            } else {
                self.tr("没有匹配项", "No results")
            };
            frame.render_widget(Paragraph::new(message).alignment(Alignment::Center), middle);
        } else if self.rows.len() > height && height > 0 {
            let mut scrollbar = ScrollbarState::new(self.rows.len().saturating_sub(height))
                .position(start)
                .viewport_content_length(height);
            frame.render_stateful_widget(
                Scrollbar::new(ScrollbarOrientation::VerticalRight)
                    .begin_symbol(None)
                    .end_symbol(None)
                    .track_symbol(None)
                    .style(muted_style()),
                Rect::new(
                    list.x + list.width.saturating_sub(1),
                    list.y.saturating_add(1),
                    1,
                    list.height.saturating_sub(2),
                ),
                &mut scrollbar,
            );
        }
        let page_keys = if self.model_choice.is_some() {
            vec![
                ("↑↓", self.tr("选择", "Move")),
                ("Enter", self.tr("应用", "Apply")),
                ("Esc", self.tr("返回", "Back")),
            ]
        } else if self.agent_settings.is_some() {
            vec![
                ("↑↓", self.tr("选择", "Move")),
                ("Enter", self.tr("打开", "Open")),
                ("e", self.tr("编辑", "Edit")),
                ("Esc", self.tr("返回", "Back")),
            ]
        } else {
            self.page_keys()
        };
        let (main, more) = page_keys.split_at(page_keys.len().min(if compact { 2 } else { 4 }));
        if self.typing {
            frame.render_widget(
                Paragraph::new(Self::shortcut_line(
                    self.search_keys()
                        .into_iter()
                        .take(if compact { 2 } else { 3 }),
                )),
                hint,
            );
        } else {
            let mut shortcuts = vec![Self::shortcut_line(main.iter().copied())];
            if compact && !more.is_empty() {
                shortcuts.push(Self::shortcut_line(more.iter().copied().take(2)));
            }
            frame.render_widget(Paragraph::new(shortcuts), hint);
        }
        let help_label = self.tr("全部", "Help");
        let [controls, help_area] =
            Layout::horizontal([Constraint::Fill(1), Constraint::Length(9)]).areas(footer);
        let line = if let Some(message) = self
            .notice
            .as_ref()
            .filter(|(_, until)| Instant::now() < *until)
            .and_then(|(message, _)| message.lines().next())
        {
            Line::from(message)
        } else {
            let mut keys = vec![
                ("↑↓", self.tr("移动", "Move")),
                ("Tab", self.tr("切页", "Tabs")),
                ("/", self.tr("搜索", "Find")),
            ];
            if self.picker.is_some() || self.typing || !self.query.is_empty() {
                keys.push((
                    "Esc",
                    if self.picker.is_some() {
                        self.tr("返回", "Back")
                    } else {
                        self.tr("清空", "Clear")
                    },
                ));
            }
            Self::shortcut_line(keys)
        };
        frame.render_widget(Paragraph::new(line), controls);
        frame.render_widget(
            Paragraph::new(Self::shortcut_line([("?", help_label)]).right_aligned()),
            help_area,
        );
        if let Some(form) = &self.form {
            form.draw(self, frame);
        }
        let foreground_worker = self.worker.as_ref().filter(|worker| !worker.background);
        if self.help || !self.message.is_empty() || foreground_worker.is_some() {
            let message = if self.help {
                self.help_lines()
            } else if let Some(worker) = foreground_worker {
                let phase = if self.exit_after_write {
                    self.tr("正在写入，完成后退出", "Writing changes before exit")
                } else if worker.phase.load(std::sync::atomic::Ordering::Acquire) == WRITING {
                    self.tr("正在写入", "Writing changes")
                } else {
                    self.tr("正在连接", "Connecting")
                };
                format!(
                    "{} · {phase} · {} s",
                    worker.name,
                    worker.started.elapsed().as_secs()
                )
                .into()
            } else {
                self.message.clone().into()
            };
            let bottom = if foreground_worker.is_some() {
                if self.exit_after_write {
                    ""
                } else {
                    self.tr(" Esc 后台 · Ctrl+C 退出 ", " Esc Background · Ctrl+C Quit ")
                }
            } else if self.pending.is_some() {
                if self.must_scroll() {
                    self.tr(
                        " 滚动到底部后确认 · n 取消 ",
                        " Scroll to end to confirm · n Cancel ",
                    )
                } else if matches!(self.pending, Some(Pending::RestartCodex(_))) {
                    self.tr(" R 重启后台 · n 暂不重启 ", " R Restart · n Not now ")
                } else {
                    self.tr(" y 确认 · n 取消 ", " y Confirm · n Cancel ")
                }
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
            let mut block = Block::bordered()
                .border_style(accent_style())
                .title_bottom(bottom);
            if max_scroll > 0 {
                block = block
                    .title(self.tr(" ↑↓ 滚动 · PgUp/PgDn 翻页 ", " ↑↓ Scroll · PgUp/PgDn Page "));
            }
            frame.render_widget(ratatui::widgets::Clear, popup);
            frame.render_widget(body.block(block).scroll((self.scroll, 0)), popup);
        }
        if let Some(settings) = &self.agent_settings {
            self.draw_agent_settings(settings, frame, area);
        }
        if let Some(choice) = &self.model_choice {
            self.draw_model_choice(choice, frame, area);
        }
        if let Some(choice) = &self.effort {
            self.draw_effort(choice, frame, area);
        }
        if let Some(choice) = &self.local_choice {
            self.draw_local_choice(choice, frame, area);
        }
        if self.no_color {
            for cell in &mut frame.buffer_mut().content {
                cell.set_fg(Color::Reset).set_bg(Color::Reset);
            }
        }
    }

    fn draw_effort(&self, choice: &EffortChoice, frame: &mut Frame, area: Rect) {
        let width = area.width.saturating_sub(6).clamp(28, 48);
        let height = (choice.options.len() as u16 + 2).min(area.height);
        let popup = Rect::new(
            area.x + (area.width - width) / 2,
            area.y + area.height.saturating_sub(height) * 2 / 5,
            width,
            height,
        );
        let title = format!(
            " {} · {} ",
            self.tr("思考等级", "Thinking level"),
            agents::get(choice.agent).map_or("", |agent| agent.title)
        );
        let block = Block::bordered()
            .border_style(accent_style())
            .title(title)
            .title_bottom(self.tr(
                " ↑↓ 选择 · Enter 保存 · Esc 取消 ",
                " ↑↓ Select · Enter Save · Esc Cancel ",
            ));
        let inner = block.inner(popup);
        let rows = inner.height as usize;
        let start = choice
            .cursor
            .saturating_sub(rows / 2)
            .min(choice.options.len().saturating_sub(rows));
        let items: Vec<ListItem> = choice
            .options
            .iter()
            .enumerate()
            .skip(start)
            .take(rows)
            .map(|(pos, (_, label))| {
                ListItem::new(format!(
                    "{} {}",
                    if pos == choice.current { "●" } else { " " },
                    label
                ))
            })
            .collect();
        let list = List::new(items)
            .block(block)
            .highlight_style(selected_style())
            .highlight_symbol("› ");
        let mut state =
            ListState::default().with_selected(Some(choice.cursor.saturating_sub(start)));
        frame.render_widget(Clear, popup);
        frame.render_stateful_widget(list, popup, &mut state);
    }

    fn local_action_label(&self, choice: &LocalChoice, action: LocalAction) -> String {
        match action {
            LocalAction::ShowPath => self.tr("查看本地路径", "Show local path").to_owned(),
            LocalAction::Copy => match choice.from {
                Some(from) if self.english => format!("Copy from {from} to {}", choice.agent),
                Some(from) => format!("从 {from} 复制到 {}", choice.agent),
                None => self.tr("复制到当前 Agent", "Copy to this agent").to_owned(),
            },
            LocalAction::Adopt => self
                .tr(
                    "接管现有副本（保留本地文件）",
                    "Manage existing copy (keep local files)",
                )
                .to_owned(),
            LocalAction::Replace => self
                .tr(
                    "用提供商版本替换（先备份）",
                    "Replace with provider version (backup first)",
                )
                .to_owned(),
            LocalAction::Delete => self
                .tr("备份并移除本地技能", "Back up and remove local skill")
                .to_owned(),
        }
    }

    fn draw_local_choice(&self, choice: &LocalChoice, frame: &mut Frame, area: Rect) {
        let height = (choice.options.len() as u16 + 2).min(area.height);
        let width = area.width.saturating_sub(6).clamp(40, 76);
        let popup = Rect::new(
            area.x + (area.width - width) / 2,
            area.y + area.height.saturating_sub(height) * 2 / 5,
            width,
            height,
        );
        let scope = if choice.source.is_empty() {
            format!("{}/{}", choice.agent, choice.id)
        } else {
            format!("{}/{}", choice.source, choice.id)
        };
        let title = format!(" {} · {scope} ", self.tr("本地技能", "Local skill"));
        let block = Block::bordered()
            .border_style(accent_style())
            .title(title)
            .title_bottom(self.tr(
                " ↑↓ 选择 · Enter 执行 · Esc 取消 ",
                " ↑↓ Select · Enter Run · Esc Cancel ",
            ));
        let items: Vec<ListItem> = choice
            .options
            .iter()
            .map(|action| ListItem::new(self.local_action_label(choice, *action)))
            .collect();
        let list = List::new(items)
            .block(block)
            .highlight_style(selected_style())
            .highlight_symbol("› ");
        let mut state = ListState::default().with_selected(Some(choice.cursor));
        frame.render_widget(Clear, popup);
        frame.render_stateful_widget(list, popup, &mut state);
    }

    fn draw_agent_settings(&self, settings: &AgentSettings, frame: &mut Frame, area: Rect) {
        let agent = agents::get(settings.agent).ok();
        let title = format!(
            " {} · {} ",
            self.tr("Agent 设置", "Agent settings"),
            agent.map_or("", |agent| agent.title)
        );
        let current = agent
            .and_then(|agent| agent.configured_model(self.root, &self.store))
            .map_or_else(
                || self.tr("未配置", "Not configured").to_owned(),
                |(_, model)| model,
            );
        let thinking = self.inventory.thinking.get(settings.agent).map_or_else(
            || self.tr("不支持", "Unsupported").to_owned(),
            |level| self.thinking_label(level.as_deref()),
        );
        let mut options = vec![
            (self.tr("切换模型", "Switch model"), current),
            (self.tr("思考等级", "Thinking level"), thinking),
        ];
        if settings.stale.is_some() {
            options.push((
                self.tr("重启 Codex 后台", "Restart Codex daemon"),
                self.tr("模型列表可能已过期", "Model list may be outdated")
                    .into(),
            ));
        }
        let width = area.width.saturating_sub(8).clamp(36, 64);
        let height = (options.len() as u16 + 4).min(area.height);
        let popup = Rect::new(
            area.x + (area.width - width) / 2,
            area.y + area.height.saturating_sub(height) * 2 / 5,
            width,
            height,
        );
        let block = Block::bordered()
            .border_style(accent_style())
            .title(title)
            .title_bottom(self.tr(
                " ↑↓ 选择 · Enter 打开 · e 编辑 · Esc 返回 ",
                " ↑↓ Select · Enter Open · e Edit · Esc Back ",
            ));
        let items: Vec<ListItem> = options
            .iter()
            .map(|(label, detail)| {
                ListItem::new(Line::from(vec![
                    Span::raw(format!("{label}  ")),
                    Span::styled(detail.clone(), muted_style()),
                ]))
            })
            .collect();
        let list = List::new(items)
            .block(block)
            .highlight_style(selected_style())
            .highlight_symbol("› ");
        let mut state = ListState::default().with_selected(Some(settings.cursor));
        frame.render_widget(Clear, popup);
        frame.render_stateful_widget(list, popup, &mut state);
    }

    fn draw_model_choice(&self, choice: &ModelChoice, frame: &mut Frame, area: Rect) {
        let agent = agents::get(choice.agent).ok();
        let title = format!(
            " {} · {} ",
            self.tr("切换模型", "Switch model"),
            agent.map_or("", |agent| agent.title)
        );
        let max_rows = area.height.saturating_sub(8).clamp(3, 12);
        let width = area.width.saturating_sub(6).clamp(40, 76);
        let height = (max_rows + 3).min(area.height);
        let popup = Rect::new(
            area.x + (area.width - width) / 2,
            area.y + area.height.saturating_sub(height) * 2 / 5,
            width,
            height,
        );
        let block = Block::bordered()
            .border_style(accent_style())
            .title(title)
            .title_bottom(self.tr(
                " 输入筛选 · ↑↓ 选择 · Enter 应用 · Esc 返回 ",
                " Type to filter · ↑↓ Select · Enter Apply · Esc Back ",
            ));
        let inner = block.inner(popup);
        frame.render_widget(Clear, popup);
        frame.render_widget(block, popup);
        let search = Line::from(vec![
            Span::styled(format!(" / {}▏", choice.query), accent_style()),
            Span::raw(format!("  {}/{}", choice.rows.len(), choice.total)),
        ]);
        frame.render_widget(
            Paragraph::new(search),
            Rect::new(inner.x, inner.y, inner.width, 1),
        );
        let list_area = Rect::new(
            inner.x,
            inner.y.saturating_add(1),
            inner.width,
            inner.height.saturating_sub(1),
        );
        if choice.rows.is_empty() {
            frame.render_widget(
                Paragraph::new(format!(
                    " {}",
                    self.tr(
                        "没有匹配的模型 · 退格修改搜索",
                        "No matching model · Backspace edits search"
                    )
                )),
                list_area,
            );
            return;
        }
        let rows = list_area.height as usize;
        let start = choice
            .index
            .saturating_sub(rows / 2)
            .min(choice.rows.len().saturating_sub(rows));
        let current = agent.and_then(|agent| agent.configured_model(self.root, &self.store));
        let items: Vec<ListItem> = choice
            .rows
            .iter()
            .enumerate()
            .skip(start)
            .take(rows)
            .map(|(_, row)| {
                let active = current.as_ref().is_some_and(|(source, model)| {
                    model == &row.1 && source.as_ref().is_none_or(|source| source == &row.0)
                });
                ListItem::new(Line::from(vec![
                    Span::raw(format!("{}  {}", if active { "●" } else { " " }, row.1)),
                    Span::styled(format!("  {}", row.0), muted_style()),
                ]))
            })
            .collect();
        let list = List::new(items)
            .highlight_style(selected_style())
            .highlight_symbol("› ");
        let mut state =
            ListState::default().with_selected(Some(choice.index.saturating_sub(start)));
        frame.render_stateful_widget(list, list_area, &mut state);
    }

    fn request_exit(&mut self) -> bool {
        if let Some(worker) = &mut self.worker {
            if worker.request_exit() {
                return true;
            }
            worker.background = false;
            self.exit_after_write = true;
            false
        } else {
            true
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
        let root = self.root.to_owned();
        let mut check = Some(std::thread::spawn(
            move || -> Option<(updates::Release, bool)> {
                let settings = updates::Settings::load(&root).ok()?;
                if !settings.automatic || updates::owner(&std::env::current_exe().ok()?).is_some() {
                    return None;
                }
                let release = updates::check(
                    &settings,
                    updates::Edition::Terminal,
                    env!("CARGO_PKG_VERSION"),
                )
                .ok()??;
                Some((release, settings.install))
            },
        ));
        loop {
            let area = terminal.draw(|frame| self.draw(frame))?.area;
            let rows = area.height;
            let height = rows.saturating_sub(if rows < 16 { 9 } else { 11 }).max(1);
            if self
                .worker
                .as_ref()
                .is_some_and(|worker| worker.job.is_finished())
                && let Some(worker) = self.worker.take()
            {
                let result = worker.job.join().unwrap_or_else(|_| {
                    Err(anyhow::anyhow!(self.tr("任务中断", "Task interrupted")))
                });
                if self.exit_after_write {
                    result?;
                    return Ok(());
                }
                match result {
                    Ok(message) => {
                        self.reload()?;
                        self.note(message);
                    }
                    Err(error) => {
                        if self.form.is_none() {
                            self.form = worker.provider_form;
                        }
                        self.message = error.to_string();
                    }
                }
            }
            if self.worker.is_some() && !event::poll(Duration::from_millis(150))? {
                continue;
            }
            if check.is_some() && self.idle() {
                if check.as_ref().is_some_and(|job| job.is_finished()) {
                    if let Some((release, install)) =
                        check.take().and_then(|job| job.join().ok()).flatten()
                    {
                        if install {
                            self.confirm(Pending::Update(release))?;
                            continue;
                        }
                        self.message = format!(
                            "Pica {} · {}",
                            release.version(),
                            self.tr(
                                "安装更新？下次启动生效",
                                "Install update? Takes effect on next launch"
                            )
                        );
                        self.pending = Some(Pending::Update(release));
                        continue;
                    }
                } else if !event::poll(Duration::from_millis(400))? {
                    continue;
                }
            }
            if self.notice.is_some() && !event::poll(Duration::from_millis(150))? {
                if self
                    .notice
                    .as_ref()
                    .is_some_and(|(_, until)| Instant::now() >= *until)
                {
                    self.notice = None;
                }
                continue;
            }
            let key = match event::read()? {
                Event::Key(key) => key,
                Event::Paste(value)
                    if !too_small(area)
                        && self.message.is_empty()
                        && self.pending.is_none()
                        && !self.help
                        && self.worker.as_ref().is_none_or(|worker| worker.background) =>
                {
                    if let Some(form) = &mut self.form {
                        form.paste(&value);
                    } else if self.typing {
                        self.query
                            .extend(value.chars().filter(|ch| !ch.is_control()));
                        self.index = 0;
                        self.filter();
                    }
                    continue;
                }
                _ => continue,
            };
            if key.kind == KeyEventKind::Release {
                continue;
            }
            if key.modifiers.contains(KeyModifiers::CONTROL)
                && !key.modifiers.contains(KeyModifiers::ALT)
                && key.code == Char('c')
            {
                if self.request_exit() {
                    break;
                }
                continue;
            }
            if let Some(worker) = &mut self.worker {
                if !worker.background && key.code == Esc && !self.exit_after_write {
                    worker.background = true;
                    continue;
                }
                if !worker.background || self.exit_after_write {
                    continue;
                }
            }

            // Do not dispatch edits or confirmations while their controls are hidden.
            if too_small(area) {
                if key.code == Char('q')
                    && !command_modifiers(key)
                    && self.selection.unapplied_count() == 0
                    && self.request_exit()
                {
                    break;
                }
                continue;
            }
            if !self.typing
                && self.message.is_empty()
                && self.pending.is_none()
                && !self.help
                && self.form.is_none()
                && self.effort.is_none()
                && self.model_choice.is_none()
                && self.page == 1
                && key.code == Char('e')
                && !command_modifiers(key)
            {
                crossterm::execute!(std::io::stdout(), event::DisableBracketedPaste)?;
                ratatui::try_restore()?;
                let result = self.edit_agent();
                crossterm::terminal::enable_raw_mode()?;
                crossterm::execute!(
                    std::io::stdout(),
                    crossterm::terminal::EnterAlternateScreen,
                    event::EnableBracketedPaste
                )?;
                terminal.clear()?;
                self.reload()?;
                match result {
                    Ok(()) => self.note(self.tr("已保存", "Saved")),
                    Err(error) => self.message = error.to_string(),
                }
                continue;
            }
            match self.handle_key(key, height.into()) {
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
    let result = crossterm::execute!(std::io::stdout(), event::EnableBracketedPaste)
        .map_err(anyhow::Error::from)
        .and_then(|()| app.events(&mut terminal));
    let paste = crossterm::execute!(std::io::stdout(), event::DisableBracketedPaste);
    let restored = ratatui::try_restore();
    result?;
    paste?;
    restored?;
    Ok(())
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
    assert!(app.selection.batch.targets.is_empty());
    assert!(!root.join(".codex").exists());
    for key in [
        Char('m'),
        Char(' '),
        Char('b'),
        Char(' '),
        Down,
        Char(' '),
        Char('b'),
        Char('y'),
    ] {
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
fn all_tabs_keep_navigation_visible_at_small_sizes() -> Result<()> {
    let temp = tempfile::tempdir()?;
    for english in [true, false] {
        let mut app = App::new(temp.path(), english)?;
        for width in [40, 71, 72, 120] {
            let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(width, 10))?;
            for page in 0..PAGES.len() {
                app.switch(page);
                terminal.draw(|frame| app.draw(frame))?;
                let footer = terminal
                    .backend()
                    .buffer()
                    .content()
                    .rchunks(width.into())
                    .next()
                    .expect("footer row")
                    .iter()
                    .map(|cell| cell.symbol())
                    .collect::<String>();
                assert!(footer.contains('?'), "page {page} width {width}: {footer}");
            }
        }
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
    assert!(screen().contains("6 Prompts") && screen().contains("? Help"));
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
    let help = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(help.contains("Global") && !help.contains("Quick apply"));
    app.key(PageDown, 2)?;
    assert!(app.help && app.scroll == 2);
    app.key(PageUp, 2)?;
    assert!(app.help && app.scroll == 0);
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
    Quit,
    DiscardProvider,
    Update(updates::Release),
    Files {
        files: Vec<agents::Change>,
        codex_model: bool,
    },
    RestartCodex(StaleCatalog),
    Skill(&'static str),
    LocalSkill {
        agent: &'static str,
        source: String,
        id: String,
        kind: &'static str,
    },
    Remove,
    Copy(&'static str, String),
    Changes(selection::Draft),
    Batch(SkillBatch),
}

const FETCHING: u8 = 0;
const WRITING: u8 = 1;
const EXITING: u8 = 2;

struct Worker {
    name: String,
    started: Instant,
    background: bool,
    provider_form: Option<provider::Form>,
    phase: std::sync::Arc<std::sync::atomic::AtomicU8>,
    job: std::thread::JoinHandle<Result<String>>,
}

impl Worker {
    fn start(
        name: String,
        job: impl FnOnce(WriteGuard) -> Result<String> + Send + 'static,
    ) -> Self {
        let phase = std::sync::Arc::new(std::sync::atomic::AtomicU8::new(FETCHING));
        let guard = WriteGuard(phase.clone());
        Self {
            name,
            started: Instant::now(),
            background: false,
            provider_form: None,
            phase,
            job: std::thread::spawn(move || job(guard)),
        }
    }

    fn request_exit(&self) -> bool {
        self.phase
            .compare_exchange(
                FETCHING,
                EXITING,
                std::sync::atomic::Ordering::AcqRel,
                std::sync::atomic::Ordering::Acquire,
            )
            .is_ok()
    }
}

struct WriteGuard(std::sync::Arc<std::sync::atomic::AtomicU8>);
impl WriteGuard {
    fn begin(self) -> Result<()> {
        ensure!(
            self.0
                .compare_exchange(
                    FETCHING,
                    WRITING,
                    std::sync::atomic::Ordering::AcqRel,
                    std::sync::atomic::Ordering::Acquire
                )
                .is_ok(),
            "Cancelled"
        );
        Ok(())
    }
}

struct EffortChoice {
    agent: &'static str,
    options: Vec<(String, String)>,
    cursor: usize,
    current: usize,
}

struct AgentSettings {
    agent: &'static str,
    stale: Option<StaleCatalog>,
    cursor: usize,
}

struct ModelChoice {
    agent: &'static str,
    query: String,
    rows: Vec<Row>,
    total: usize,
    index: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LocalAction {
    ShowPath,
    Copy,
    Adopt,
    Replace,
    Delete,
}

struct LocalChoice {
    agent: &'static str,
    source: String,
    id: String,
    from: Option<&'static str>,
    options: Vec<LocalAction>,
    cursor: usize,
}

struct App<'home> {
    root: &'home Path,
    english: bool,
    auto_update: bool,
    store: Store,
    models: Vec<search::Model>,
    page: usize,
    agent: &'static str,
    query: String,
    typing: bool,
    stars: bool,
    detected_only: bool,
    no_color: bool,
    marked_models: std::collections::BTreeSet<(String, String)>,
    picker: Option<(String, Option<Row>, bool)>,
    rows: Vec<Row>,
    index: usize,
    selection: selection::Selection,
    message: String,
    scroll: u16,
    max_scroll: u16,
    pending: Option<Pending>,
    help: bool,
    form: Option<provider::Form>,
    effort: Option<EffortChoice>,
    agent_settings: Option<AgentSettings>,
    model_choice: Option<ModelChoice>,
    local_choice: Option<LocalChoice>,
    inventory: inventory::Inventory,
    return_page: usize,
    worker: Option<Worker>,
    notice: Option<(String, Instant)>,
    exit_after_write: bool,
}

impl<'home> App<'home> {
    fn new(root: &'home Path, english: bool) -> Result<Self> {
        agents::all()?;
        let auto_update = pica::Preferences::load(root)?.auto_update_skills;
        let mut app = Self {
            root,
            english,
            auto_update,
            store: Store::default(),
            models: vec![],
            page: 0,
            agent: "codex",
            query: String::new(),
            typing: false,
            stars: false,
            detected_only: false,
            no_color: std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty()),
            marked_models: Default::default(),
            picker: None,
            rows: vec![],
            index: 0,
            selection: selection::Selection::default(),
            message: String::new(),
            scroll: 0,
            max_scroll: 0,
            pending: None,
            help: false,
            form: None,
            effort: None,
            agent_settings: None,
            model_choice: None,
            local_choice: None,
            inventory: Default::default(),
            return_page: 0,
            worker: None,
            notice: None,
            exit_after_write: false,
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
    fn thinking_label(&self, value: Option<&str>) -> String {
        match value.unwrap_or_default() {
            "" => self.tr("默认", "Default"),
            "off" => self.tr("关闭", "Off"),
            "on" => self.tr("开启", "On"),
            "none" => self.tr("无", "None"),
            "minimal" => self.tr("最低", "Minimal"),
            "low" => self.tr("低", "Low"),
            "medium" => self.tr("中", "Medium"),
            "high" => self.tr("高", "High"),
            "xhigh" => self.tr("极高", "Extra high"),
            "max" => self.tr("最高", "Max"),
            "ultra" => self.tr("极限", "Ultra"),
            "auto" => self.tr("自动", "Auto"),
            other => return other.to_owned(),
        }
        .to_owned()
    }
    fn open_effort(&mut self) -> Result<()> {
        let (_, id, _) = self.selected()?;
        self.open_effort_for(&id)
    }
    fn open_effort_for(&mut self, agent_id: &str) -> Result<()> {
        let agent = agents::get(agent_id)?;
        let Some(field) = agent.options().iter().find(|field| field.id == "effort") else {
            self.message = self
                .tr(
                    "该 Agent 不支持思考等级 · 按 e 编辑配置",
                    "This Agent has no thinking level · e edits its config",
                )
                .into();
            return Ok(());
        };
        if field.choices.is_empty() {
            self.message = self
                .tr(
                    "请按 e 手动编辑该 Agent 的思考等级",
                    "Edit this Agent's thinking level manually with e",
                )
                .into();
            return Ok(());
        }
        let current = self
            .inventory
            .thinking
            .get(agent.id)
            .cloned()
            .flatten()
            .unwrap_or_default();
        let mut options = vec![(
            String::new(),
            self.tr("使用 Agent 默认值", "Agent default").to_owned(),
        )];
        for &choice in field.choices {
            options.push((choice.to_owned(), self.thinking_label(Some(choice))));
        }
        if !current.is_empty() && !options.iter().any(|(value, _)| value == &current) {
            options.push((current.clone(), self.thinking_label(Some(&current))));
        }
        let cursor = options
            .iter()
            .position(|(value, _)| value == &current)
            .unwrap_or(0);
        self.effort = Some(EffortChoice {
            agent: agent.id,
            options,
            cursor,
            current: cursor,
        });
        Ok(())
    }
    fn effort_key(&mut self, key: event::KeyCode) -> Result<()> {
        match key {
            Up | Char('k') => {
                if let Some(choice) = &mut self.effort {
                    choice.cursor = choice.cursor.saturating_sub(1);
                }
            }
            Down | Char('j') => {
                if let Some(choice) = &mut self.effort {
                    let last = choice.options.len().saturating_sub(1);
                    choice.cursor = (choice.cursor + 1).min(last);
                }
            }
            Home => {
                if let Some(choice) = &mut self.effort {
                    choice.cursor = 0;
                }
            }
            End => {
                if let Some(choice) = &mut self.effort {
                    choice.cursor = choice.options.len().saturating_sub(1);
                }
            }
            Esc | Char('q') => self.effort = None,
            Enter => {
                let choice = self.effort.take().context("思考等级选择已关闭")?;
                let (value, label) = choice
                    .options
                    .get(choice.cursor)
                    .context("思考等级选项无效")?;
                let (value, label) = (value.clone(), label.clone());
                let agent = agents::get(choice.agent)?;
                let custom_current = !value.is_empty()
                    && agent
                        .options()
                        .iter()
                        .find(|field| field.id == "effort")
                        .is_some_and(|field| !field.choices.contains(&value.as_str()))
                    && self
                        .inventory
                        .thinking
                        .get(agent.id)
                        .and_then(|current| current.as_deref())
                        == Some(value.as_str());
                if !custom_current {
                    agent.save_option(self.root, "effort", &value)?;
                }
                self.reload()?;
                if !custom_current
                    && agent.id == "codex"
                    && let Some(stale) = StaleCatalog::detect(self.root)
                {
                    self.offer_codex_restart(stale, true);
                    return Ok(());
                }
                self.note(format!(
                    "{} · {} {label}",
                    agent.title,
                    self.tr("思考等级", "Thinking level"),
                ));
            }
            _ => {}
        }
        Ok(())
    }
    fn local_provider(&self, id: &str, agent: &'static str) -> Option<String> {
        self.store
            .sources
            .iter()
            .chain(self.store.library.iter())
            .find(|(_, source)| {
                source.skills.contains_key(id)
                    && source.assignment(self.root, agent, "skill", id).ok()
                        == Some(Assignment::Local)
            })
            .map(|(name, _)| name.clone())
    }

    fn open_local_choice(
        &mut self,
        source: &str,
        id: &str,
        focus_delete: bool,
    ) -> Result<()> {
        let agent = self.agent;
        ensure!(
            agents::get(agent)?.skills,
            self.tr("不支持技能", "Skills not supported")
        );
        let owners = self
            .inventory
            .local
            .get(id)
            .cloned()
            .unwrap_or_default();
        let owns = owners.contains(&agent);
        let source = if source.is_empty() {
            self.local_provider(id, agent).unwrap_or_default()
        } else {
            source.to_owned()
        };
        let mut options = Vec::new();
        if source.is_empty() {
            if owns {
                options.push(LocalAction::ShowPath);
                options.push(LocalAction::Delete);
            } else {
                ensure!(
                    owners.first().is_some(),
                    self.tr("本地技能不存在", "Local skill unavailable")
                );
                options.push(LocalAction::Copy);
            }
        } else {
            if owns {
                options.push(LocalAction::ShowPath);
            }
            options.push(LocalAction::Adopt);
            options.push(LocalAction::Replace);
            options.push(LocalAction::Delete);
        }
        let cursor = if focus_delete {
            options
                .iter()
                .position(|action| *action == LocalAction::Delete)
                .unwrap_or(0)
        } else {
            0
        };
        self.message.clear();
        self.local_choice = Some(LocalChoice {
            agent,
            source,
            id: id.to_owned(),
            from: owners.first().copied(),
            options,
            cursor,
        });
        Ok(())
    }

    fn local_choice_key(&mut self, key: event::KeyCode) -> Result<()> {
        let Some(choice) = &mut self.local_choice else {
            return Ok(());
        };
        match key {
            Up | Char('k') => choice.cursor = choice.cursor.saturating_sub(1),
            Down | Char('j') => {
                let last = choice.options.len().saturating_sub(1);
                choice.cursor = (choice.cursor + 1).min(last);
            }
            Home => choice.cursor = 0,
            End => choice.cursor = choice.options.len().saturating_sub(1),
            Esc | Char('q') => self.local_choice = None,
            Enter => {
                let choice = self.local_choice.take().context("本地技能菜单已关闭")?;
                let action = *choice
                    .options
                    .get(choice.cursor)
                    .context("本地技能操作无效")?;
                self.run_local_action(choice, action)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn shared_skill_folder(&self, agent: &'static str) -> Result<bool> {
        let folder = agents::get(agent)?.skill_dir()?;
        Ok(agents::all()?
            .iter()
            .any(|other| other.id != agent && other.skill_dir().ok() == Some(folder)))
    }

    fn local_action_pending(
        &mut self,
        agent: &'static str,
        source: &str,
        id: &str,
        action: LocalAction,
    ) -> Result<()> {
        let shared = if self.shared_skill_folder(agent)? {
            self.tr(
                "\n共用目录，其他共用此目录的 Agent 也会受影响。",
                "\nShared folder. Other agents using it are affected.",
            )
        } else {
            ""
        };
        let (kind, label, detail) = match action {
            LocalAction::Adopt => (
                "adopt-skill",
                self.tr("接管现有副本", "Manage existing copy"),
                self.tr(
                    "关联到当前提供商并交由 Pica 管理，保留现有本地文件。",
                    "Associate with the provider and manage it with Pica, keeping local files.",
                ),
            ),
            LocalAction::Replace => (
                "replace-skill",
                self.tr("用提供商版本替换", "Replace with provider version"),
                self.tr(
                    "先备份本地副本，再安装提供商版本。",
                    "Back up the local copy, then install the provider version.",
                ),
            ),
            LocalAction::Delete if source.is_empty() => (
                "archive",
                self.tr("备份并移除本地技能", "Back up and remove local skill"),
                self.tr(
                    "将本地技能移到备份目录 .pica/skill-backups。",
                    "Move the local skill to the backup folder .pica/skill-backups.",
                ),
            ),
            LocalAction::Delete => (
                "delete-local-skill",
                self.tr("备份并移除本地技能", "Back up and remove local skill"),
                self.tr(
                    "先备份本地副本，再移除；提供商版本保持可用。",
                    "Back up the local copy, then remove it; the provider version stays available.",
                ),
            ),
            LocalAction::ShowPath | LocalAction::Copy => unreachable!(),
        };
        let notice = if source.is_empty() {
            format!("{label} · {id} · {agent}")
        } else {
            format!("{label} · {source}/{id} → {agent}")
        };
        self.message = format!("{notice}\n{detail}{shared}");
        self.pending = Some(Pending::LocalSkill {
            agent,
            source: source.to_owned(),
            id: id.to_owned(),
            kind,
        });
        Ok(())
    }

    fn run_local_action(&mut self, choice: LocalChoice, action: LocalAction) -> Result<()> {
        let LocalChoice {
            agent,
            source,
            id,
            from,
            ..
        } = choice;
        match action {
            LocalAction::ShowPath => {
                let owners = self
                    .inventory
                    .local
                    .get(&id)
                    .cloned()
                    .unwrap_or_default();
                let path = self
                    .root
                    .join(agents::get(agent)?.skill_dir()?)
                    .join("skills")
                    .join(&id);
                let owner = if owners.is_empty() {
                    agent.to_owned()
                } else {
                    owners.join(", ")
                };
                self.message = format!("{id} · {owner}\n{}", path.display());
            }
            LocalAction::Copy => {
                let from = from.context("Missing local skill owner")?;
                ensure!(
                    agents::get(agent)?.skills,
                    self.tr("不支持技能", "Skills not supported")
                );
                self.message = format!("{} {id} · {from} → {agent}", self.tr("复制", "Copy"));
                self.pending = Some(Pending::Copy(from, id));
            }
            action => self.local_action_pending(agent, &source, &id, action)?,
        }
        Ok(())
    }

    fn selected_local_skill(&self) -> Result<Option<(String, String)>> {
        let (name, id, _) = self.selected()?;
        if name.is_empty() {
            return Ok(Some((name, id)));
        }
        let Some(source) = self.store.source(&name) else {
            return Ok(None);
        };
        Ok(match source.assignment(self.root, self.agent, "skill", &id) {
            Ok(Assignment::Local) => Some((name, id)),
            _ => None,
        })
    }

    fn delete_local_skill(&self, agent: &'static str, id: &str) -> Result<String> {
        let store = Store::load(self.root)?;
        if let Some(source) = store
            .sources
            .values()
            .chain(store.library.values())
            .find(|source| source.skills.contains_key(id))
        {
            return source.apply(self.root, agent, "delete-local-skill", id);
        }
        store.archive_local_skill(self.root, agent, id)
    }

    fn open_agent_settings(&mut self) -> Result<()> {
        let (_, id, _) = self.selected()?;
        let agent = agents::get(&id)?;
        self.agent = agent.id;
        self.scan()?;
        self.agent_settings = Some(AgentSettings {
            agent: agent.id,
            stale: if agent.id == "codex" {
                StaleCatalog::detect(self.root)
            } else {
                None
            },
            cursor: 0,
        });
        Ok(())
    }
    fn agent_settings_key(&mut self, key: event::KeyCode) -> Result<()> {
        let Some(settings) = &mut self.agent_settings else {
            return Ok(());
        };
        let last = if settings.stale.is_some() { 2 } else { 1 };
        match key {
            Up | Char('k') => settings.cursor = settings.cursor.saturating_sub(1),
            Down | Char('j') => settings.cursor = (settings.cursor + 1).min(last),
            Home => settings.cursor = 0,
            End => settings.cursor = last,
            Esc | Char('q') | Left => self.agent_settings = None,
            Enter => {
                let agent = settings.agent;
                let cursor = settings.cursor;
                let stale = settings.stale.take();
                self.agent_settings = None;
                match cursor {
                    0 => self.open_model_choice(agent)?,
                    1 => self.open_effort_for(agent)?,
                    _ => {
                        if let Some(stale) = stale {
                            self.offer_codex_restart(stale, false);
                        }
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn offer_codex_restart(&mut self, stale: StaleCatalog, saved: bool) {
        let prefix = if saved {
            self.tr("设置已保存。", "Settings saved. ")
        } else {
            ""
        };
        let warning = self.tr(
            "Codex 共享后台可能仍在使用旧模型列表。\n不打断其他任务：运行 codex --no-daemon，用 /model 查看新列表。\n\n现在重启共享后台？依赖它的会话可能断开，运行中或排队的任务可能中断。建议等任务结束后再重启。",
            "The shared Codex daemon may still have the old model list.\nTo leave other tasks running, start codex --no-daemon and check /model.\n\nRestart the shared daemon now? Connected sessions may disconnect and running or queued tasks may be interrupted. Wait for them to finish first.",
        );
        self.message = format!("{prefix}{warning}");
        self.scroll = 0;
        self.pending = Some(Pending::RestartCodex(stale));
    }
    fn model_rows(&self, agent_id: &str, query: &str) -> Result<Vec<Row>> {
        let agent = agents::get(agent_id)?;
        let manual = agent.model_action() == agents::ModelAction::Manual;
        let mut rows = Vec::new();
        for index in search::find(&self.models, query, "", "") {
            let model = &self.models[index];
            let compatible = manual
                || self
                    .store
                    .source(&model.source)
                    .is_some_and(|source| agent.accepts(&source.kind));
            if compatible {
                rows.push((model.source.clone(), model.id.clone(), model.vendor.clone()));
            }
        }
        Ok(rows)
    }
    fn open_model_choice(&mut self, agent: &'static str) -> Result<()> {
        let mut rows = self.model_rows(agent, "")?;
        let total = rows.len();
        if let Some((Some(source), model)) =
            agents::get(agent)?.configured_model(self.root, &self.store)
            && let Some(index) = rows
                .iter()
                .position(|row| row.0 == source && row.1 == model)
        {
            let current = rows.remove(index);
            rows.insert(0, current);
        }
        self.model_choice = Some(ModelChoice {
            agent,
            query: String::new(),
            index: 0,
            total,
            rows,
        });
        Ok(())
    }
    fn refilter_model_choice(&mut self) -> Result<()> {
        let Some(choice) = &self.model_choice else {
            return Ok(());
        };
        let (agent, query) = (choice.agent, choice.query.clone());
        let rows = self.model_rows(agent, &query)?;
        if let Some(choice) = &mut self.model_choice {
            choice.rows = rows;
            choice.index = 0;
        }
        Ok(())
    }
    fn model_choice_key(&mut self, key: event::KeyCode) -> Result<()> {
        let Some(choice) = &mut self.model_choice else {
            return Ok(());
        };
        match key {
            Up | Char('k') => choice.index = choice.index.saturating_sub(1),
            Down | Char('j') => {
                choice.index = (choice.index + 1).min(choice.rows.len().saturating_sub(1));
            }
            Home => choice.index = 0,
            End => choice.index = choice.rows.len().saturating_sub(1),
            Backspace => {
                choice.query.pop();
                self.refilter_model_choice()?;
            }
            Char(ch) => {
                choice.query.push(ch);
                self.refilter_model_choice()?;
            }
            Esc => self.model_choice = None,
            Enter => {
                let Some(choice) = self.model_choice.take() else {
                    return Ok(());
                };
                let Some((source, id, _)) = choice.rows.get(choice.index) else {
                    anyhow::bail!(self.tr("没有可切换的模型", "No switchable model"));
                };
                let (source, id) = (source.clone(), id.clone());
                self.agent_settings = None;
                self.request_model(choice.agent, &source, &id)?;
            }
            _ => {}
        }
        Ok(())
    }
    fn request_model(&mut self, agent_id: &str, source: &str, id: &str) -> Result<()> {
        let agent = agents::get(agent_id)?;
        let provider = self
            .store
            .source(source)
            .context(self.tr("提供商不存在", "Provider unavailable"))?;
        let files = provider.changes(self.root, agent.id, "model", id)?;
        let detail = preview_changes(&files, agent.model);
        let mut notice = format!(
            "{} · {source}/{id} → {}",
            self.tr("配置模型", "Configure model"),
            agent.id
        );
        if let Some(level) = self.inventory.thinking.get(agent.id) {
            notice.push_str(&format!(
                "\n{}: {} · {}",
                self.tr("思考等级", "Thinking level"),
                self.thinking_label(level.as_deref()),
                self.tr("可在 Agent 设置中修改", "Change in Agent settings")
            ));
        }
        self.message = format!("{notice}\n{detail}");
        self.pending = Some(Pending::Files {
            files,
            codex_model: agent.id == "codex",
        });
        Ok(())
    }
    fn idle(&self) -> bool {
        !self.typing
            && !self.help
            && self.form.is_none()
            && self.effort.is_none()
            && self.agent_settings.is_none()
            && self.model_choice.is_none()
            && self.local_choice.is_none()
            && self.message.is_empty()
            && self.pending.is_none()
            && self.worker.is_none()
            && self.picker.is_none()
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
        if self.page == 1 && page % PAGES.len() != 1 {
            self.picker = None;
        }
        if self.page != 1 {
            self.return_page = self.page;
        }
        self.page = page % PAGES.len();
        if !matches!(self.page, 1 | 3) && self.selection.multi() {
            self.selection.exit_multi();
        }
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
        let words: Vec<_> = query.split_whitespace().collect();
        let matches = |label: &str| {
            let label = label.to_lowercase();
            words.iter().all(|word| label.contains(word))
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
                let skill_targets = self.page == 1
                    && (self.selection.multi() || self.picker.is_some() && self.return_page == 3);
                self.rows.extend(
                    rows.iter()
                        .filter(|(_, id, _)| {
                            !skill_targets || agents::get(id).is_ok_and(|agent| agent.skills)
                        })
                        .filter(|(_, id, _)| {
                            self.page != 1
                                || !self.detected_only
                                || self.inventory.detected.contains(id.as_str())
                        })
                        .filter(|(name, id, detail)| matches(&format!("{name} {id} {detail}")))
                        .cloned(),
                );
                if self.page == 1 && !query.is_empty() {
                    self.rows
                        .sort_by_key(|(_, id, _)| !id.eq_ignore_ascii_case(query.trim()));
                }
            }
            kind => {
                for (name, source) in self.store.sources.iter() {
                    if kind == "provider" {
                        if matches(name) {
                            self.rows.push((
                                name.clone(),
                                name.clone(),
                                if self.english {
                                    format!("{} · {} models", source.kind, source.models.len())
                                } else {
                                    format!("{} · {} 个模型", source.kind, source.models.len())
                                },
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
    fn leave_picker(&mut self) -> bool {
        let picker = self.picker.take();
        self.typing = false;
        self.switch(self.return_page);
        if let Some((query, row, quick)) = picker {
            self.query = query;
            self.filter();
            if let Some(row) = row
                && let Some(pos) = self.rows.iter().position(|r| r.0 == row.0 && r.1 == row.1)
            {
                self.index = pos;
            }
            return quick;
        }
        false
    }
    fn select_target(&mut self, id: &str) -> Result<()> {
        let quick_add = if self.return_page == 3 && self.picker.as_ref().is_some_and(|p| p.2) {
            self.draft().map(|draft| draft.add.clone())
        } else {
            None
        };
        self.agent = agents::get(id)?.id;
        self.scan()?;
        let quick = self.leave_picker();
        if quick {
            if let Some(skills) = quick_add {
                let batch = SkillBatch {
                    skills,
                    targets: [self.agent.to_owned()].into(),
                };
                self.message = batch.summary();
                self.pending = Some(Pending::Batch(batch));
            } else {
                self.plan(false)?;
            }
        }
        Ok(())
    }
    fn plan(&mut self, remove: bool) -> Result<()> {
        let (source, id, _) = self.selected()?;
        let mut kind = PAGES[self.page];
        if kind == "agent" {
            return self.select_target(&id);
        }
        if kind == "model" {
            return self.request_model(self.agent, &source, &id);
        }
        if kind == "skill" && source.is_empty() {
            return self.open_local_choice("", &id, false);
        }
        let provider = self
            .store
            .source(&source)
            .context(self.tr("提供商不存在", "Provider unavailable"))?;
        let mut detail = String::new();
        let action = match kind {
            "provider" => {
                if !remove {
                    self.message = format!("{} · {}", provider.url, provider.kind);
                    return Ok(());
                }
                self.message = format!(
                    "{} {source}?\n\n{}",
                    self.tr("移除提供商", "Remove provider"),
                    self.tr(
                        "Agent 配置会保留，已写入的密钥仍可使用。",
                        "Agent configuration is kept and existing keys still work."
                    )
                );
                self.pending = Some(Pending::Remove);
                return Ok(());
            }
            "skill" => {
                match (
                    provider.assignment(self.root, self.agent, kind, &id)?,
                    remove,
                ) {
                    (Assignment::Available, false) => kind = "skill",
                    (Assignment::UpdateAvailable, false) => kind = "update-skill",
                    (Assignment::Assigned | Assignment::UpdateAvailable, true) => {
                        kind = "remove-skill";
                    }
                    (Assignment::Local, false) => {
                        return self.open_local_choice(&source, &id, false);
                    }
                    (Assignment::Local, true) => {
                        anyhow::bail!(self.tr("保留本地副本", "Local copy protected"))
                    }
                    _ => anyhow::bail!(self.tr("无需更改", "No change needed")),
                }
                Pending::Skill(kind)
            }
            _ => {
                if remove {
                    kind = "remove-mcp";
                }
                let files = provider.changes(self.root, self.agent, kind, &id)?;
                if kind == "prompt" {
                    detail = format!(
                        "{}\n\n{}",
                        files[0].0.display(),
                        provider.prompts[&id].trim()
                    );
                } else {
                    detail = preview_changes(&files, "");
                }
                Pending::Files {
                    files,
                    codex_model: false,
                }
            }
        };
        let label = match kind {
            "skill" => self.tr("安装技能", "Install skill"),
            "update-skill" => self.tr("更新技能", "Update skill"),
            "remove-skill" => self.tr("移除技能", "Remove skill"),
            "mcp" => self.tr("分配 MCP", "Assign MCP"),
            "remove-mcp" => self.tr("移除 MCP", "Remove MCP"),
            "prompt" => self.tr("追加提示词", "Append prompt"),
            _ => unreachable!(),
        };
        let notice = format!("{label} · {source}/{id} → {}", self.agent);
        self.message = format!("{notice}\n{detail}");
        self.pending = Some(action);
        Ok(())
    }
    fn confirm(&mut self, action: Pending) -> Result<()> {
        let done = self.tr("已保存", "Saved");
        let notice: String = match action {
            Pending::Quit => return Ok(()),
            Pending::DiscardProvider => {
                self.form = None;
                return Ok(());
            }
            Pending::Update(release) => {
                let settings = updates::Settings::load(self.root)?;
                let done = self.tr("已更新，请重新启动 Pica", "Updated. Restart Pica");
                self.worker = Some(Worker::start(
                    format!("Pica {}", release.version()),
                    move |write| {
                        release.install_before_write(&settings, || write.begin())?;
                        Ok(done.into())
                    },
                ));
                return Ok(());
            }
            Pending::Copy(from, id) => {
                pica::copy_skill(self.root, from, self.agent, &id)?;
                self.tr("已复制", "Copied").into()
            }
            Pending::Changes(draft) => {
                let message = self.apply_draft(draft)?;
                self.note(message);
                return Ok(());
            }
            Pending::Batch(batch) => {
                let result = self.install_batch(batch);
                if result.is_ok() && self.selection.multi() {
                    self.selection.batch = SkillBatch::default();
                    self.back_to_skills();
                }
                self.reload()?;
                self.note(result?);
                return Ok(());
            }
            Pending::Files { files, codex_model } => {
                agents::save_all(&files)?;
                if codex_model && let Some(stale) = StaleCatalog::detect(self.root) {
                    self.reload()?;
                    self.offer_codex_restart(stale, true);
                    return Ok(());
                }
                done.into()
            }
            Pending::RestartCodex(stale) => {
                ensure!(
                    self.worker.is_none(),
                    self.tr("请等待当前任务完成", "Wait for the current task to finish")
                );
                let done = self.tr(
                    "后台已重启，重新打开 Codex 后用 /model 查看",
                    "Daemon restarted. Reopen Codex and check /model",
                );
                let changed = self.tr(
                    "后台或配置已变化，未重启",
                    "Daemon or configuration changed. Restart skipped",
                );
                let unavailable = self.tr(
                    "无法确认 Codex 后台正在运行，未重启",
                    "Could not verify a running Codex daemon. Restart skipped",
                );
                let failed = self.tr("Codex 后台重启失败", "Codex daemon restart failed");
                let timeout = self.tr(
                    "等待 Codex 超时，请检查后台状态",
                    "Codex timed out. Check daemon status",
                );
                self.worker = Some(Worker::start(
                    self.tr("重启 Codex 后台", "Restart Codex daemon").into(),
                    move |write| {
                        write.begin()?;
                        stale.restart().map_err(|err| {
                            let reason = match err {
                                RestartError::Changed => changed,
                                RestartError::Unavailable => unavailable,
                                RestartError::Failed => failed,
                                RestartError::Timeout => timeout,
                            };
                            anyhow::anyhow!("{reason} · codex --no-daemon")
                        })?;
                        Ok(done.into())
                    },
                ));
                return Ok(());
            }
            Pending::Skill(kind) => {
                let (name, id, _) = self.selected()?;
                self.store
                    .source(&name)
                    .context(self.tr("提供商不存在", "Provider unavailable"))?
                    .apply(self.root, self.agent, kind, &id)?;
                done.into()
            }
            Pending::LocalSkill {
                agent,
                source,
                id,
                kind,
            } => {
                if source.is_empty() {
                    self.delete_local_skill(agent, &id)?
                } else {
                    self.store
                        .source(&source)
                        .context(self.tr("提供商不存在", "Provider unavailable"))?
                        .apply(self.root, agent, kind, &id)?
                }
            }
            Pending::Remove => {
                let (name, _, _) = self.selected()?;
                Store::change(self.root, |store| store.remove(&name))?;
                done.into()
            }
        };
        self.note(notice);
        self.reload()
    }
    fn handle_key(&mut self, key: KeyEvent, height: usize) -> Result<bool> {
        let text_input = self.pending.is_none()
            && !self.help
            && self.message.is_empty()
            && (self.typing || self.form.is_some() || self.model_choice.is_some());
        if command_modifiers(key) {
            let alt_gr = key
                .modifiers
                .contains(KeyModifiers::CONTROL | KeyModifiers::ALT);
            if text_input && alt_gr && matches!(key.code, Char(_)) {
                return self.key(key.code, height);
            }
            if text_input && key.modifiers.contains(KeyModifiers::CONTROL) && !alt_gr {
                if let Some(form) = &mut self.form {
                    form.control(key.code);
                } else if self.model_choice.is_some() {
                    let Some(choice) = &mut self.model_choice else {
                        return Ok(true);
                    };
                    match key.code {
                        Char('u') => choice.query.clear(),
                        Char('w') => delete_word(&mut choice.query),
                        _ => return Ok(true),
                    }
                    self.refilter_model_choice()?;
                } else {
                    match key.code {
                        Char('u') => self.query.clear(),
                        Char('w') => delete_word(&mut self.query),
                        Char('n') => {
                            self.index = (self.index + 1).min(self.rows.len().saturating_sub(1));
                            return Ok(true);
                        }
                        Char('p') => {
                            self.index = self.index.saturating_sub(1);
                            return Ok(true);
                        }
                        _ => return Ok(true),
                    }
                    self.index = 0;
                    self.filter();
                }
            }
            if matches!(key.code, Char(_)) {
                return Ok(true);
            }
        }
        let keep_running = self.key(key.code, height)?;
        Ok(keep_running || !self.request_exit())
    }

    fn note(&mut self, message: impl Into<String>) {
        self.notice = Some((message.into(), Instant::now() + Duration::from_secs(3)));
    }

    fn must_scroll(&self) -> bool {
        matches!(
            self.pending,
            Some(Pending::Files { .. } | Pending::RestartCodex(_))
        ) && self.scroll < self.max_scroll
    }
    fn key(&mut self, key: event::KeyCode, height: usize) -> Result<bool> {
        self.notice = None;
        if self.effort.is_some() {
            self.effort_key(key)?;
            return Ok(true);
        }
        // A repeated 'y' from saving the files must never restart a daemon.
        let confirm = if matches!(self.pending, Some(Pending::RestartCodex(_))) {
            Char('R')
        } else {
            Char('y')
        };
        if key == confirm && self.must_scroll() {
            return Ok(true);
        }
        if self.help || !self.message.is_empty() {
            let limit = self.max_scroll;
            let offset = self.scroll.min(limit);
            let step = u16::try_from(height).unwrap_or(u16::MAX);
            match key {
                Up | Char('k') => self.scroll = offset.saturating_sub(1),
                Down | Char('j') => self.scroll = offset.saturating_add(1).min(limit),
                PageUp => self.scroll = offset.saturating_sub(step),
                PageDown => self.scroll = offset.saturating_add(step).min(limit),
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
            if matches!(
                key,
                Up | Down | Char('j' | 'k') | PageUp | PageDown | Home | End
            ) {
                return Ok(true);
            }
        }
        if self.pending.is_some() {
            if key == confirm || matches!(key, Char('n') | Esc) {
                self.message.clear();
                if let Some(action) = self.pending.take()
                    && key == confirm
                {
                    if matches!(action, Pending::Quit) {
                        return Ok(false);
                    }
                    self.confirm(action)?;
                }
            }
            return Ok(true);
        }
        if self.local_choice.is_some() {
            self.local_choice_key(key)?;
            return Ok(true);
        }
        if self.model_choice.is_some() {
            self.model_choice_key(key)?;
            return Ok(true);
        }
        if self.agent_settings.is_some() {
            self.agent_settings_key(key)?;
            return Ok(true);
        }
        if self.form.is_some() {
            self.provider_key(key)?;
            return Ok(true);
        }
        if self.picker.is_some() && key == Esc {
            self.leave_picker();
            return Ok(true);
        }
        if self.typing {
            match key {
                Enter if self.picker.is_some() => {
                    self.plan(false)?;
                    return Ok(true);
                }
                Down if self.picker.is_some() => {
                    self.index = (self.index + 1).min(self.rows.len().saturating_sub(1));
                    return Ok(true);
                }
                Up if self.picker.is_some() => {
                    self.index = self.index.saturating_sub(1);
                    return Ok(true);
                }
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
        if matches!(kind, "agent" | "skill") && self.selection_key(key)? {
            return Ok(true);
        }
        match key {
            Char('n') => self.form = Some(provider::Form::new()?),
            Char('L') => {
                let mut prefs = pica::Preferences::load(self.root)?;
                prefs.english = !self.english;
                prefs.save(self.root)?;
                self.english = !self.english;
                self.reload()?;
            }
            Char('q') => {
                let count = self.selection.unapplied_count();
                if count == 0 {
                    return Ok(false);
                }
                self.message = if self.english {
                    format!("{count} unapplied changes or selections. Quit?")
                } else {
                    format!("还有 {count} 项改动或选择未应用，退出？")
                };
                self.pending = Some(Pending::Quit);
            }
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
            Char('@') if matches!(kind, "skill" | "model") => {
                self.picker = Some((self.query.clone(), Some(self.selected()?), true));
                self.switch(1);
                self.typing = true;
            }
            Char('a') => {
                if kind != "agent" {
                    self.picker = Some((self.query.clone(), self.selected().ok(), false));
                    self.switch(1);
                }
            }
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
            Char('A' | 'I' | ' ') if kind == "skill" => self.mark_skills(key)?,
            Char('A' | 'I') if kind == "model" => {
                for (name, id, _) in &self.rows {
                    let item = (name.clone(), id.clone());
                    if key == Char('A') || !self.marked_models.remove(&item) {
                        self.marked_models.insert(item);
                    }
                }
            }
            Char(' ') if kind == "model" => {
                let (source, id, _) = self.selected()?;
                let item = (source, id);
                if !self.marked_models.remove(&item) {
                    self.marked_models.insert(item);
                }
            }
            Char('f') if kind == "model" && !self.marked_models.is_empty() => {
                Store::change(self.root, |store| {
                    let enable = !self.marked_models.is_subset(&store.favorites);
                    for (source, id) in &self.marked_models {
                        store.favorite(source, id, enable)?;
                    }
                    Ok(String::new())
                })?;
                self.marked_models.clear();
                self.reload()?;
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
            Char('x') if kind == "model" => self.marked_models.clear(),
            Char('x') if kind == "skill" => self.reset_draft(),
            Char('b') if kind == "skill" => {
                if self.draft().is_some() {
                    self.preview_draft()?;
                } else {
                    self.note(self.tr("没有待应用的改动", "No pending changes"));
                }
            }
            Enter if kind == "skill" => {
                if let Some((source, id)) = self.selected_local_skill()? {
                    self.open_local_choice(&source, &id, false)?;
                } else if self.draft().is_some() {
                    self.preview_draft()?;
                } else {
                    self.plan(false)?;
                }
            }
            Char('d') if kind == "skill" => {
                if let Some((source, id)) = self.selected_local_skill()? {
                    self.open_local_choice(&source, &id, true)?;
                } else {
                    self.mark_skills(key)?;
                }
            }
            Char('u') if kind == "skill" => {
                let mut prefs = pica::Preferences::load(self.root)?;
                prefs.auto_update_skills = !prefs.auto_update_skills;
                prefs.save(self.root)?;
                self.auto_update = prefs.auto_update_skills;
                self.note(format!(
                    "{}: {}",
                    self.tr("自动更新技能", "Auto-update skills"),
                    if self.auto_update {
                        self.tr("开", "On")
                    } else {
                        self.tr("关", "Off")
                    }
                ));
            }
            Char('d') if matches!(kind, "provider" | "mcp") => self.plan(true)?,
            Enter if kind == "agent" && self.picker.is_none() => self.open_agent_settings()?,
            Enter => self.plan(false)?,
            Char('F') if kind == "agent" => {
                self.detected_only = !self.detected_only;
                self.index = 0;
                self.filter();
            }
            Char('t') if kind == "agent" => self.open_effort()?,
            Char('r') => self.reload()?,
            Char('s') => {
                let english = self.english;
                let root = self.root.to_owned();
                let name = if kind == "provider" {
                    Some(self.selected()?.0)
                } else {
                    None
                };
                ensure!(
                    self.worker.is_none(),
                    "{}",
                    self.tr("已有任务正在运行", "A task is already running")
                );
                let target = name
                    .clone()
                    .unwrap_or_else(|| self.tr("全部提供商", "All providers").into());
                self.worker = Some(Worker::start(target, move |write| {
                    Store::sync_at(&root, name.as_deref(), english, || write.begin())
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
    std::fs::write(
        dir.join("SKILL.md"),
        "\u{feff}---\r\ndescription: >-\r\n  Audit\r\n  dependencies\r\n---\r\n",
    )?;
    std::fs::write(root.join(".codex/config.toml"), "model = 'my-model'")?;
    let mut app = App::new(root, true)?;
    app.key(Char('4'), 10)?;
    let key = (String::new(), "review".to_string());
    assert!(app.inventory.checked.contains(&key));
    assert!(app.selected()?.2.contains("codex"));
    app.query = "dependencies".to_owned();
    app.filter();
    assert!(app.selected()?.2.contains("Audit dependencies"));
    app.query.clear();
    app.filter();
    app.key(Char('d'), 10)?;
    let menu = app.local_choice.as_ref().context("local menu")?;
    assert_eq!(menu.cursor, 1);
    app.key(Esc, 10)?;
    assert!(app.local_choice.is_none());
    app.key(Char('a'), 10)?;
    assert!(app.selected()?.2.contains("my-model"));
    app.key(Down, 10)?;
    app.key(Enter, 10)?;
    assert_eq!((app.page, app.agent), (3, "claude"));
    assert!(!app.inventory.checked.contains(&key));
    for code in [Enter, Esc, Enter, Enter, Char('y')] {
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
    assert!(screen.contains("3 chars") && !screen.contains("en3"));
    app.form
        .as_mut()
        .expect("provider form")
        .paste("\r\n456789");
    app.key(Home, 2)?;
    app.key(Char('x'), 2)?;
    terminal.draw(|frame| app.draw(frame))?;
    let screen = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(screen.contains("10 chars") && screen.contains("6789"));
    app.key(Esc, 2)?;
    assert!(matches!(app.pending, Some(Pending::DiscardProvider)));
    app.key(Char('n'), 2)?;
    assert!(app.form.is_some());
    app.key(Esc, 2)?;
    app.key(Char('y'), 2)?;
    assert!(app.form.is_none() && app.store.sources.is_empty());
    assert!(!temp.path().join(".pica/state.json").exists());
    Ok(())
}

#[test]
fn language_switch_refreshes_rows_and_preserves_preferences() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    pica::Preferences {
        sync_minutes: 30,
        ..Default::default()
    }
    .save(root)?;
    let mut app = App::new(root, false)?;
    app.switch(1);
    let original = app.rows.clone();
    assert!(!original.is_empty());
    app.key(Char('L'), 10)?;
    assert!(app.english);
    assert_ne!(original, app.rows);
    let prefs = pica::Preferences::load(root)?;
    assert!(prefs.english);
    assert_eq!(prefs.sync_minutes, 30);
    app.key(Char('L'), 10)?;
    assert_eq!(app.rows, original);
    assert!(!pica::Preferences::load(root)?.english);
    app.key(Char('/'), 10)?;
    app.key(Char('l'), 10)?;
    assert_eq!(app.query, "l");
    Ok(())
}

#[test]
fn skill_auto_update_toggle_persists() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mut app = App::new(root, true)?;
    app.switch(3);
    app.key(Char('u'), 12)?;
    assert!(app.auto_update);
    assert!(pica::Preferences::load(root)?.auto_update_skills);
    app.key(Char('u'), 12)?;
    assert!(!app.auto_update);
    assert!(!pica::Preferences::load(root)?.auto_update_skills);
    Ok(())
}

#[test]
fn terminal_thinking_level_picker_updates_agent_option() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let path = root.join(".codex/config.toml");
    std::fs::create_dir_all(path.parent().expect("config directory"))?;
    std::fs::write(
        &path,
        "model = \"demo\"\nmodel_reasoning_effort = \"low\"\n",
    )?;
    let mut app = App::new(root, true)?;
    app.switch(1);
    let index = app
        .rows
        .iter()
        .position(|row| row.1 == "codex")
        .expect("codex row");
    app.index = index;
    app.key(Char('t'), 10)?;
    let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(84, 24))?;
    terminal.draw(|frame| app.draw(frame))?;
    let screen = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(
        screen.contains("Thinking level · Codex") && screen.contains("Agent default"),
        "{screen}"
    );
    let choice = app.effort.as_ref().expect("thinking picker");
    assert_eq!(choice.options[choice.cursor].0, "low");
    assert_eq!(choice.current, choice.cursor);
    let high = choice
        .options
        .iter()
        .position(|(value, _)| *value == "high")
        .expect("high option");
    while app.effort.as_ref().expect("picker").cursor < high {
        app.key(Down, 10)?;
    }
    app.key(Enter, 10)?;
    assert!(app.effort.is_none());
    assert!(std::fs::read_to_string(&path)?.contains("model_reasoning_effort = \"high\""));
    assert_eq!(
        app.inventory
            .thinking
            .get("codex")
            .and_then(|value| value.as_deref()),
        Some("high")
    );
    app.key(Char('t'), 10)?;
    app.key(Home, 10)?;
    app.key(Enter, 10)?;
    assert!(!std::fs::read_to_string(&path)?.contains("model_reasoning_effort"));
    assert_eq!(
        app.inventory
            .thinking
            .get("codex")
            .and_then(|value| value.as_deref()),
        None
    );
    Ok(())
}

#[test]
fn thinking_picker_keeps_current_and_custom_values() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let codex = root.join(".codex/config.toml");
    std::fs::create_dir_all(codex.parent().expect("config directory"))?;
    std::fs::write(
        &codex,
        "model = \"demo\"\nmodel_reasoning_effort = \"max\"\n",
    )?;
    let claude_dir = root.join(".claude");
    std::fs::create_dir_all(&claude_dir)?;
    let claude = claude_dir.join("settings.json");
    std::fs::write(
        &claude,
        "{\"env\":{\"CLAUDE_CODE_EFFORT_LEVEL\":\"ultra\"}}",
    )?;

    let mut app = App::new(root, true)?;
    app.open_effort_for("codex")?;
    let choice = app.effort.as_ref().expect("codex thinking picker");
    assert_eq!(choice.options[choice.cursor].0, "max");
    assert_eq!(choice.current, choice.cursor);
    app.key(Esc, 10)?;

    app.open_effort_for("claude")?;
    let choice = app.effort.as_ref().expect("claude thinking picker");
    assert_eq!(choice.options[choice.cursor].0, "ultra");
    assert_eq!(choice.current, choice.cursor);
    app.key(Enter, 10)?;
    assert!(app.effort.is_none());
    assert!(std::fs::read_to_string(&claude)?.contains("ultra"));
    Ok(())
}

#[test]
fn agent_settings_switch_model_and_thinking_for_one_agent() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let config = root.join(".codex/config.toml");
    std::fs::create_dir_all(config.parent().expect("config directory"))?;
    std::fs::write(
        &config,
        "model = \"old\"\nmodel_provider = \"old\"\nmodel_reasoning_effort = \"low\"\n",
    )?;
    Store::change(root, |store| {
        let pages = pica::plugins::pages()?;
        let mut source = pica::Source::new(
            pages[0],
            "https://example.org/v1",
            "key".into(),
            "vendor/gpt-a",
        )?;
        source.models.insert("vendor/gpt-a".into(), "vendor".into());
        source.models.insert("vendor/gpt-b".into(), "vendor".into());
        store.sources.insert("magpie".into(), source);
        let mut incompatible = pica::Source::new(
            pages[2],
            "https://example.org/anthropic",
            "key".into(),
            "claude-x",
        )?;
        incompatible
            .models
            .insert("claude-y".into(), "anthropic".into());
        store.sources.insert("anthropic".into(), incompatible);
        Ok(String::new())
    })?;

    let mut app = App::new(root, true)?;
    app.switch(1);
    let index = app
        .rows
        .iter()
        .position(|row| row.1 == "codex")
        .expect("codex row");
    app.index = index;
    app.key(Enter, 10)?;
    assert!(app.agent_settings.is_some());
    assert_eq!(app.agent, "codex");

    app.key(Enter, 10)?;
    assert!(app.agent_settings.is_none() && app.model_choice.is_some());
    let choice = app.model_choice.as_ref().expect("model picker");
    assert!(choice.rows.iter().all(|row| row.0 == "magpie"));
    assert!(!choice.rows.iter().any(|row| row.1.starts_with("claude")));
    for ch in "gpt-b".chars() {
        app.key(Char(ch), 10)?;
    }
    assert_eq!(app.model_choice.as_ref().expect("picker").rows.len(), 1);
    app.key(Enter, 10)?;
    assert!(app.model_choice.is_none());
    assert!(app.pending.is_some());
    assert!(
        app.message
            .contains("Configure model · magpie/vendor/gpt-b → codex"),
        "{}",
        app.message
    );
    app.key(Char('y'), 10)?;
    assert!(std::fs::read_to_string(&config)?.contains("model = \"vendor/gpt-b\""));

    app.key(Enter, 10)?;
    app.key(Down, 10)?;
    app.key(Enter, 10)?;
    assert!(app.agent_settings.is_none() && app.effort.is_some());
    let high = app
        .effort
        .as_ref()
        .expect("thinking picker")
        .options
        .iter()
        .position(|(value, _)| value == "high")
        .expect("high option");
    while app.effort.as_ref().expect("picker").cursor < high {
        app.key(Down, 10)?;
    }
    app.key(Enter, 10)?;
    assert!(app.effort.is_none());
    assert!(std::fs::read_to_string(&config)?.contains("model_reasoning_effort = \"high\""));
    let pid = root.join(".codex/app-server-daemon/daemon.pid");
    std::fs::create_dir_all(pid.parent().unwrap())?;
    std::fs::write(&pid, r#"{"pid":1234}"#)?;
    std::fs::File::options()
        .write(true)
        .open(&pid)?
        .set_modified(std::time::UNIX_EPOCH)?;
    app.request_model("codex", "magpie", "vendor/gpt-a")?;
    app.key(Char('y'), 10)?;
    assert!(app.message.contains("Settings saved") && app.message.contains("codex --no-daemon"));
    assert!(app.message.contains("queued tasks"));
    app.key(Char('y'), 10)?;
    app.key(Enter, 10)?;
    assert!(matches!(app.pending, Some(Pending::RestartCodex(_))));
    app.key(Char('n'), 10)?;
    assert!(app.pending.is_none() && app.worker.is_none());
    assert!(std::fs::read_to_string(&config)?.contains("vendor/gpt-a"));
    for key in [Enter, End, Enter] {
        app.key(key, 10)?;
    }
    assert!(matches!(app.pending, Some(Pending::RestartCodex(_))));
    let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(40, 10))?;
    terminal.draw(|frame| app.draw(frame))?;
    assert!(app.max_scroll > 0);
    app.key(Char('R'), 10)?;
    assert!(app.worker.is_none());
    app.key(Esc, 10)?;
    assert!(app.pending.is_none());
    Ok(())
}

#[test]
fn terminal_modals_fit_narrow_layout_and_name_minimum_size() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let config = root.join(".codex/config.toml");
    std::fs::create_dir_all(config.parent().expect("config directory"))?;
    std::fs::write(&config, "model = \"demo\"\n")?;
    Store::change(root, |store| {
        let mut source = pica::Source::new(
            pica::plugins::pages()?[0],
            "https://example.org/v1",
            "key".into(),
            "vendor/gpt-a",
        )?;
        source.models.insert("vendor/gpt-a".into(), "vendor".into());
        source.models.insert("vendor/gpt-b".into(), "vendor".into());
        store.sources.insert("magpie".into(), source);
        Ok(String::new())
    })?;

    let mut app = App::new(root, true)?;
    app.switch(1);
    let index = app
        .rows
        .iter()
        .position(|row| row.1 == "codex")
        .expect("codex row");
    app.index = index;
    app.key(Enter, 16)?;
    let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(60, 16))?;
    terminal.draw(|frame| app.draw(frame))?;
    let screen = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(
        screen.contains("Agent settings · Codex")
            && screen.contains("Switch model")
            && screen.contains("Thinking level"),
        "{screen}"
    );
    app.key(Enter, 16)?;
    terminal.draw(|frame| app.draw(frame))?;
    let screen = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(
        screen.contains("Switch model · Codex") && screen.contains("2/2"),
        "{screen}"
    );
    let mut tiny = Terminal::new(ratatui::backend::TestBackend::new(39, 9))?;
    tiny.draw(|frame| app.draw(frame))?;
    let screen = tiny
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(screen.contains("40×10"), "{screen}");
    Ok(())
}

#[test]
fn filtered_marks_and_quick_target_preserve_search() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    Store::change(root, |store| {
        let mut source = pica::Source::new(
            pica::plugins::pages()?[1],
            "https://example.org/v1",
            "key".into(),
            "alpha-one",
        )?;
        for name in ["alpha-one", "alpha-two", "other"] {
            source.models.insert(name.into(), "test".into());
            source
                .skills
                .insert(name.into(), [("SKILL.md".into(), "aGk=".into())].into());
        }
        store.sources.insert("test".into(), source);
        Ok(String::new())
    })?;
    let mut app = App::new(root, true)?;
    for code in [
        Char('1'),
        Char('A'),
        Char('/'),
        Char('a'),
        Char('l'),
        Enter,
        Char('I'),
    ] {
        app.key(code, 10)?;
    }
    assert_eq!(app.marked_models.len(), 1);
    app.key(Char('f'), 10)?;
    assert!(
        app.store
            .favorites
            .contains(&("test".into(), "other".into()))
    );
    for code in [Down, Char('@'), Char('c'), Char('o'), Char('d'), Enter] {
        app.key(code, 10)?;
    }
    assert!(matches!(app.pending, Some(Pending::Files { .. })));
    assert_eq!(app.query, "al");
    assert_eq!(app.selected()?.1, "alpha-two");
    app.key(Esc, 10)?;
    for code in [
        Char('4'),
        Char('/'),
        Char('a'),
        Char('l'),
        Enter,
        Char('A'),
        Char('I'),
        Char('A'),
        Char('@'),
        Char('c'),
        Char('l'),
        Char('a'),
        Char('u'),
        Char('d'),
        Char('e'),
        Enter,
    ] {
        app.key(code, 10)?;
    }
    assert_eq!(app.agent, "claude");
    assert_eq!(app.query, "al");
    assert!(matches!(&app.pending, Some(Pending::Batch(batch)) if batch.skills.len()==2));
    assert!(pica::local(root, "claude")?.is_empty());
    app.key(Char('y'), 10)?;
    assert_eq!(pica::local(root, "claude")?, ["alpha-one", "alpha-two"]);
    assert!(pica::local(root, "codex")?.is_empty());
    Ok(())
}

#[cfg(test)]
mod skill_tests;

#[test]
fn modified_keys_keep_commands_and_text_separate() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut app = App::new(home.path(), true)?;
    let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(80, 24))?;
    for ch in ['d', 'n', 'y', 'q'] {
        assert!(app.handle_key(KeyEvent::new(Char(ch), KeyModifiers::CONTROL), 12)?);
        assert!(app.form.is_none() && app.pending.is_none());
    }
    app.key(Char('n'), 12)?;
    for (ch, modifiers) in [
        ('u', KeyModifiers::NONE),
        ('u', KeyModifiers::CONTROL),
        ('€', KeyModifiers::CONTROL | KeyModifiers::ALT),
    ] {
        app.handle_key(KeyEvent::new(Char(ch), modifiers), 12)?;
    }
    terminal.draw(|frame| app.draw(frame))?;
    let screen = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(screen.contains("€▏") && !screen.contains("u€"));
    Ok(())
}

#[test]
fn slow_worker_can_exit_before_writing_but_finishes_an_active_write() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut app = App::new(temp.path(), true)?;
    let (resume, paused) = std::sync::mpsc::channel();
    app.worker = Some(Worker::start("Slow provider".into(), move |write| {
        paused.recv()?;
        write.begin()?;
        Ok("saved".into())
    }));
    let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(80, 24))?;
    terminal.draw(|frame| app.draw(frame))?;
    let screen = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(screen.contains("Slow provider") && screen.contains("Ctrl+C Quit"));
    assert!(app.request_exit());
    resume.send(())?;
    assert!(
        app.worker
            .take()
            .expect("worker")
            .job
            .join()
            .expect("joined")
            .is_err()
    );

    let (resume, paused) = std::sync::mpsc::channel();
    let (started, writing) = std::sync::mpsc::channel();
    app.worker = Some(Worker::start("Slow provider".into(), move |write| {
        write.begin()?;
        started.send(())?;
        paused.recv()?;
        Ok("saved".into())
    }));
    writing.recv_timeout(Duration::from_secs(2))?;
    assert!(!app.request_exit());
    terminal.draw(|frame| app.draw(frame))?;
    let screen = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(screen.contains("Writing changes before exit"));
    resume.send(())?;
    assert!(
        app.worker
            .take()
            .expect("worker")
            .job
            .join()
            .expect("joined")
            .is_ok()
    );
    Ok(())
}

#[test]
fn lightweight_notice_leaves_the_next_command_available() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut app = App::new(temp.path(), true)?;
    app.note("Saved");
    let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(80, 24))?;
    terminal.draw(|frame| app.draw(frame))?;
    let buffer = terminal.backend().buffer();
    let footer = buffer.content()[80 * 23..]
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(footer.contains("Saved"));
    app.key(Char('4'), 16)?;
    assert_eq!(app.page, 3);
    assert!(app.notice.is_none());
    Ok(())
}

#[test]
fn picker_preview_summarizes_large_catalogs_without_exposing_keys() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut source = pica::Source::new(
        pica::plugins::pages()?[0],
        "https://example.org",
        "secret-token".into(),
        "",
    )?;
    for i in 0..100 {
        source.models.insert(format!("demo-{i}"), "vendor".into());
    }
    for id in ["codex", "opencode", "pi", "dsh", "hermes", "cline", "omp"] {
        let files = source.changes(temp.path(), id, "model", "demo-42")?;
        let text = preview_changes(&files, agents::get(id)?.model);
        assert!(text.contains("models: 0 → 100"), "{id}");
        assert!(
            text.lines().count() < 100 && !text.contains("secret-token"),
            "{id}"
        );
    }
    Ok(())
}

#[test]
fn long_config_preview_requires_scrolling_and_masks_credentials() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut app = App::new(temp.path(), true)?;
    let path = temp.path().join("preview.toml");
    let mut bytes = b"model = 'after'\nkey = 'private-token'\n".to_vec();
    bytes.extend(b"# comment\n".repeat(32));
    let changes = vec![(path.clone(), Vec::new(), bytes)];
    app.message = preview_changes(&changes, "");
    assert!(app.message.contains("+ model: after") && !app.message.contains("private-token"));
    app.pending = Some(Pending::Files {
        files: changes,
        codex_model: false,
    });
    let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(80, 12))?;
    terminal.draw(|frame| app.draw(frame))?;
    assert!(app.max_scroll > 0);
    app.key(Char('y'), 4)?;
    assert!(!path.exists());
    app.key(End, 4)?;
    app.key(Char('y'), 4)?;
    assert!(path.is_file());
    Ok(())
}

#[test]
fn target_picker_has_a_return_path_without_rows() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut app = App::new(temp.path(), true)?;
    app.switch(4);
    app.key(Char('a'), 16)?;
    let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(80, 24))?;
    terminal.draw(|frame| app.draw(frame))?;
    let output = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(output.contains("Choose Agent for MCP") && output.contains("Esc Back"));
    app.key(Esc, 16)?;
    assert_eq!(app.page, 4);
    app.switch(3);
    app.key(Char('2'), 16)?;
    assert_eq!(app.page, 1);
    assert!(!app.selection.multi());
    Ok(())
}

#[test]
fn tui_tables_show_current_models_and_keep_focus_without_color() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut app = App::new(temp.path(), true)?;
    app.switch(0);
    app.no_color = true;
    app.rows = vec![("provider".into(), "running-model".into(), "Vendor A".into())];
    app.inventory.current_model = Some((Some("provider".into()), "running-model".into()));
    let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(100, 24))?;
    terminal.draw(|frame| app.draw(frame))?;
    let cells = terminal.backend().buffer().content();
    let text = cells.iter().map(|cell| cell.symbol()).collect::<String>();
    assert!(text.contains("Vendor") && text.contains("● running-model"));
    assert!(
        cells
            .iter()
            .any(|cell| cell.modifier.contains(ratatui::style::Modifier::REVERSED))
    );
    assert!(
        cells
            .iter()
            .all(|cell| cell.fg == Color::Reset && cell.bg == Color::Reset)
    );
    app.switch(1);
    app.key(Char('F'), 16)?;
    assert!(app.detected_only && app.rows.is_empty());
    Ok(())
}
