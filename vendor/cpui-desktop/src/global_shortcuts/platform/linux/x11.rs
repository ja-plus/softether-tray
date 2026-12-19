//! X11: a grab of the key on the root window makes the X server send it to this process, whichever
//! window has the keyboard. The grabs are on a connection of their own, read by a thread of its
//! own, and go with it.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use cpui::{Key, Shortcut};
use x11rb::connection::Connection;
use x11rb::errors::ReplyError;
use x11rb::protocol::xkb::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConnectionExt as _, CreateWindowAux, EventMask, GrabMode,
    ModMask, Window, WindowClass,
};
use x11rb::protocol::{ErrorKind, Event as XEvent};
use x11rb::rust_connection::RustConnection;
use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT};

use super::super::super::{Name, Target};
use crate::mailbox::Mailbox;
use crate::{Error, Event};

/// The keysyms `Num_Lock` and `Scroll_Lock`, whose modifiers a grab must ignore, as it must
/// `Lock` (Caps Lock), or it would work only with all the lock keys off.
const NUM_LOCK: u32 = 0xff7f;
const SCROLL_LOCK: u32 = 0xff14;
const LOCK: u16 = 1 << 1;

/// What the thread that reads the connection reaches.
struct Shared {
    connection: RustConnection,
    root: Window,
    /// Grabbed (key code, modifiers) to its shortcut.
    keys: Mutex<HashMap<(u8, u16), Shortcut>>,
    /// The modifiers a press is the same with and without: the lock keys.
    ignored: u16,
    stop: AtomicBool,
}

#[derive(Debug)]
pub(crate) struct Backend {
    shared: Arc<Shared>,
    /// An unmapped window that receives the message that stops the thread.
    waker: Window,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shared").finish_non_exhaustive()
    }
}

impl Backend {
    pub(crate) fn new(inbox: &Arc<Mailbox<Event>>) -> Result<Backend, Error> {
        let (connection, screen) = RustConnection::connect(None).map_err(unavailable)?;
        let roots = &connection.setup().roots;
        let root = roots.get(screen).ok_or_else(|| unavailable("no such X screen"))?.root;
        // A held key then repeats as presses alone, which are told from a new press by the
        // release that a new press follows.
        if let Ok(reply) = connection.xkb_use_extension(1, 0).map_err(unavailable)?.reply()
            && reply.supported
        {
            let flag = xkb::PerClientFlag::DETECTABLE_AUTO_REPEAT;
            let _ = connection.xkb_per_client_flags(
                xkb::ID::USE_CORE_KBD.into(),
                flag,
                flag,
                xkb::BoolCtrl::from(0u32),
                xkb::BoolCtrl::from(0u32),
                xkb::BoolCtrl::from(0u32),
            );
        }
        let ignored = ignored_modifiers(&connection)?;
        let waker = connection.generate_id().map_err(unavailable)?;
        connection
            .create_window(
                COPY_DEPTH_FROM_PARENT,
                waker,
                root,
                0,
                0,
                1,
                1,
                0,
                WindowClass::INPUT_ONLY,
                COPY_FROM_PARENT,
                &CreateWindowAux::new(),
            )
            .map_err(unavailable)?
            .check()
            .map_err(unavailable)?;
        let shared = Arc::new(Shared {
            connection,
            root,
            keys: Mutex::default(),
            ignored,
            stop: AtomicBool::new(false),
        });
        let thread = {
            let (shared, inbox) = (shared.clone(), inbox.clone());
            thread::Builder::new()
                .name("cpui-global-shortcuts".into())
                .spawn(move || read(&shared, &inbox))
                .map_err(unavailable)?
        };
        Ok(Backend {
            shared,
            waker,
            thread: Some(thread),
        })
    }

    pub(crate) fn register(&self, shortcut: Shortcut, target: Target) -> Result<(), Error> {
        let keycode = keycode(&self.shared.connection, target.key)?;
        let mods = modifiers(target);
        let mut grabbed = Vec::new();
        for lock in subsets(self.shared.ignored) {
            let grab = self.shared.connection.grab_key(
                false,
                self.shared.root,
                ModMask::from(mods | lock),
                keycode,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
            );
            match grab.map_err(unavailable)?.check() {
                Ok(()) => grabbed.push(lock),
                Err(error) => {
                    self.ungrab(keycode, mods, &grabbed);
                    return Err(match error {
                        ReplyError::X11Error(error) if error.error_kind == ErrorKind::Access => {
                            Error::Taken
                        }
                        other => unavailable(other),
                    });
                }
            }
        }
        if let Ok(mut keys) = self.shared.keys.lock() {
            keys.insert((keycode, mods), shortcut);
        }
        Ok(())
    }

    pub(crate) fn unregister(&self, shortcut: Shortcut) {
        let Ok(mut keys) = self.shared.keys.lock() else {
            return;
        };
        let grabbed: Vec<(u8, u16)> = keys
            .iter()
            .filter(|(_, held)| **held == shortcut)
            .map(|(key, _)| *key)
            .collect();
        for (keycode, mods) in grabbed {
            keys.remove(&(keycode, mods));
            self.ungrab(keycode, mods, &subsets(self.shared.ignored));
        }
    }

    fn ungrab(&self, keycode: u8, mods: u16, locks: &[u16]) {
        for lock in locks {
            let _ = self.shared.connection.ungrab_key(
                keycode,
                self.shared.root,
                ModMask::from(mods | lock),
            );
        }
        let _ = self.shared.connection.flush();
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        // The thread waits for an event: one sent to the window nobody else knows wakes it.
        let message = ClientMessageEvent::new(32, self.waker, AtomEnum::ATOM, [0; 5]);
        let _ = self
            .shared
            .connection
            .send_event(false, self.waker, EventMask::NO_EVENT, message);
        let _ = self.shared.connection.flush();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Queues the shortcut of each key the server sends, until told to stop.
fn read(shared: &Shared, inbox: &Mailbox<Event>) {
    let mut down = HashSet::new();
    while let Ok(event) = shared.connection.wait_for_event() {
        match event {
            XEvent::KeyPress(press) => {
                // A key held down sends presses with no release between them.
                if down.insert(press.detail) {
                    let mods = u16::from(press.state) & 0xff & !shared.ignored;
                    let shortcut = shared
                        .keys
                        .lock()
                        .ok()
                        .and_then(|keys| keys.get(&(press.detail, mods)).copied());
                    if let Some(shortcut) = shortcut {
                        inbox.push(Event::Pressed(shortcut));
                    }
                }
            }
            XEvent::KeyRelease(release) => {
                down.remove(&release.detail);
            }
            XEvent::ClientMessage(_) if shared.stop.load(Ordering::Acquire) => return,
            _ => {}
        }
    }
}

/// The modifier bits of `target`: Shift, Control and Mod1, which is Alt.
fn modifiers(target: Target) -> u16 {
    let mods = target.mods;
    u16::from(mods.shift) | u16::from(mods.ctrl) << 2 | u16::from(mods.alt) << 3
}

/// Every combination of the bits of `ignored`, `ignored` and zero included.
fn subsets(ignored: u16) -> Vec<u16> {
    let mut all = Vec::new();
    let mut subset = ignored;
    loop {
        all.push(subset);
        if subset == 0 {
            return all;
        }
        subset = (subset - 1) & ignored;
    }
}

/// The keysyms of each key code, in the first column of the keyboard's layout, which is its base.
struct Keymap {
    first: u8,
    per_key: usize,
    keysyms: Vec<u32>,
}

impl Keymap {
    fn of(connection: &RustConnection) -> Result<Keymap, Error> {
        let setup = connection.setup();
        let (first, last) = (setup.min_keycode, setup.max_keycode);
        let reply = connection
            .get_keyboard_mapping(first, last - first + 1)
            .map_err(unavailable)?
            .reply()
            .map_err(unavailable)?;
        Ok(Keymap {
            first,
            per_key: usize::from(reply.keysyms_per_keycode),
            keysyms: reply.keysyms,
        })
    }

    fn keysym(&self, keycode: u8) -> u32 {
        let Some(offset) = keycode.checked_sub(self.first) else {
            return 0;
        };
        self.keysyms.get(usize::from(offset) * self.per_key).copied().unwrap_or(0)
    }

    /// The key whose base is `keysym`.
    fn keycode(&self, keysym: u32) -> Option<u8> {
        let count = self.keysyms.len() / self.per_key.max(1);
        (0..count)
            .map(|index| self.first + index as u8)
            .find(|&keycode| self.keysym(keycode) == keysym)
    }
}

/// The Lock bit, and those of the modifiers that Num Lock and Scroll Lock set.
fn ignored_modifiers(connection: &RustConnection) -> Result<u16, Error> {
    let keymap = Keymap::of(connection)?;
    let mapping = connection
        .get_modifier_mapping()
        .map_err(unavailable)?
        .reply()
        .map_err(unavailable)?;
    let per = usize::from(mapping.keycodes_per_modifier()).max(1);
    let mut ignored = LOCK;
    for (bit, keycodes) in mapping.keycodes.chunks(per).enumerate() {
        let is_lock = keycodes
            .iter()
            .any(|&code| code != 0 && matches!(keymap.keysym(code), NUM_LOCK | SCROLL_LOCK));
        if is_lock {
            ignored |= 1 << bit;
        }
    }
    Ok(ignored)
}

fn keycode(connection: &RustConnection, key: Name) -> Result<u8, Error> {
    let keysym = match key {
        // The keysyms of the Latin-1 characters are their codes.
        Name::Char(c) => u32::from(c),
        Name::Named(key) => match key {
            Key::Backspace => 0xff08,
            Key::Tab => 0xff09,
            Key::Enter => 0xff0d,
            Key::Escape => 0xff1b,
            Key::Space => 0x20,
            Key::Home => 0xff50,
            Key::Left => 0xff51,
            Key::Up => 0xff52,
            Key::Right => 0xff53,
            Key::Down => 0xff54,
            Key::PageUp => 0xff55,
            Key::PageDown => 0xff56,
            Key::End => 0xff57,
            Key::Insert => 0xff63,
            Key::Delete => 0xffff,
            Key::F1 => 0xffbe,
            Key::F2 => 0xffbf,
            Key::F3 => 0xffc0,
            Key::F4 => 0xffc1,
            Key::F5 => 0xffc2,
            Key::F6 => 0xffc3,
            Key::F7 => 0xffc4,
            Key::F8 => 0xffc5,
            Key::F9 => 0xffc6,
            Key::F10 => 0xffc7,
            Key::F11 => 0xffc8,
            Key::F12 => 0xffc9,
            _ => return Err(Error::Unsupported),
        },
    };
    Keymap::of(connection)?.keycode(keysym).ok_or(Error::Unsupported)
}

fn unavailable(error: impl std::fmt::Display) -> Error {
    Error::Unavailable(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::process::Command;
    use std::time::{Duration, Instant};

    use super::*;

    /// Needs an X server and `xdotool`, which `scripts/x11-test.sh` provides.
    #[test]
    #[ignore = "needs an X server and xdotool"]
    fn a_grabbed_key_is_pressed_from_any_window_and_is_free_again_once_dropped() {
        let shortcut = Shortcut::parse("ctrl-shift-space").unwrap();
        let target = Target::of(shortcut).unwrap();
        let inbox = Arc::new(Mailbox::default());
        let first = Backend::new(&inbox).unwrap();
        first.register(shortcut, target).unwrap();

        // Another connection, as another application, cannot grab it.
        let other = Backend::new(&Arc::default()).unwrap();
        assert_eq!(other.register(shortcut, target), Err(Error::Taken));

        // With Caps Lock on too, which changes the modifiers the server reports.
        for keys in [
            "ctrl+shift+space",
            "Caps_Lock",
            "ctrl+shift+space",
            "Caps_Lock",
        ] {
            Command::new("xdotool").args(["key", keys]).status().unwrap();
        }
        let until = Instant::now() + Duration::from_secs(3);
        let mut presses = 0;
        while presses < 2 && Instant::now() < until {
            presses += inbox.take().filter(|event| *event == Event::Pressed(shortcut)).count();
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(presses, 2);

        drop(first);
        assert!(other.register(shortcut, target).is_ok());
    }
}
