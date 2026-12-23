//! Run the same TSX workspace as `nsh package`, embedded for standalone distribution.

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;
#[cfg(target_os = "windows")]
use nsh_platform_windows as platform;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn main() -> impl std::process::Termination {
    env_logger::init();
    platform::set_ui_sets(nsh_app_pica::ui_sets());
    platform::run_app(
        platform::AppSource::Bundle(nsh_app_pica::bundle()),
        platform::AppOptions {
            title: "Pica".to_owned(),
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            app_id: "org.czyt.pica".to_owned(),
            size: (960, 720),
            ..Default::default()
        },
    )
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
compile_error!("Pica Desktop supports macOS, Windows and Linux.");
