//! Windows: `RegisterHotKey`, which sends a registered key to the thread that registered it, as
//! a message. That thread is one of its own, with the message loop that reads them, since the
//! application's own loop does not pass a message that belongs to no window on.
//!
//! Scope: this module. Every `unsafe` block has a `// SAFETY:` comment.
#![allow(unsafe_code)] // Win32 calls

use std::collections::HashMap;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use cpui::{Key, Shortcut};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
    RegisterHotKey, UnregisterHotKey, VkKeyScanExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP, WM_HOTKEY, WM_QUIT,
    WM_USER,
};
use windows::core::HRESULT;

use super::super::{Name, Target};
use crate::mailbox::Mailbox;
use crate::{Error, Event};

/// `ERROR_HOTKEY_ALREADY_REGISTERED`.
const ALREADY_REGISTERED: u32 = 1409;
/// How long a change waits for the thread that makes it.
const WAIT: Duration = Duration::from_secs(5);

/// What the thread is asked to do, by a message that carries a pointer to it.
enum Command {
    Register {
        id: i32,
        shortcut: Shortcut,
        mods: HOT_KEY_MODIFIERS,
        vk: u32,
        done: Sender<Result<(), Error>>,
    },
    Unregister {
        id: i32,
        done: Sender<()>,
    },
}

#[derive(Debug)]
pub(crate) struct Backend {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
    ids: Mutex<HashMap<Shortcut, i32>>,
    next: AtomicI32,
}

impl Backend {
    pub(crate) fn new(inbox: &Arc<Mailbox<Event>>, _app_id: &str) -> Result<Backend, Error> {
        let (ready, thread_id) = mpsc::channel();
        let inbox = inbox.clone();
        let thread = thread::Builder::new()
            .name("cpui-global-shortcuts".into())
            .spawn(move || run(&inbox, &ready))
            .map_err(unavailable)?;
        let thread_id = thread_id.recv_timeout(WAIT).map_err(unavailable)?;
        Ok(Backend {
            thread_id,
            thread: Some(thread),
            ids: Mutex::default(),
            // Ids from 0 to 0xBFFF belong to the application.
            next: AtomicI32::new(1),
        })
    }

    pub(crate) fn register(
        &self,
        shortcut: Shortcut,
        target: Target,
        _: &str,
    ) -> Result<(), Error> {
        let vk = virtual_key(target.key)?;
        let mods = [
            (target.mods.alt, MOD_ALT),
            (target.mods.ctrl, MOD_CONTROL),
            (target.mods.shift, MOD_SHIFT),
        ]
        .into_iter()
        .filter(|(held, _)| *held)
        .fold(MOD_NOREPEAT, |mods, (_, flag)| mods | flag);
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (done, result) = mpsc::channel();
        self.send(Command::Register {
            id,
            shortcut,
            mods,
            vk,
            done,
        })?;
        result.recv_timeout(WAIT).map_err(unavailable)??;
        if let Ok(mut ids) = self.ids.lock() {
            ids.insert(shortcut, id);
        }
        Ok(())
    }

    pub(crate) fn unregister(&self, shortcut: Shortcut) {
        let id = self.ids.lock().ok().and_then(|mut ids| ids.remove(&shortcut));
        if let Some(id) = id {
            let (done, result) = mpsc::channel();
            if self.send(Command::Unregister { id, done }).is_ok() {
                let _ = result.recv_timeout(WAIT);
            }
        }
    }

    fn send(&self, command: Command) -> Result<(), Error> {
        let command = Box::into_raw(Box::new(command));
        // SAFETY: posts a message carrying `command`, which the thread takes back with
        // `Box::from_raw`; if the post fails, nobody has it and it is taken back here.
        let posted = unsafe {
            PostThreadMessageW(self.thread_id, WM_APP, WPARAM(0), LPARAM(command as isize))
        };
        posted.map_err(|error| {
            // SAFETY: the message did not go, so `command` is still ours.
            drop(unsafe { Box::from_raw(command) });
            unavailable(error)
        })
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        // SAFETY: posts a message to a thread by id; no pointers.
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Reads the messages of the thread: a registered key, and what to register.
fn run(inbox: &Mailbox<Event>, ready: &Sender<u32>) {
    let mut message = MSG::default();
    // A thread has no message queue until it asks for a message: this makes it, so that what is
    // posted from now on is kept.
    // SAFETY: `message` is a live `MSG`, and `WM_USER` twice asks for no message at all.
    let _ = unsafe { PeekMessageW(&mut message, None, WM_USER, WM_USER, PM_NOREMOVE) };
    // SAFETY: takes no arguments.
    let _ = ready.send(unsafe { GetCurrentThreadId() });
    let mut shortcuts: HashMap<i32, Shortcut> = HashMap::new();
    // SAFETY: `message` is a live `MSG`; the call is 0 on `WM_QUIT` and -1 on failure.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        match message.message {
            WM_HOTKEY => {
                if let Some(shortcut) = shortcuts.get(&(message.wParam.0 as i32)) {
                    inbox.push(Event::Pressed(*shortcut));
                }
            }
            WM_APP => {
                // SAFETY: the pointer is the `Box` that `send` made and posted, taken once.
                let command = unsafe { Box::from_raw(message.lParam.0 as *mut Command) };
                match *command {
                    Command::Register {
                        id,
                        shortcut,
                        mods,
                        vk,
                        done,
                    } => {
                        // SAFETY: no window: the key goes to this thread.
                        let result = unsafe { RegisterHotKey(None, id, mods, vk) };
                        let result = result.map_err(|error| {
                            if error.code() == HRESULT::from_win32(ALREADY_REGISTERED) {
                                Error::Taken
                            } else {
                                unavailable(error)
                            }
                        });
                        if result.is_ok() {
                            shortcuts.insert(id, shortcut);
                        }
                        let _ = done.send(result);
                    }
                    Command::Unregister { id, done } => {
                        // SAFETY: as above.
                        let _ = unsafe { UnregisterHotKey(None, id) };
                        shortcuts.remove(&id);
                        let _ = done.send(());
                    }
                }
            }
            _ => {}
        }
    }
    for id in shortcuts.keys() {
        // SAFETY: as above.
        let _ = unsafe { UnregisterHotKey(None, *id) };
    }
}

/// The virtual key of `key`. A character is the key that types it, unshifted, on the keyboard
/// layout of the calling thread.
fn virtual_key(key: Name) -> Result<u32, Error> {
    Ok(match key {
        Name::Char(c) => {
            // SAFETY: asks for the layout of the calling thread, which `0` stands for.
            let layout = unsafe { GetKeyboardLayout(0) };
            // SAFETY: takes a character and a layout, no pointers.
            let scan = unsafe { VkKeyScanExW(u16::from(c as u8), layout) };
            // -1 is a character no key types, and a high byte a modifier the key needs.
            if scan == -1 || scan >> 8 != 0 {
                return Err(Error::Unsupported);
            }
            u32::from(scan as u8)
        }
        Name::Named(key) => match key {
            Key::Backspace => 0x08,
            Key::Tab => 0x09,
            Key::Enter => 0x0d,
            Key::Escape => 0x1b,
            Key::Space => 0x20,
            Key::PageUp => 0x21,
            Key::PageDown => 0x22,
            Key::End => 0x23,
            Key::Home => 0x24,
            Key::Left => 0x25,
            Key::Up => 0x26,
            Key::Right => 0x27,
            Key::Down => 0x28,
            Key::Insert => 0x2d,
            Key::Delete => 0x2e,
            Key::F1 => 0x70,
            Key::F2 => 0x71,
            Key::F3 => 0x72,
            Key::F4 => 0x73,
            Key::F5 => 0x74,
            Key::F6 => 0x75,
            Key::F7 => 0x76,
            Key::F8 => 0x77,
            Key::F9 => 0x78,
            Key::F10 => 0x79,
            Key::F11 => 0x7a,
            Key::F12 => 0x7b,
            _ => return Err(Error::Unsupported),
        },
    })
}

fn unavailable(error: impl std::fmt::Display) -> Error {
    Error::Unavailable(error.to_string())
}
