//! The start-up update prompt: "Download and update", "Skip this version" (remembered) or "Ask later" (next start).

use crate::runtime::spawn_ui;
use crate::services::updater;
use crate::ui::{self, UpdateState};
use slint::ComponentHandle;

fn st<R>(f: impl FnOnce(&UpdateState) -> R) -> R {
    let w = ui::window();
    f(&w.global::<UpdateState>())
}

pub fn init() {
    st(|x| {
        x.on_later(|| st(|x| x.set_open(false)));
        x.on_skip(|| {
            st(|x| {
                engine::settings::set_skipped_update(x.get_version().to_string());
                x.set_open(false);
            });
        });
        x.on_install(install);
    });
}

/// Opens the prompt for the release `updater::check` found.
pub fn open(version: &str) {
    st(|x| {
        x.set_version(version.into());
        x.set_notes(updater::notes().into());
        x.set_status("".into());
        x.set_progress(-1.0);
        x.set_open(true);
    });
}

fn install() {
    st(|x| {
        x.set_status("Downloading…".into());
        x.set_progress(0.0);
    });
    spawn_ui(async {
        // on success UFlix restarts (Linux) or the installer takes over (Windows): this only returns on failure
        let result = updater::install(|p| crate::runtime::ui(move || st(|x| x.set_progress(p)))).await;
        if let Err(e) = result {
            st(|x| {
                x.set_progress(-1.0);
                x.set_status(format!("Update failed: {e}").into());
            });
        }
    });
}
