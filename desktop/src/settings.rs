use super::*;
use nsh_core::{
    platform::Appearance,
    runtime::{UpdatePromptOptions, prompt_for_update},
};
use pica::{CloseAction, Preferences, Theme, updates};

pub fn appearance(prefs: Preferences) {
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
        current_window().on_close_press(move |reason| {
            if reason == nsh_core::desktop::CloseReason::System {
                quit();
                return;
            }
            if asking.get_untracked() {
                return;
            }
            match self.prefs.get_untracked().close_action {
                CloseAction::Tray => main_window().hide(),
                CloseAction::Quit => quit(),
                CloseAction::Ask => {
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
                            main_window().hide()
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
    pub fn update(self, quiet: bool) {
        let Ok(path) = std::env::current_exe() else {
            return;
        };
        self.task(async move {
            match blocking(move || updates::owner(&path)).await {
                Ok(Some(package)) => match blocking(move || updates::managed_check(&package)).await
                {
                    Ok(Ok(Some(message))) => self.status.set(message),
                    Ok(Ok(None)) if !quiet => self.status.set(t!("prefs.latest")),
                    Ok(Err(err)) if !quiet => self.status.set(err.to_string()),
                    _ => {}
                },
                Ok(None) => prompt_for_update(UpdatePromptOptions::default().quiet(quiet)).await,
                Err(err) => self.status.set(err.to_string()),
            }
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
