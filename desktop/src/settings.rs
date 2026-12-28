use super::*;
use nsh_core::{
    platform::Appearance,
    runtime::{
        UpdatePrompt, UpdatePromptOptions, prompt_for_update, set_update_presenter,
        set_updater_transport,
    },
};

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

pub(super) fn language(english: bool) {
    use nsh_ui::labels::Label;
    nsh_ui::set_translator(|label| {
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
    nsh_core::i18n::set_locale(nsh_core::platform::Locale::parse(if english {
        "en-US"
    } else {
        "zh-CN"
    }));
}

pub(super) fn watch_theme(prefs: Signal<Preferences>) {
    use nsh_omarchy::Theme as Omarchy;

    // Capture the bundled Pica tokens before applying any saved palette.
    let pica = untracked(nsh_core::element::tokens);
    let choice = computed(move || prefs.with(|p| (p.omarchy, p.theme)));
    effect(move || {
        let (omarchy, theme) = choice.get();
        if omarchy {
            match theme {
                Theme::System => {
                    nsh_omarchy::follow_system();
                    cleanup(nsh_omarchy::stop_following);
                }
                Theme::Light => Omarchy::flexoki_light().apply(),
                Theme::Dark => Omarchy::tokyo_night().apply(),
            }
        } else {
            set_color_scheme(match theme {
                Theme::System => Appearance::System,
                Theme::Light => Appearance::Light,
                Theme::Dark => Appearance::Dark,
            });
            set_tokens((*pica).clone());
        }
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
    pub fn close(self, system: bool) {
        let asking = self.asking;
        let app_window = self.owner.run(current_window);
        if system {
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
    }
    pub(super) fn change(self, prefs: Preferences) {
        if let Err(err) = home().and_then(|root| prefs.save(&root)) {
            self.fail(err.to_string());
            return;
        }
        if self.prefs.get_untracked().english != prefs.english {
            language(prefs.english);
        }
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
                    None => open_url(release.page_url()).await,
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
        // NSH registers a single process-wide transport. Point its GitHub
        // manifest lookup at the desktop tag selected for this check.
        static MANIFEST: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
        set_updater_transport(|url, from, sink| {
            let pinned;
            let url = if url == "https://github.com/ca-x/pica/releases/latest/download/latest.json"
            {
                pinned = MANIFEST
                    .lock()
                    .unwrap()
                    .clone()
                    .ok_or("No desktop release selected")?;
                &pinned
            } else {
                url
            };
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
                Ok(updates::check(
                    &settings,
                    updates::Edition::Desktop,
                    env!("CARGO_PKG_VERSION"),
                )?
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
                    *MANIFEST.lock().unwrap() = Some(release.manifest_url());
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
