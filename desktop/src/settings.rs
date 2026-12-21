use super::*;
use nsh_core::{
    platform::Appearance,
    runtime::{
        UpdatePrompt, UpdatePromptOptions, prompt_for_update, set_update_presenter,
        set_updater_transport,
    },
};
use nsh_longbridge as lb;
use pica::{CloseAction, Preferences, Theme, updates};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Startup {
    Loading,
    Unknown,
    Ready(bool),
}

#[cfg(not(test))]
fn startup_state(desired: Option<bool>, invalid_path: &str) -> Result<bool> {
    let path = std::env::current_exe()?;
    let entry = auto_launch::AutoLaunchBuilder::new()
        .set_app_name("Pica")
        .set_app_path(path.to_str().context(invalid_path.to_owned())?)
        .build()?;
    if let Some(enabled) = desired
        && entry.is_enabled()? != enabled
    {
        if enabled {
            entry.enable()?
        } else {
            entry.disable()?
        }
    }
    Ok(entry.is_enabled()?)
}

#[cfg(test)]
fn startup_state(desired: Option<bool>, _invalid_path: &str) -> Result<bool> {
    let path = home()?.join("mock-startup");
    match desired {
        Some(true) => std::fs::write(&path, [])?,
        Some(false) if path.exists() => std::fs::remove_file(&path)?,
        _ => {}
    }
    Ok(path.try_exists()?)
}

fn startup_row(session: Session) -> AnyElement {
    dynamic(move || {
        let mut row = preference(t!("prefs.launch"));
        match session.startup.get() {
            Startup::Loading => {
                row = row.child(text(t!("prefs.launchChecking")).text_sm());
            }
            Startup::Unknown => {
                row = row
                    .child(
                        text(t!("prefs.launchUnknownState"))
                            .text_sm()
                            .text_color(|| theme().muted_foreground),
                    )
                    .child(icon_action(
                        Lucide::RefreshCw,
                        t!("prefs.launchRetry"),
                        lb::ButtonVariant::Outline,
                        move || session.refresh_startup(None),
                    ));
            }
            Startup::Ready(enabled) => {
                row = row.child(
                    lb::switch()
                        .checked(move || enabled)
                        .accessibility_label(t!("prefs.launchToggle"))
                        .on_change(move |checked: &bool| session.refresh_startup(Some(*checked))),
                );
            }
        }
        row.into_element()
    })
    .into_element()
}

pub fn appearance(prefs: Preferences) {
    use nsh_longbridge::labels::Label;
    // The app's selection blue, light and dark: a selected option, tab or
    // navigation row has to read at a glance, on the default neutral theme.
    let selection = nsh_core::element::AdaptiveColor::rgb(0xDBEAFE, 0x1E3A8A);
    let selection_foreground = nsh_core::element::AdaptiveColor::rgb(0x1E40AF, 0xDBEAFE);
    let mut tokens = nsh_core::element::Tokens::default();
    tokens.set_color("toggle-pressed", selection);
    tokens.set_color("toggle-pressed-foreground", selection_foreground);
    tokens.set_color("button-secondary", selection);
    tokens.set_color("button-secondary-foreground", selection_foreground);
    set_tokens(tokens);
    nsh_longbridge::set_translator(|label| {
        Some(
            match label {
                Label::Search => t!("select.search"),
                Label::NoItems => t!("select.empty"),
                Label::Clear | Label::ClearSelection => t!("select.clear"),
                _ => return None,
            }
            .into(),
        )
    });
    nsh_core::i18n::set_locale(nsh_core::platform::Locale::parse(if prefs.english {
        "en-US"
    } else {
        "zh-CN"
    }));
    let choice = prefs.theme;
    nsh_core::element::set_color_scheme(match choice {
        Theme::System => Appearance::System,
        Theme::Light => Appearance::Light,
        Theme::Dark => Appearance::Dark,
    });
}
async fn install_standalone(release: updates::Release) -> Result<()> {
    let result = blocking(move || -> Result<std::path::PathBuf> {
        let exe = std::env::current_exe()?;
        let settings = updates::Settings::load(&home()?)?;
        release.install(&settings)?;
        Ok(exe)
    })
    .await;
    let exe = match result {
        Ok(Ok(exe)) => exe,
        Ok(Err(err)) => return Err(err),
        Err(err) => return Err(anyhow::anyhow!("{err}")),
    };
    updates::restart(&exe)
}

impl Session {
    pub(super) fn refresh_startup(self, desired: Option<bool>) {
        if self.startup.get_untracked() == Startup::Loading {
            return;
        }
        self.startup.set(Startup::Loading);
        let invalid_path = t!("prefs.invalidPath");
        self.task(async move {
            let result = blocking(move || startup_state(desired, &invalid_path)).await;
            let state = match result {
                Ok(Ok(enabled)) => Startup::Ready(enabled),
                _ => Startup::Unknown,
            };
            self.startup.set(state);
            if let Some(enabled) = desired
                && self.section.get_untracked() == "settings"
            {
                if state == Startup::Ready(enabled) {
                    self.clear_status();
                } else {
                    self.fail(t!("prefs.launchFailed"));
                }
            }
        });
    }
    pub fn install_close_handler(self) {
        let asking = signal(false);
        let app_window = current_window();
        app_window.clone().on_close_press(move |reason| {
            if reason == nsh_core::desktop::CloseReason::System {
                quit();
                return;
            }
            if asking.get_untracked() {
                return;
            }
            match self.prefs.get_untracked().close_action {
                CloseAction::Tray => app_window.hide(),
                CloseAction::Quit => quit(),
                CloseAction::Ask => {
                    let app_window = app_window.clone();
                    asking.set(true);
                    let answer = nsh_base::alert_dialog()
                        .title(t!("close.title"))
                        .description(t!("close.detail"))
                        .action("quit", t!("app.quit"))
                        .action("tray", t!("app.hide"))
                        .cancel("cancel", t!("editor.cancel"))
                        .close_on_escape(true)
                        .show();
                    self.task(async move {
                        let result = answer.await;
                        asking.set(false);
                        let choice = match result {
                            Ok(result) => result.action,
                            Err(err) => {
                                self.fail(err);
                                return;
                            }
                        };
                        let close_action = match choice.as_deref() {
                            Some("tray") => CloseAction::Tray,
                            Some("quit") => CloseAction::Quit,
                            _ => return,
                        };
                        self.change(Preferences {
                            close_action,
                            ..self.prefs.get_untracked()
                        });
                        if close_action == CloseAction::Tray {
                            app_window.hide()
                        } else {
                            quit()
                        }
                    });
                }
            }
        });
    }
    fn change(self, prefs: Preferences) {
        if let Err(err) = home().and_then(|root| prefs.save(&root)) {
            self.fail(err.to_string());
            return;
        }
        appearance(prefs);
        self.prefs.set(prefs);
        self.note(nsh_core::i18n::translate(
            "prefs.saved",
            Some(if prefs.english { "en" } else { "zh-CN" }),
            &[],
        ));
    }
    async fn offer_update(
        self,
        release: updates::Release,
        prompt: Option<UpdatePrompt>,
        standalone: bool,
    ) {
        let version = release.version().to_owned();
        let install = standalone || prompt.as_ref().is_some_and(|update| update.can_install);
        let mut dialog = nsh_base::alert_dialog()
            .title(t!("update.available", version = version))
            .action(
                "get",
                t!(if install {
                    "update.install"
                } else {
                    "update.download"
                }),
            );
        if let Some(update) = &prompt {
            dialog = dialog.action("skip", t!("update.skip"));
            if let Some(notes) = &update.notes {
                dialog = dialog.description(notes.clone());
            }
        }
        let response = dialog
            .cancel("later", t!("update.later"))
            .close_on_escape(true)
            .show()
            .await;
        let action = response.ok().and_then(|answer| answer.action);
        match (action.as_deref(), prompt) {
            (Some("skip"), Some(update)) => update.skip(),
            (Some("get"), Some(update)) if install => {
                self.note(t!("update.progress"));
                if update.download(|_, _| {}).await.is_err()
                    || update.install_and_restart().await.is_err()
                {
                    self.fail(t!("update.error"));
                }
            }
            (Some("get"), None) if standalone => {
                self.note(t!("update.progress"));
                if install_standalone(release).await.is_ok() {
                    quit();
                } else {
                    self.fail(t!("update.error"));
                }
            }
            (Some("get"), update) => {
                let opened = match update {
                    Some(update) => update.open_url().await,
                    None => {
                        open_url("https://github.com/ca-x/pica/releases/latest".to_owned()).await
                    }
                };
                if !opened {
                    self.fail(t!("update.error"));
                }
            }
            _ => {}
        }
    }
    pub fn update(self, quiet: bool) {
        if self.checking.get_untracked() {
            return;
        }
        let Ok(path) = std::env::current_exe() else {
            return;
        };
        let Ok(settings) = home().and_then(|root| updates::Settings::load(&root)) else {
            self.fail(t!("update.failed"));
            return;
        };
        if quiet && !settings.automatic {
            return;
        }
        let auto_install = quiet && settings.install;
        set_updater_transport(|url, from, sink| {
            home()
                .and_then(|root| updates::Settings::load(&root))
                .and_then(|settings| updates::download(&settings, url, from, sink))
                .map_err(|_| "Update download failed".to_string())
        });
        self.checking.set(true);
        if !quiet {
            self.note(t!("update.checking"));
        }
        self.task(async move {
            let result = blocking(move || -> Result<_> {
                if cfg!(test) {
                    return Ok(None);
                }
                let package = updates::owner(&path);
                let bundled = path.parent().is_some_and(|dir| {
                    dir.join("nsh/assets/nsh-updater.json").is_file()
                        || dir
                            .join("../Resources/nsh/assets/nsh-updater.json")
                            .is_file()
                });
                Ok(updates::check(&settings, updates::Edition::Desktop)?
                    .map(|release| (package, bundled, release)))
            })
            .await;
            match result {
                Ok(Ok(Some((Some(package), _, release)))) => {
                    let key = if package.ends_with("-bin") {
                        "update.managed"
                    } else {
                        "update.manager"
                    };
                    self.note(t!(
                        key,
                        version = release.version().to_owned(),
                        package = package
                    ))
                }
                Ok(Ok(None)) if !quiet => self.note(t!("prefs.latest")),
                Ok(Ok(Some((None, false, release)))) if auto_install => {
                    self.note(t!("update.progress"));
                    if install_standalone(release).await.is_ok() {
                        quit();
                    } else {
                        self.fail(t!("update.error"));
                    }
                }
                Ok(Ok(Some((None, false, release)))) => {
                    if !quiet {
                        self.clear_status();
                    }
                    self.offer_update(release, None, true).await;
                }
                Ok(Ok(Some((None, true, release)))) => {
                    let pending = Rc::new(std::cell::RefCell::new(None));
                    let captured = pending.clone();
                    set_update_presenter(move |prompt| {
                        captured.replace(Some(prompt.clone()));
                        true
                    });
                    let locale = if self.prefs.get_untracked().english {
                        "en-US"
                    } else {
                        "zh-CN"
                    };
                    prompt_for_update(UpdatePromptOptions::default().locale(locale).quiet(true))
                        .await;
                    if !quiet {
                        self.clear_status();
                    }
                    let prompt = pending.take();
                    if auto_install && let Some(update) = prompt.as_ref().filter(|p| p.can_install)
                    {
                        self.note(t!("update.progress"));
                        if update.download(|_, _| {}).await.is_err()
                            || update.install_and_restart().await.is_err()
                        {
                            self.fail(t!("update.error"));
                        }
                    } else if prompt.is_some() || !quiet {
                        self.offer_update(release, prompt, false).await;
                    }
                }
                Err(_) | Ok(Err(_)) if !quiet => self.fail(t!("update.failed")),
                _ => {}
            }
            self.checking.set(false);
        });
    }
}
fn section(title: String) -> nsh_core::element::View {
    view().gap_2().child(
        view()
            .flex_row()
            .items_center()
            .gap_3()
            .child(text(title).text_size(px(17.)))
            .child(view().flex_1().h(px(1.)).bg(|| theme().border)),
    )
}

fn preference(label: String) -> nsh_core::element::View {
    toolbar().child(text(label).w(px(164.)))
}

pub fn page(session: Session) -> AnyElement {
    let _ = session.prefs.get();
    let closing = preference(t!("prefs.close")).child(choices(
        t!("prefs.close"),
        move || {
            match session.prefs.get().close_action {
                CloseAction::Ask => "ask",
                CloseAction::Tray => "tray",
                CloseAction::Quit => "quit",
            }
            .to_owned()
        },
        vec![
            ("ask".into(), t!("prefs.ask")),
            ("tray".into(), t!("app.hide")),
            ("quit".into(), t!("app.quit")),
        ],
        move |value| {
            let close_action = match value.as_str() {
                "tray" => CloseAction::Tray,
                "quit" => CloseAction::Quit,
                _ => CloseAction::Ask,
            };
            session.change(Preferences {
                close_action,
                ..session.prefs.get_untracked()
            });
        },
    ));
    let modes = preference(t!("prefs.theme")).child(choices(
        t!("prefs.theme"),
        move || {
            match session.prefs.get().theme {
                Theme::System => "system",
                Theme::Light => "light",
                Theme::Dark => "dark",
            }
            .to_owned()
        },
        vec![
            ("system".into(), t!("prefs.system")),
            ("light".into(), t!("prefs.light")),
            ("dark".into(), t!("prefs.dark")),
        ],
        move |value| {
            let theme = match value.as_str() {
                "light" => Theme::Light,
                "dark" => Theme::Dark,
                _ => Theme::System,
            };
            session.change(Preferences {
                theme,
                ..session.prefs.get_untracked()
            });
        },
    ));
    let languages = preference(t!("prefs.language")).child(choices(
        t!("prefs.language"),
        move || {
            (if session.prefs.get().english {
                "en"
            } else {
                "zh"
            })
            .to_owned()
        },
        vec![
            ("zh".into(), "简体中文".into()),
            ("en".into(), "English".into()),
        ],
        move |value| {
            let english = value == "en";
            let current = session.prefs.get_untracked();
            if current.english != english {
                session.change(Preferences { english, ..current });
            }
        },
    ));
    let sync_toggle = lb::switch()
        .checked(move || session.prefs.get().sync_minutes != 0)
        .on_change(move |enabled: &bool| {
            let current = session.prefs.get_untracked();
            session.change(Preferences {
                sync_minutes: if *enabled {
                    if current.sync_minutes == 0 {
                        5
                    } else {
                        current.sync_minutes
                    }
                } else {
                    0
                },
                ..current
            });
        })
        .child(text(t!("prefs.syncEnable")));
    let intervals = choices(
        t!("prefs.sync"),
        move || {
            let minutes = session.prefs.get().sync_minutes;
            if minutes == 0 {
                "off".to_owned()
            } else {
                minutes.to_string()
            }
        },
        [1u16, 5, 15, 30, 60]
            .into_iter()
            .map(|minutes| (minutes.to_string(), t!("prefs.minutes", count = minutes)))
            .collect(),
        move |value| {
            let Ok(minutes) = value.parse::<u16>() else {
                return;
            };
            session.change(Preferences {
                sync_minutes: minutes,
                ..session.prefs.get_untracked()
            });
        },
    );
    let syncs = section(t!("prefs.sync"))
        .child(sync_toggle)
        .child(intervals)
        .child(
            text(t!("prefs.syncHint"))
                .text_sm()
                .text_color(|| theme().muted_foreground),
        );
    let mode = preference(t!("skills.mode")).child(choices(
        t!("skills.mode"),
        move || {
            (if session.prefs.get().link_skills {
                "link"
            } else {
                "copy"
            })
            .to_owned()
        },
        vec![
            ("copy".into(), t!("skills.copy")),
            ("link".into(), t!("skills.link")),
        ],
        move |value| {
            let link_skills = value == "link";
            let current = session.prefs.get_untracked();
            if current.link_skills != link_skills {
                session.change(Preferences {
                    link_skills,
                    ..current
                });
            }
        },
    ));
    let auto_update = lb::switch()
        .checked(move || session.prefs.get().auto_update_skills)
        .accessibility_label(t!("prefs.skillAutoUpdate"))
        .on_change(move |enabled: &bool| {
            let current = session.prefs.get_untracked();
            if current.auto_update_skills != *enabled {
                session.change(Preferences {
                    auto_update_skills: *enabled,
                    ..current
                });
            }
        })
        .child(text(t!("prefs.skillAutoUpdate")));
    scroll()
        .flex_1()
        .child(
            view()
                .w_full()
                .gap_6()
                .max_w(px(760.))
                .child(section(t!("prefs.interface")).child(languages).child(modes))
                .child(
                    section(t!("prefs.window"))
                        .child(startup_row(session))
                        .child(closing),
                )
                .child(syncs)
                .child(
                    section(t!("prefs.skills"))
                        .child(mode)
                        .child(auto_update)
                        .child(
                            text(t!("prefs.skillAutoUpdateHint"))
                                .text_sm()
                                .text_color(|| theme().muted_foreground),
                        )
                        .child(dynamic(move || {
                            let prefs = session.prefs.get();
                            let message = if prefs.link_skills {
                                if home().is_ok_and(|root| pica::symlinks_available(&root)) {
                                    t!("skills.modeHint")
                                } else {
                                    t!("skills.linkUnavailable")
                                }
                            } else {
                                t!("skills.copyHint")
                            };
                            text(message)
                                .text_sm()
                                .text_color(|| theme().muted_foreground)
                                .into_element()
                        })),
                ),
        )
        .into_element()
}

pub fn about(session: Session, logo: ImageSrc) -> AnyElement {
    let settings = home()
        .and_then(|root| updates::Settings::load(&root))
        .unwrap_or_default();
    let automatic = signal(settings.automatic);
    let install = signal(settings.install);
    let proxy = signal(settings.proxy);
    let open_link = |url: &'static str| {
        move || {
            session.task(async move {
                if !open_url(url).await && session.section.get_untracked() == "about" {
                    session.fail(t!("about.failed"));
                }
            });
        }
    };
    let github = image(ImageSrc::svg_markup(include_str!("../icons/github.svg")))
        .w(px(14.))
        .h(px(14.));
    let links = toolbar()
        .child(icon_element_action(
            github,
            "GitHub",
            lb::ButtonVariant::Outline,
            open_link("https://github.com/ca-x/pica"),
        ))
        .child(icon_action(
            Lucide::ScrollText,
            t!("about.releases"),
            lb::ButtonVariant::Outline,
            open_link("https://github.com/ca-x/pica/releases"),
        ))
        .child(icon_action(
            Lucide::Bug,
            t!("about.issues"),
            lb::ButtonVariant::Outline,
            open_link("https://github.com/ca-x/pica/issues"),
        ));
    scroll()
        .flex_1()
        .child(
            view()
                .gap_6()
                .max_w(px(760.))
                .child(
                    view()
                        .gap_3()
                        .child(
                            toolbar()
                                .child(image(logo).w(px(64.)).h(px(64.)))
                                .child(heading(concat!("Pica ", env!("CARGO_PKG_VERSION")))),
                        )
                        .child(
                            text(t!("about.description")).text_color(|| theme().muted_foreground),
                        )
                        .child(toolbar().child(dynamic(move || {
                            if session.checking.get() {
                                text(t!("update.checking")).into_element()
                            } else {
                                icon_action(
                                    Lucide::RefreshCw,
                                    t!("prefs.update"),
                                    lb::ButtonVariant::Default,
                                    move || session.update(false),
                                )
                            }
                        }))),
                )
                .child(
                    section(t!("update.settings"))
                        .child(toggle(t!("update.auto"), automatic))
                        .child(dynamic(move || {
                            if automatic.get() {
                                toggle(t!("update.silent"), install)
                            } else {
                                view().into_element()
                            }
                        }))
                        .child(field(t!("update.proxy"), proxy, false))
                        .child(
                            text(t!("update.hint"))
                                .text_sm()
                                .text_color(|| theme().muted_foreground),
                        )
                        .child(toolbar().child(action_icon(
                            Lucide::Check,
                            t!("update.save"),
                            false,
                            move || {
                                let settings = updates::Settings {
                                    automatic: automatic.get(),
                                    install: automatic.get() && install.get(),
                                    proxy: proxy.get().trim().to_owned(),
                                };
                                if home().and_then(|root| settings.save(&root)).is_ok() {
                                    session.note(t!("prefs.saved"));
                                } else {
                                    session.fail(t!("update.invalid"));
                                }
                            },
                        ))),
                )
                .child(section(t!("about.links")).child(links)),
        )
        .into_element()
}
