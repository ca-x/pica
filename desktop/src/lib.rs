mod bridge;
mod catalog;
mod resource_views;
mod scope;
mod settings;
mod skills;
use serde_json::{Value, json};
mod ui;
use anyhow::{Context, Result};

use nsh_core::{
    element::{ImageSrc, desktop::*},
    prelude::*,
};

#[cfg(not(test))]
use pica::home;
use pica::{
    Source, Store,
    management::Management,
    plugins::{self, Field, Page},
};
use std::{rc::Rc, time::Duration};
use ui::*;
#[cfg(test)]
static TEST_ROOT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
#[cfg(test)]
fn home() -> Result<std::path::PathBuf> {
    TEST_ROOT.get().cloned().context("missing test home")
}

#[native_module("pica/native")]
fn native(registry: &mut Registry) {
    registry
        .register::<Workspace>()
        .register::<Brand>()
        .register::<Mark>();
}

#[cfg(feature = "standalone")]
pub fn ui_sets() -> Vec<Registry> {
    vec![
        nsh_base::registry(),
        registry(),
        nsh_icon::registry(),
        nsh_icon_kubai::registry(),
        nsh_ui::registry(),
    ]
}

#[cfg(feature = "standalone")]
pub fn bundle() -> nsh_engine::Bundle {
    let mut bundle = nsh_engine::Bundle::source(include_str!("../.nsh/out/bundle.js").to_owned());
    bundle.app_id = Some("org.czyt.pica".to_owned());
    bundle
}

fn agent_title(id: &str) -> &str {
    pica::agents::get(id).map_or(id, |agent| agent.title)
}

#[derive(Clone, Copy)]
struct Session {
    owner: nsh_core::element::Owner,
    model_query: Signal<String>,
    folded_paths: Signal<std::collections::BTreeSet<(String, String)>>,
    model_provider: Signal<String>,
    model_vendor: Signal<String>,
    agent_query: Signal<String>,
    agent_provider: Signal<String>,
    agent_vendor: Signal<String>,
    agent_favorites: Signal<bool>,
    config_revision: Signal<u64>,
    favorites: Signal<bool>,
    prefs: Signal<pica::Preferences>,
    management: Signal<Rc<Management>>,
    startup: Signal<settings::Startup>,
    draft: Signal<Option<Rc<catalog::Draft>>>,
    data: Signal<Rc<Store>>,
    status: Signal<String>,
    status_error: Signal<String>,
    status_revision: Signal<u64>,
    model_tests: Signal<std::collections::BTreeMap<(String, String), catalog::ModelTest>>,
    busy: Signal<bool>,
    queued: Stored<std::collections::VecDeque<Box<dyn FnOnce()>>>,
    syncing: Signal<bool>,
    model_undo: Signal<Option<(&'static str, Rc<pica::agents::ModelUndo>)>>,
    pages: Signal<Vec<Page>>,
    grouped: Signal<bool>,
    results: Signal<Option<Vec<pica::online::Hit>>>,
    searching: Signal<bool>,
    checking: Signal<bool>,
    asking: Signal<bool>,

    section: Signal<&'static str>,
    agent: Signal<&'static str>,
}
impl Session {
    fn note(self, message: impl Into<String>) {
        self.status.set(message.into());
        self.status_revision.update(|revision| *revision += 1);
        let revision = self.status_revision.get_untracked();
        self.owner.run(|| {
            set_timeout(Duration::from_secs(4), move || {
                if self.status_revision.get_untracked() == revision {
                    self.clear_status();
                }
            });
        });
    }
    fn fail(self, message: impl Into<String>) {
        self.status_error.set(message.into());
    }
    fn clear_status(self) {
        self.status.set(String::new());
    }
    fn navigate(self, section: &'static str) {
        if self.draft.get_untracked().is_some() {
            self.fail(t!("editor.pending"));
            return;
        }
        let scope = self.management.get_untracked();
        if !scope::available(&scope, section) {
            return;
        }
        if matches!(section, "prompt" | "mcp" | "skill" | "agent-skills")
            && !pica::agents::get(self.agent.get_untracked())
                .is_ok_and(|a| scope::supports(a, section))
        {
            if section == "agent-skills" {
                return;
            }
            if let Some(agent) = scope::targets(&scope, section).next() {
                self.agent.set(agent.id);
            }
        }
        if !self.busy.get_untracked() {
            self.clear_status();
        }
        self.section.set(section);
        if section == "settings" {
            self.refresh_startup(None);
        }
    }
    fn browse_source(self, name: String) {
        if !self.management.get_untracked().enabled("model") {
            self.agent_provider.set(name);
            self.agent_vendor.set(String::new());
            self.agent_query.set(String::new());
            self.agent_favorites.set(false);
            self.navigate("agents");
            return;
        }
        self.model_provider.set(name);
        self.model_vendor.set(String::new());
        self.model_query.set(String::new());
        self.favorites.set(false);
        self.navigate("model");
    }
    fn task(self, future: impl Future<Output = ()> + 'static) {
        self.owner.run(|| {
            spawn(future);
        });
    }
    fn run(self, job: impl FnOnce() -> Result<String> + Send + 'static) -> bool {
        self.run_then(job, || {})
    }
    fn run_then(
        self,
        job: impl FnOnce() -> Result<String> + Send + 'static,
        done: impl FnOnce() + 'static,
    ) -> bool {
        self.run_result(move || job().map(|message| (message, ())), move |()| done())
    }
    fn run_result<T: Send + 'static>(
        self,
        job: impl FnOnce() -> Result<(String, T)> + Send + 'static,
        done: impl FnOnce(T) + 'static,
    ) -> bool {
        if self.busy.get_untracked() {
            self.queued.with(|queue| {
                queue.push_back(Box::new(move || {
                    self.run_result(job, done);
                }));
            });
            return true;
        }
        self.busy.set(true);
        self.clear_status();
        self.task(async move {
            let result = blocking(job).await;
            match result {
                Ok(Ok((message, value))) => {
                    self.reload_store();
                    self.note(message);
                    done(value);
                }
                Ok(Err(err)) => self.fail(format!("{err:#}")),
                Err(err) => self.fail(err.to_string()),
            }
            if matches!(self.section.get_untracked(), "skill" | "agent-skills") {
                self.config_revision.update(|revision| *revision += 1);
            }
            self.finish_operation();
        });
        true
    }
    fn finish_operation(self) {
        self.busy.set(false);
        if let Some(next) = self.queued.with(|queue| queue.pop_front()) {
            next();
        }
    }
    fn reload_store(self) {
        match home().and_then(|root| Store::load(&root)) {
            Ok(store) => self.data.set(Rc::new(store)),
            Err(error) => self.fail(format!("{error:#}")),
        }
    }
    fn initialize_source(self, page: Page, name: String) {
        let Some(expected) = self.data.get_untracked().sources.get(&name).cloned() else {
            return;
        };
        self.task(async move {
            let result = blocking(move || -> Result<_> {
                let mut updated = expected.clone();
                let outcome = page.initialize(&mut updated);
                let root = home()?;
                // Only hold the store lock while committing a still-current result.
                let mut applied = false;
                Store::change(&root, |store| {
                    if store.sources.get(&name) == Some(&expected) {
                        store.favorites.retain(|(provider, model)| {
                            provider != &name || updated.models.contains_key(model)
                        });
                        store.sources.insert(name, updated);
                        applied = true;
                    }
                    Ok(String::new())
                })?;
                Ok((applied, outcome))
            })
            .await;
            match result {
                Ok(Ok((true, outcome))) => {
                    self.reload_store();
                    if !self.busy.get_untracked() {
                        match outcome {
                            Ok(()) => self.note(t!("source.ready")),
                            Err(error) => self.fail(format!("{} {error:#}", t!("source.failed"))),
                        }
                    }
                }
                Ok(Ok(_)) => {}
                Ok(Err(error)) => self.fail(format!("{error:#}")),
                Err(error) => self.fail(error.to_string()),
            }
        });
    }
    fn sync(self) {
        if self.syncing.get_untracked()
            || !self
                .data
                .get_untracked()
                .sources
                .values()
                .any(Source::can_sync)
        {
            return;
        }
        self.syncing.set(true);
        let english = self.prefs.get_untracked().english;
        self.task(async move {
            let result = blocking(move || Store::sync_at(&home()?, None, english, || Ok(()))).await;
            self.syncing.set(false);
            match result {
                Ok(Ok(message)) => {
                    self.reload_store();
                    if !self.busy.get_untracked() {
                        self.note(message);
                    }
                }
                Ok(Err(error)) => self.fail(format!("{error:#}")),
                Err(error) => self.fail(error.to_string()),
            }
        });
    }
}

fn show(main: &WindowRef) {
    main.show();
    main.restore();
    main.focus()
}

fn logo() -> ImageSrc {
    let logo = ::image::load_from_memory(include_bytes!("../pica.png"))
        .expect("Pica PNG")
        .thumbnail(96, 96)
        .into_rgba8();
    ImageSrc::rgba(logo.width(), logo.height(), logo.into_raw())
}

/// Pica's embedded app mark, available in the single-file build too.
#[component]
pub fn Brand() -> impl IntoElement {
    image(logo()).w_9().h_9()
}

/// Small read-only snapshot for chrome; no credentials, models or draft contents.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ShellState {
    /// Top-level destination, including for nested pages.
    pub section: String,
    /// Available destinations for the current management scope.
    pub sections: Vec<String>,
    /// Only provider switching is enabled.
    pub minimal: bool,
    /// Localized heading, including the current agent or editor.
    pub title: String,
    /// Whether an operation is in progress.
    pub busy: bool,
    /// Whether the user can request a full sync here.
    pub can_sync: bool,
    /// Status message, cleared by the session timer.
    pub message: String,
    /// Persistent error until dismissed.
    pub error: String,
    /// A previous model configuration is available.
    pub can_undo: bool,
}

#[derive(Debug, Clone, PartialEq, Event)]
pub enum WorkspaceEvent {
    /// A change to the visible workspace or its feedback.
    Change(ShellState),
    /// An active page snapshot, without provider secrets.
    Page(String),
}

const DESTINATIONS: [&str; 8] = [
    "model", "agents", "sources", "skill", "mcp", "prompt", "settings", "about",
];

pub struct WorkspaceApi(Session);

#[methods]
impl WorkspaceApi {
    /// Run a typed desktop action against the current native session.
    pub fn dispatch(&self, action: String) {
        if let Err(error) = self.0.dispatch(&action) {
            self.0.fail(format!("{error:#}"));
        }
    }
    /// Request navigation, respecting the pending editor guard.
    pub fn navigate(&self, section: String) {
        if let Some(&id) = DESTINATIONS
            .iter()
            .chain([&"providers", &"agent-skills", &"scope", &"managed"])
            .find(|&&id| id == section)
        {
            self.0.navigate(id);
        }
    }
    /// Synchronize all available providers.
    pub fn sync(&self) {
        self.0.sync();
    }
    /// Close the current error.
    pub fn dismiss_error(&self) {
        self.0.status_error.set(String::new());
    }
    /// Copy the error to the system clipboard.
    pub fn copy_error(&self) {
        let session = self.0;
        let details = session.status_error.get_untracked();
        session.task(async move {
            if nsh_core::element::set_clipboard_text(details).await
                != nsh_core::element::ClipboardWrite::Failed
            {
                session.note(t!("app.detailsCopied"));
            }
        });
    }
    /// Restore the previous model selection and refresh the agent configuration.
    pub fn undo(&self) {
        let session = self.0;
        let Some((_, undo)) = session.model_undo.get_untracked() else {
            return;
        };
        let undo = (*undo).clone();
        let message = t!("models.undone");
        session.run_then(
            move || {
                undo.restore()?;
                Ok(message)
            },
            move || {
                session.model_undo.set(None);
                session.config_revision.update(|revision| *revision += 1);
            },
        );
    }
}

/// The long-lived native session, its system integrations and page data.
#[component(methods = WorkspaceApi)]
pub fn Workspace(cx: Scope<WorkspaceEvent>) -> impl IntoElement {
    let icon = logo();
    let prefs = home()
        .and_then(|root| pica::Preferences::load(&root))
        .unwrap_or_default();
    settings::language(prefs.english);
    // A broken allowlist must not silently re-enable every client. Settings can repair it.
    let (management, error) = match home().and_then(|root| Management::load(&root)) {
        Ok(scope) => (scope, String::new()),
        Err(err) => (
            Management {
                managed_agents: Some(Default::default()),
                ..Management::default()
            },
            format!("{} {err:#}", t!("scope.invalid")),
        ),
    };
    let first = scope::targets(&management, "agents")
        .next()
        .map_or("", |a| a.id);
    let session = Session {
        owner: nsh_core::element::Owner::current(),
        model_query: signal(String::new()),
        folded_paths: signal(Default::default()),
        model_provider: signal(String::new()),
        model_vendor: signal(String::new()),
        agent_query: signal(String::new()),
        agent_provider: signal(String::new()),
        agent_vendor: signal(String::new()),
        agent_favorites: signal(false),
        config_revision: signal(0),
        favorites: signal(false),
        prefs: signal(prefs),
        management: signal(Rc::new(management)),
        startup: signal(settings::Startup::Unknown),
        draft: signal(None),
        data: signal(Rc::new(Store::default())),
        status: signal(t!("app.loading")),
        status_error: signal(error),
        status_revision: signal(0),
        model_tests: signal(Default::default()),
        busy: signal(false),
        queued: stored(Default::default()),
        syncing: signal(false),
        model_undo: signal(None),
        pages: signal(Vec::new()),
        grouped: signal(true),
        results: signal(None),
        searching: signal(false),
        checking: signal(false),
        asking: signal(false),

        section: signal("sources"),
        agent: signal(first),
    };
    settings::watch_theme(session.prefs);
    if !cfg!(test) {
        session.update(true)
    }
    let tray_icon = icon.clone();
    let app_window = current_window();
    let reopen_window = app_window.clone();
    on_reopen(move || show(&reopen_window));
    effect(move || {
        let menu_window = app_window.clone();
        let click_window = app_window.clone();
        let mut items = vec![MenuItem::new(t!("app.show")).on_select(move || show(&menu_window))];
        if session.data.get().sources.values().any(Source::can_sync) {
            items.push(MenuItem::new(t!("app.sync")).on_select(move || session.sync()));
        }
        items.push(MenuItem::new(t!("app.quit")).on_select(quit));
        set_tray(
            tray()
                .icon(tray_icon.clone())
                .tooltip("Pica")
                .on_click(move |_| show(&click_window))
                .menu(items),
        )
    });
    let pages = session.pages;
    spawn(async move {
        match blocking(|| -> Result<_> { Ok((plugins::pages()?, Store::load(&home()?)?)) }).await {
            Ok(Ok((loaded, store))) => {
                pages.set(loaded);
                let has_sources = !store.sources.is_empty();
                session.data.set(Rc::new(store));
                let scope = session.management.get_untracked();
                if (has_sources || scope::minimal(&scope))
                    && session.section.get_untracked() == "sources"
                {
                    session.navigate(if scope.enabled("model") {
                        "model"
                    } else {
                        "agents"
                    });
                };
                session.clear_status();
                if session.prefs.get_untracked().sync_minutes != 0 {
                    session.sync()
                }
            }
            Ok(Err(err)) => session.fail(err.to_string()),
            Err(err) => session.fail(err.to_string()),
        }
    });
    let interval = computed(move || session.prefs.get().sync_minutes);
    let timer = std::cell::Cell::new(None::<nsh_core::element::Spawned<()>>);
    effect(move || {
        let minutes = interval.get();
        if let Some(previous) = timer.take() {
            previous.cancel();
        }
        if minutes != 0 {
            let period = Duration::from_secs(u64::from(minutes) * 60);
            timer.set(Some(set_interval(period, move || session.sync())));
        }
    });

    cx.methods(WorkspaceApi(session));
    for (index, section) in DESTINATIONS.into_iter().enumerate() {
        bind_shortcut(&format!("mod+{}", index + 1), move || {
            session.navigate(section)
        });
    }

    bind_shortcut("escape", move || {
        if session.draft.get_untracked().is_none() {
            match session.section.get_untracked() {
                "providers" => session.navigate("sources"),
                "sources" if scope::minimal(&session.management.get_untracked()) => {
                    session.navigate("agents")
                }
                "scope" => session.navigate("settings"),
                "managed" => session.navigate("scope"),
                "agent-skills" => session.navigate("agents"),
                _ => {}
            }
        }
    });

    effect(move || {
        let scope = session.management.get();
        let minimal = scope::minimal(&scope);
        let title = if let Some(file) = session.draft.get() {
            t!(if file.form {
                "form.settings"
            } else {
                "editor.title"
            })
        } else {
            match session.section.get() {
                "model" => t!("models.title"),
                "agents" if minimal => t!("scope.switch"),
                "agents" => t!("nav.agents"),
                "scope" => t!("scope.title"),
                "managed" => t!("scope.choose"),
                "agent-skills" => t!(
                    "skills.agentTitle",
                    agent = pica::agents::get(session.agent.get()).map_or("", |a| a.title)
                ),
                "sources" => t!("nav.sources"),
                "providers" => t!("nav.providers"),
                "skill" => t!("nav.skills"),
                "prompt" => t!("nav.prompts"),
                "mcp" => t!("resource.mcp"),
                "settings" => t!("prefs.title"),
                "about" => t!("about.title"),
                _ => "Magpie".into(),
            }
        };

        let section = session.section.get();
        cx.emit(WorkspaceEvent::Change(ShellState {
            minimal,
            sections: DESTINATIONS
                .iter()
                .filter(|id| scope::available(&scope, id))
                .map(|id| (*id).into())
                .collect(),
            section: match section {
                "scope" | "managed" => "settings",
                "providers" => "sources",
                "agent-skills" => "agents",
                other => other,
            }
            .into(),
            title,
            busy: session.busy.get() || session.syncing.get(),
            can_sync: session.draft.get().is_none()
                && section != "about"
                && session.data.get().sources.values().any(Source::can_sync),
            message: session.status.get(),
            error: session.status_error.get(),
            can_undo: session.model_undo.get().is_some(),
        }));
    });
    // Keep page payloads out of ephemeral busy/status events. Only the active
    // screen subscribes to its own data, and no Store or Source is serialized.
    effect(move || {
        let route = if session.draft.get().is_some() {
            "editor"
        } else {
            session.section.get()
        };
        match session.snapshot(route) {
            Ok(data) => cx.emit(WorkspaceEvent::Page(
                json!({"route":route,"data":data}).to_string(),
            )),
            Err(error) => session.fail(error.to_string()),
        }
    });
    view().w(px(0.)).h(px(0.))
}

#[cfg(all(test, feature = "standalone"))]
mod tests;
