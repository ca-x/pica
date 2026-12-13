use super::*;
use nsh_core::{
    platform::Appearance,
    runtime::{UpdatePrompt, UpdatePromptOptions, prompt_for_update, set_update_presenter},
};
use pica::{CloseAction, Preferences, Theme, updates};

pub fn appearance(prefs: Preferences) {
    use nsh_longbridge::labels::Label;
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
impl Session {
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
                                self.status.set(err);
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
            self.status.set(err.to_string());
            return;
        }
        appearance(prefs);
        self.prefs.set(prefs);
        self.status.set(nsh_core::i18n::translate(
            "prefs.saved",
            Some(if prefs.english { "en" } else { "zh-CN" }),
            &[],
        ));
    }
    async fn offer_update(self, version: String, prompt: Option<UpdatePrompt>) {
        let install = prompt.as_ref().is_some_and(|update| update.can_install);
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
                self.status.set(t!("update.progress"));
                if update.download(|_, _| {}).await.is_err()
                    || update.install_and_restart().await.is_err()
                {
                    self.status.set(t!("update.error"));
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
                    self.status.set(t!("update.error"));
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
        self.checking.set(true);
        if !quiet {
            self.status.set(t!("update.checking"));
        }
        self.task(async move {
            let result = blocking(move || -> Result<_> {
                let package = updates::owner(&path);
                let version = if cfg!(test) || quiet && package.is_none() {
                    None
                } else {
                    updates::newer_version()?
                };
                Ok((package, version))
            })
            .await;
            match result {
                Ok(Ok((Some(package), Some(version)))) => {
                    self.status
                        .set(t!("update.managed", version = version, package = package))
                }
                Ok(Ok((_, None))) if !quiet => self.status.set(t!("prefs.latest")),
                Ok(Ok((None, version))) => {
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
                        self.status.set(String::new());
                    }
                    let prompt = pending.take();
                    if let Some(version) = prompt
                        .as_ref()
                        .map(|update| update.version.clone())
                        .or(version)
                    {
                        self.offer_update(version, prompt).await;
                    }
                }
                Err(_) | Ok(Err(_)) if !quiet => self.status.set(t!("update.failed")),
                _ => {}
            }
            self.checking.set(false);
        });
    }
}
pub fn page(session: Session) -> AnyElement {
    let prefs = session.prefs.get();
    let mut closing = toolbar();
    for (close_action, label) in [
        (CloseAction::Ask, t!("prefs.ask")),
        (CloseAction::Tray, t!("app.hide")),
        (CloseAction::Quit, t!("app.quit")),
    ] {
        closing = closing.child(action(
            label,
            prefs.close_action == close_action,
            move || {
                session.change(Preferences {
                    close_action,
                    ..prefs
                })
            },
        ));
    }
    let mut modes = toolbar();
    for (theme, label) in [
        (Theme::System, t!("prefs.system")),
        (Theme::Light, t!("prefs.light")),
        (Theme::Dark, t!("prefs.dark")),
    ] {
        modes = modes.child(action(label, prefs.theme == theme, move || {
            session.change(Preferences { theme, ..prefs })
        }))
    }
    scroll()
        .flex_1()
        .child(
            view()
                .gap_2()
                .child(text(t!("prefs.language")))
                .child(
                    toolbar()
                        .child(action("简体中文", !prefs.english, move || {
                            session.change(Preferences {
                                english: false,
                                ..prefs
                            })
                        }))
                        .child(action("English", prefs.english, move || {
                            session.change(Preferences {
                                english: true,
                                ..prefs
                            })
                        })),
                )
                .child(text(t!("prefs.theme")))
                .child(modes)
                .child(text(t!("skills.mode")))
                .child(
                    toolbar()
                        .child(action(t!("skills.copy"), !prefs.link_skills, move || {
                            session.change(Preferences {
                                link_skills: false,
                                ..prefs
                            })
                        }))
                        .child(action(t!("skills.link"), prefs.link_skills, move || {
                            session.change(Preferences {
                                link_skills: true,
                                ..prefs
                            })
                        })),
                )
                .child(dynamic(move || {
                    if prefs.link_skills {
                        text(t!("skills.modeHint"))
                            .text_sm()
                            .text_color(|| theme().muted_foreground)
                            .into_element()
                    } else {
                        view().into_element()
                    }
                }))
                .child(text(t!("prefs.close")))
                .child(closing)
                .child(
                    toolbar()
                        .child(action(t!("prefs.launch"), false, move || {
                            session.run(launch)
                        }))
                        .child(action(t!("prefs.update"), false, move || {
                            session.update(false)
                        })),
                ),
        )
        .into_element()
}
