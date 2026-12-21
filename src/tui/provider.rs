use super::*;
use pica::plugins::{self, Field, Page};

#[derive(Default)]
pub(super) struct Form {
    pages: Vec<Page>,
    query: String,
    cursor: usize,
    step: usize,
    caret: usize,
    edited: bool,
    values: [String; 4],
}

impl Form {
    pub(super) fn control(&mut self, key: event::KeyCode) {
        let value = if self.step == 0 {
            &mut self.query
        } else {
            &mut self.values[self.step - 1]
        };
        match key {
            Char('u') => {
                value.clear();
                self.caret = 0;
            }
            Char('w') if self.step == 0 => delete_word(value),
            Char('w') => {
                let mut prefix = value[..self.caret].to_owned();
                delete_word(&mut prefix);
                value.replace_range(prefix.len()..self.caret, "");
                self.caret = prefix.len();
            }
            _ => return,
        }
        if self.step == 0 {
            self.cursor = 0;
        } else {
            self.edited = true;
        }
    }

    pub(super) fn paste(&mut self, value: &str) {
        let value: String = value.chars().filter(|ch| !ch.is_control()).collect();
        if self.step == 0 {
            self.query.push_str(&value);
            self.cursor = 0;
        } else {
            self.values[self.step - 1].insert_str(self.caret, &value);
            self.caret += value.len();
            self.edited |= !value.is_empty();
        }
    }

    pub(super) fn new() -> Result<Self> {
        let mut pages = plugins::pages()?;
        pages.sort_by_key(|page| !page.url.is_empty());
        Ok(Self {
            pages,
            ..Self::default()
        })
    }

    fn choices(&self) -> Vec<(usize, Page)> {
        let query = self.query.to_lowercase();
        self.pages
            .iter()
            .copied()
            .enumerate()
            .filter(|(i, page)| {
                if let Ok(number) = query.parse::<usize>() {
                    i + 1 == number
                } else {
                    format!("{} {}", page.id, page.title)
                        .to_lowercase()
                        .contains(&query)
                }
            })
            .collect()
    }

    fn page(&self) -> Option<Page> {
        self.choices().get(self.cursor).map(|entry| entry.1)
    }

    pub(super) fn draw(&self, app: &App, frame: &mut Frame) {
        let area = frame.area();
        let last = self.page().is_some_and(|page| {
            self.step
                == if page.form.fields.contains(&Field::Model) {
                    4
                } else {
                    3
                }
        });
        let block = Block::bordered()
            .border_style(accent_style())
            .title(if self.step == 0 {
                app.tr(" 1/2 选择类型 ", " 1/2 Choose type ")
            } else {
                app.tr(" 2/2 填写连接 ", " 2/2 Connection ")
            })
            .title_bottom(if last {
                app.tr(
                    " ↑↓ 编辑 · Enter 保存 · Esc 取消 ",
                    " ↑↓ Edit · Enter Save · Esc Cancel ",
                )
            } else {
                app.tr(
                    " ↑↓ 选择 · Enter 继续 · Esc 取消 ",
                    " ↑↓ Select · Enter Next · Esc Cancel ",
                )
            });
        let inner = block.inner(area);
        frame.render_widget(ratatui::widgets::Clear, area);
        frame.render_widget(block, area);
        let mut lines = vec![];
        if self.step == 0 {
            lines.push(
                Line::from(format!(
                    "{} {}▏",
                    app.tr("编号或名称", "Number or name"),
                    self.query
                ))
                .bold(),
            );
            let choices = self.choices();
            if choices.is_empty() {
                lines.push(
                    app.tr(
                        "没有匹配项 · Backspace 删除",
                        "No match · Backspace to edit",
                    )
                    .into(),
                );
            }
            let height = inner.height as usize - 1;
            let start = self
                .cursor
                .saturating_sub(height / 2)
                .min(choices.len().saturating_sub(height));
            for (pos, (index, page)) in choices.iter().enumerate().skip(start).take(height) {
                let line = Line::from(format!(" {:>2}  {} · {}", index + 1, page.title, page.id));
                lines.push(if pos == self.cursor {
                    line.style(selected_style())
                } else {
                    line
                });
            }
        } else if let Some(page) = self.page() {
            lines.push(
                Line::from(format!(" {} · {}", page.title, page.protocol))
                    .style(accent_style().add_modifier(ratatui::style::Modifier::BOLD)),
            );
            for (i, label) in [
                app.tr("名称", "Name"),
                app.tr("地址", "URL"),
                app.tr("密钥", "API Key"),
                app.tr("模型", "Model"),
            ]
            .iter()
            .enumerate()
            {
                if i == 3 && !page.form.fields.contains(&Field::Model) {
                    break;
                }
                let focus = i + 1 == self.step;
                let value = &self.values[i];
                let shown = if value.is_empty() {
                    match i {
                        0 => app.tr("例如 work", "e.g. work").to_owned(),
                        1 => {
                            if page.url.is_empty() {
                                "https://example.com/v1".into()
                            } else {
                                page.url.into()
                            }
                        }
                        2 => app.tr("粘贴密钥", "Paste key").to_owned(),
                        _ => app.tr("留空自动发现", "Blank to discover").to_owned(),
                    }
                } else if i == 2 {
                    let count = value.chars().count();
                    let suffix = if count >= 8 {
                        let tail = value.chars().skip(count - 4).collect::<String>();
                        format!(" · ••••{tail}")
                    } else {
                        String::new()
                    };
                    format!("{count} {}{suffix}", app.tr("字符", "chars"))
                } else if focus {
                    format!("{}▏{}", &value[..self.caret], &value[self.caret..])
                } else {
                    value.clone()
                };
                let label = if app.english {
                    format!("{label:<8}")
                } else {
                    format!("{label}  ")
                };
                let line = Line::from(format!(" {label} {shown}"));
                lines.push(if focus {
                    let line = line.style(selected_style());
                    if line.width() > inner.width as usize {
                        line.right_aligned()
                    } else {
                        line
                    }
                } else {
                    line
                });
                if i == 1
                    && !self.values[1].trim().is_empty()
                    && !self.values[1]
                        .trim()
                        .to_ascii_lowercase()
                        .starts_with("https://")
                {
                    lines.push(
                        Line::from(app.tr(" HTTP 明文传输密钥", " HTTP sends keys in clear text"))
                            .yellow(),
                    );
                }
            }
            let hint = match self.step {
                2 if !app.english => page.address,
                2 if page.protocol == "anthropic" => "API base URL without /v1",
                2 => "API endpoint URL, including the path prefix",
                4 => app.tr(
                    "留空自动发现 · Enter 保存",
                    "Blank to discover · Enter Save",
                ),
                _ => app.tr("↑↓ 切换字段 · Shift+Tab 返回", "↑↓ Fields · Shift+Tab Back"),
            };
            lines.push(hint.yellow().into());
        }
        frame.render_widget(Paragraph::new(lines), inner);
    }
}

impl App<'_> {
    pub(super) fn provider_key(&mut self, key: event::KeyCode) -> Result<()> {
        if key == Esc {
            if self.form.as_ref().is_some_and(|form| form.edited) {
                self.message = self
                    .tr(
                        "放弃未保存的提供商草稿？",
                        "Discard the unsaved provider draft?",
                    )
                    .into();
                self.pending = Some(Pending::DiscardProvider);
            } else {
                self.form = None;
            }
            return Ok(());
        }
        let missing = self.tr("没有匹配的提供商", "No matching provider");
        let form = self.form.as_mut().context(missing)?;
        if form.step == 0 {
            match key {
                Up => form.cursor = form.cursor.saturating_sub(1),
                Down => form.cursor = (form.cursor + 1).min(form.choices().len().saturating_sub(1)),
                Char(c) => {
                    form.query.push(c);
                    form.cursor = 0;
                }
                Backspace => {
                    form.query.pop();
                    form.cursor = 0;
                }
                Enter | Tab => {
                    let page = form.page().context(missing)?;
                    form.values = [
                        String::new(),
                        page.url.into(),
                        std::env::var("PICA_KEY").unwrap_or_default(),
                        page.model.into(),
                    ];
                    form.step = 1;
                    form.caret = 0;
                }
                _ => (),
            }
            return Ok(());
        }
        let page = form.page().context(missing)?;
        let last = if page.form.fields.contains(&Field::Model) {
            4
        } else {
            3
        };
        let field = &mut form.values[form.step - 1];
        match key {
            Char(c) if !c.is_control() => {
                field.insert(form.caret, c);
                form.caret += c.len_utf8();
                form.edited = true;
            }
            Backspace if form.caret > 0 => {
                if let Some((index, _)) = field[..form.caret].char_indices().next_back() {
                    field.remove(index);
                    form.caret = index;
                    form.edited = true;
                }
            }
            Left => {
                form.caret = field[..form.caret]
                    .char_indices()
                    .next_back()
                    .map_or(0, |(index, _)| index)
            }
            Right => form.caret += field[form.caret..].chars().next().map_or(0, char::len_utf8),
            Home => form.caret = 0,
            End => form.caret = field.len(),
            BackTab | Up => {
                form.step -= 1;
                form.caret = if form.step == 0 {
                    0
                } else {
                    form.values[form.step - 1].len()
                };
            }
            Tab | Down | Enter if form.step < last => {
                form.step += 1;
                form.caret = form.values[form.step - 1].len();
            }
            Enter => {
                let [name, address, key, model] = form.values.clone();
                let name = name.trim().to_owned();
                pica::valid(&name).context(self.tr("名称无效", "Invalid name"))?;
                ensure!(
                    !self.store.sources.contains_key(&name),
                    self.tr("名称已存在", "Name already exists")
                );
                let root = self.root.to_owned();
                let added = self.tr("已添加提供商", "Provider added");
                ensure!(
                    self.worker.is_none(),
                    "{}",
                    self.tr("已有任务正在运行", "A task is already running")
                );
                let mut worker = Worker::start(name.clone(), move |write| {
                    let capabilities = if page.id == "magpie" {
                        Some(page.probe(&Store::default(), "", &address, key.clone())?)
                    } else {
                        None
                    };
                    let input = plugins::Connection {
                        name: name.clone(),
                        address,
                        key,
                        model,
                        capabilities,
                        ..Default::default()
                    };
                    let mut prepared = Store::default();
                    page.save(&mut prepared, input, false)?;
                    let provider = prepared
                        .sources
                        .remove(&name)
                        .context("Provider missing after setup")?;
                    Store::change(&root, |store| {
                        write.begin()?;
                        ensure!(
                            !store.sources.contains_key(&name),
                            "Provider already exists"
                        );
                        store.sources.insert(name.clone(), provider);
                        Ok(String::new())
                    })?;
                    Ok(format!("{added} · {name}"))
                });
                worker.provider_form = self.form.take();
                self.worker = Some(worker);
            }
            _ => (),
        }
        Ok(())
    }
}
