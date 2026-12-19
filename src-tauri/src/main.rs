mod desktop;

use std::sync::atomic::Ordering;

use cpui_desktop::{Acquired, SingleInstance};
use softether_tray_lib::settings::Settings;

use desktop::app::{window_options, TrayApp, TERMINATION_REQUESTED};

extern "C" fn termination_signal_handler(_: libc::c_int) {
    TERMINATION_REQUESTED.store(true, Ordering::SeqCst);
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn limit_malloc_arenas() {
    // SAFETY: mallopt is a thread-safe glibc allocator tuning call and runs before
    // any background thread starts.
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn limit_malloc_arenas() {}

fn main() -> Result<(), cpui::Error> {
    limit_malloc_arenas();
    std::env::set_var("TRAY_ICON_NAME", "softether-tray");
    unsafe {
        libc::signal(
            libc::SIGTERM,
            termination_signal_handler as *const () as libc::sighandler_t,
        );
    }

    let initial = Settings::load();
    softether_tray_lib::i18n::set_locale(&initial.locale);

    let instance = match SingleInstance::acquire("cn.softether.tray") {
        Ok(Acquired::Held(instance)) => Some(instance),
        Ok(Acquired::Forwarded) => return Ok(()),
        Err(error) => {
            eprintln!("softether-tray: cannot check for another instance: {error}");
            None
        }
    };

    let hidden_launch = std::env::args().any(|arg| arg == "--hidden");
    let options = window_options(&initial);
    let app = TrayApp::new(initial, instance, hidden_launch);
    if hidden_launch {
        cpui::run_in_background(options, app)
    } else {
        cpui::run(options, app)
    }
}
