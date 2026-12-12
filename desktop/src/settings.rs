use super::*;
use nsh_core::{
    platform::Appearance,
    runtime::{UpdatePromptOptions, prompt_for_update},
};
use pica::{Preferences, Theme, updates};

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
    fn change(self, prefs: Preferences) {
        if !cfg!(test)
            && let Err(err) = home().and_then(|root| prefs.save(&root))
        {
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
    let mut modes = view().flex_row().flex_wrap().gap_2();
    for (theme, label) in [
        (Theme::System, t!("prefs.system")),
        (Theme::Light, t!("prefs.light")),
        (Theme::Dark, t!("prefs.dark")),
    ] {
        modes = modes.child(action(label, prefs.theme == theme, move || {
            session.change(Preferences { theme, ..prefs })
        }))
    }
    view()
        .flex_1()
        .gap_4()
        .child(heading(t!("prefs.title")))
        .child(text(t!("prefs.language")))
        .child(
            view()
                .flex_row()
                .gap_2()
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
        .child(action(t!("prefs.launch"), false, move || {
            session.run(launch)
        }))
        .child(action(t!("prefs.update"), false, move || {
            session.update(false)
        }))
        .into_element()
}
