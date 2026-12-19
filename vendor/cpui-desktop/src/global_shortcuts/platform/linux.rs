//! Linux and BSD: the desktop portal on Wayland, where the compositor owns the keyboard, and
//! key grabs on the X server elsewhere.

use std::sync::Arc;

use cpui::Shortcut;

use super::super::Target;
use crate::mailbox::Mailbox;
use crate::{Error, Event};

mod portal;
mod x11;

#[derive(Debug)]
pub(crate) enum Backend {
    X11(x11::Backend),
    Portal(portal::Backend),
}

impl Backend {
    pub(crate) fn new(inbox: &Arc<Mailbox<Event>>, app_id: &str) -> Result<Backend, Error> {
        // XWayland has a display too, but its grabs see only the X clients' keys.
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|name| !name.is_empty());
        if wayland {
            portal::Backend::new(inbox, app_id).map(Backend::Portal)
        } else {
            x11::Backend::new(inbox).map(Backend::X11)
        }
    }

    pub(crate) fn register(
        &self,
        shortcut: Shortcut,
        target: Target,
        description: &str,
    ) -> Result<(), Error> {
        match self {
            Backend::X11(x11) => x11.register(shortcut, target),
            Backend::Portal(portal) => portal.register(shortcut, target, description),
        }
    }

    pub(crate) fn unregister(&self, shortcut: Shortcut) {
        match self {
            Backend::X11(x11) => x11.unregister(shortcut),
            Backend::Portal(portal) => portal.unregister(shortcut),
        }
    }
}
