use super::*;
use pica::plugins::{self, Field, Page};

#[derive(Default)]
pub(super) struct Form {
    pages: Vec<Page>,
    query: String,
    cursor: usize,
    step: usize,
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
            Char('u') => value.clear(),
            Char('w') => delete_word(value),
            _ => return,
        }
        if self.step == 0 {
            self.cursor = 0;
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
            .cyan()
            .title(app.tr(" 添加提供商 ", " Add provider "))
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
                    line.black().on_cyan().bold()
                } else {
                    line
                });
            }
        } else if let Some(page) = self.page() {
            lines.push(
                Line::from(format!(" {} · {}", page.title, page.protocol))
                    .cyan()
                    .bold(),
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
                let value = if i == 2 {
                    "•".repeat(self.values[i].chars().count().min(12))
                } else {
                    self.values[i].clone()
                };
                let line = Line::from(format!(" {label}  {value}{}", if focus { "▏" } else { "" }));
                lines.push(if focus {
                    let line = line.black().on_cyan().bold();
                    if line.width() > inner.width as usize {
                        line.right_aligned()
                    } else {
                        line
                    }
                } else {
                    line
                });
            }
            let hint = match self.step {
                2 if !app.english => page.address,
                3 if !self.values[1].starts_with("https://") => app.tr(
                    "HTTP 明文传输密钥，仅限可信网络",
                    "HTTP sends the key in clear text",
                ),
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
            self.form = None;
            return Ok(());
        }
        let missing = self.tr("没有匹配的提供商", "No matching provider");
        let form = self.form.as_mut().unwrap();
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
            Char(c) => field.push(c),
            Backspace => {
                field.pop();
            }
            BackTab | Up => form.step -= 1,
            Tab | Down => form.step = (form.step + 1).min(last),
            Enter if form.step < last => form.step += 1,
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
                    Store::change(&root, |store| {
                        write.begin()?;
                        ensure!(
                            !store.sources.contains_key(&name),
                            "Provider already exists"
                        );
                        page.save(store, input, false)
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
