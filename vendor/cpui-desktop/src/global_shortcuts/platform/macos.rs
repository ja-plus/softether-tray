//! macOS: Carbon's hot keys, which need no permission from the user and work in a sandbox. A
//! press reaches the application's event handler on the main thread, from the event loop the
//! application runs.
//!
//! Scope: this module. Every `unsafe` block has a `// SAFETY:` comment.
#![allow(unsafe_code)] // Carbon and Text Input Services

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr;
use std::sync::{Arc, Mutex};

use cpui::{Key, Shortcut};

use super::super::{Name, Target};
use crate::mailbox::Mailbox;
use crate::{Error, Event};

/// `'cpui'`, which tells this crate's hot keys from the others' in the application.
const SIGNATURE: u32 = 0x6370_7569;
/// `kEventClassKeyboard` (`'keyb'`) and `kEventHotKeyPressed`.
const CLASS_KEYBOARD: u32 = 0x6b65_7962;
const HOT_KEY_PRESSED: u32 = 5;
/// `kEventParamDirectObject` (`'----'`) and `typeEventHotKeyID` (`'hkid'`).
const PARAM_DIRECT_OBJECT: u32 = 0x2d2d_2d2d;
const TYPE_HOT_KEY_ID: u32 = 0x686b_6964;
/// `eventNotHandledErr`, `eventHotKeyExistsErr` and `eventHotKeyInvalidErr`.
const NOT_HANDLED: i32 = -9874;
const EXISTS: i32 = -9878;
/// `cmdKey`, `shiftKey`, `optionKey` and `controlKey`.
const CMD: u32 = 1 << 8;
const SHIFT: u32 = 1 << 9;
const OPTION: u32 = 1 << 11;
const CONTROL: u32 = 1 << 12;

#[repr(C)]
#[derive(Clone, Copy)]
struct HotKeyId {
    signature: u32,
    id: u32,
}

#[repr(C)]
struct EventType {
    class: u32,
    kind: u32,
}

type Handler = extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(
        target: *mut c_void,
        handler: Handler,
        count: u32,
        types: *const EventType,
        user_data: *mut c_void,
        out: *mut *mut c_void,
    ) -> i32;
    fn RemoveEventHandler(handler: *mut c_void) -> i32;
    fn RegisterEventHotKey(
        code: u32,
        mods: u32,
        id: HotKeyId,
        target: *mut c_void,
        options: u32,
        out: *mut *mut c_void,
    ) -> i32;
    fn UnregisterEventHotKey(hot_key: *mut c_void) -> i32;
    fn GetEventParameter(
        event: *mut c_void,
        name: u32,
        kind: u32,
        actual_kind: *mut u32,
        size: u32,
        actual_size: *mut u32,
        data: *mut c_void,
    ) -> i32;
    fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> *const c_void;
    fn TISGetInputSourceProperty(source: *const c_void, key: *const c_void) -> *const c_void;
    static kTISPropertyUnicodeKeyLayoutData: *const c_void;
    fn UCKeyTranslate(
        layout: *const u8,
        key_code: u16,
        action: u16,
        mods: u32,
        keyboard_type: u32,
        options: u32,
        dead_keys: *mut u32,
        capacity: usize,
        length: *mut usize,
        text: *mut u16,
    ) -> i32;
    fn LMGetKbdType() -> u8;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
    fn CFRelease(object: *const c_void);
}

/// What the handler reaches: the mailbox, and which hot key is which shortcut.
struct State {
    inbox: Arc<Mailbox<Event>>,
    keys: Mutex<HashMap<u32, Shortcut>>,
}

#[derive(Debug)]
pub(crate) struct Backend {
    /// Owned by the handler too, through `Arc::into_raw`, until `drop`.
    state: *const State,
    handler: *mut c_void,
    registered: RefCell<HashMap<Shortcut, (u32, *mut c_void)>>,
    next: Cell<u32>,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State").finish_non_exhaustive()
    }
}

impl Backend {
    pub(crate) fn new(inbox: &Arc<Mailbox<Event>>, _app_id: &str) -> Result<Backend, Error> {
        // SAFETY: takes no arguments and touches no memory.
        if unsafe { libc::pthread_main_np() } != 1 {
            return Err(Error::Unavailable(
                "global shortcuts on macOS are made on the main thread".into(),
            ));
        }
        let state = Arc::into_raw(Arc::new(State {
            inbox: inbox.clone(),
            keys: Mutex::default(),
        }));
        let types = [EventType {
            class: CLASS_KEYBOARD,
            kind: HOT_KEY_PRESSED,
        }];
        let mut handler = ptr::null_mut();
        // SAFETY: `types` outlives the call, which copies it; `state` stays alive until `drop`
        // removes the handler; `handler` is a live pointer to write the reference to.
        let status = unsafe {
            InstallEventHandler(
                GetApplicationEventTarget(),
                pressed,
                1,
                types.as_ptr(),
                state.cast_mut().cast(),
                &raw mut handler,
            )
        };
        if status != 0 {
            // SAFETY: `state` came from `Arc::into_raw` above, and no handler holds it.
            drop(unsafe { Arc::from_raw(state) });
            return Err(Error::Unavailable(format!(
                "the system refused an event handler ({status})"
            )));
        }
        Ok(Backend {
            state,
            handler,
            registered: RefCell::default(),
            next: Cell::new(1),
        })
    }

    pub(crate) fn register(
        &self,
        shortcut: Shortcut,
        target: Target,
        _: &str,
    ) -> Result<(), Error> {
        let code = key_code(target.key).ok_or(Error::Unsupported)?;
        let mods = [
            (target.mods.cmd, CMD),
            (target.mods.ctrl, CONTROL),
            (target.mods.alt, OPTION),
            (target.mods.shift, SHIFT),
        ]
        .into_iter()
        .filter(|(held, _)| *held)
        .fold(0, |mods, (_, flag)| mods | flag);
        let id = self.next.get();
        let mut hot_key = ptr::null_mut();
        // SAFETY: `hot_key` is a live pointer to write the reference to, and the application
        // event target is the one the handler was installed on.
        let status = unsafe {
            RegisterEventHotKey(
                u32::from(code),
                mods,
                HotKeyId {
                    signature: SIGNATURE,
                    id,
                },
                GetApplicationEventTarget(),
                0,
                &raw mut hot_key,
            )
        };
        match status {
            0 => {}
            EXISTS => return Err(Error::Taken),
            other => {
                return Err(Error::Unavailable(format!(
                    "the system refused the shortcut ({other})"
                )));
            }
        }
        self.next.set(id + 1);
        // SAFETY: `state` is alive until `drop`.
        if let Ok(mut keys) = unsafe { &*self.state }.keys.lock() {
            keys.insert(id, shortcut);
        }
        self.registered.borrow_mut().insert(shortcut, (id, hot_key));
        Ok(())
    }

    pub(crate) fn unregister(&self, shortcut: Shortcut) {
        if let Some((id, hot_key)) = self.registered.borrow_mut().remove(&shortcut) {
            // SAFETY: `hot_key` came from `RegisterEventHotKey` and is released once, here.
            unsafe { UnregisterEventHotKey(hot_key) };
            // SAFETY: `state` is alive until `drop`.
            if let Ok(mut keys) = unsafe { &*self.state }.keys.lock() {
                keys.remove(&id);
            }
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        for (_, hot_key) in self.registered.get_mut().values() {
            // SAFETY: as in `unregister`.
            unsafe { UnregisterEventHotKey(*hot_key) };
        }
        // SAFETY: the handler is removed before its data goes, and `state` is released once,
        // after it came from `Arc::into_raw`.
        unsafe {
            RemoveEventHandler(self.handler);
            drop(Arc::from_raw(self.state));
        }
    }
}

/// The handler of a pressed hot key: queues the shortcut it was registered for.
extern "C" fn pressed(_call: *mut c_void, event: *mut c_void, data: *mut c_void) -> i32 {
    let mut id = HotKeyId {
        signature: 0,
        id: 0,
    };
    // SAFETY: `event` is the event being handled, and `id` is as big as the parameter.
    let status = unsafe {
        GetEventParameter(
            event,
            PARAM_DIRECT_OBJECT,
            TYPE_HOT_KEY_ID,
            ptr::null_mut(),
            size_of::<HotKeyId>() as u32,
            ptr::null_mut(),
            (&raw mut id).cast(),
        )
    };
    if status != 0 || id.signature != SIGNATURE {
        return NOT_HANDLED;
    }
    // SAFETY: `data` is the `State` the handler was installed with, alive until it is removed.
    let state = unsafe { &*data.cast::<State>() };
    let shortcut = state.keys.lock().ok().and_then(|keys| keys.get(&id.id).copied());
    match shortcut {
        Some(shortcut) => {
            state.inbox.push(Event::Pressed(shortcut));
            0
        }
        None => NOT_HANDLED,
    }
}

/// The key code of `key` on the keyboard in use. A character is the key that types it without a
/// modifier, on the current layout, or the ASCII one if the current has none.
fn key_code(key: Name) -> Option<u16> {
    match key {
        Name::Named(key) => Some(match key {
            Key::Enter => 36,
            Key::Tab => 48,
            Key::Space => 49,
            Key::Backspace => 51,
            Key::Escape => 53,
            Key::Insert => 114,
            Key::Home => 115,
            Key::PageUp => 116,
            Key::Delete => 117,
            Key::End => 119,
            Key::PageDown => 121,
            Key::Left => 123,
            Key::Right => 124,
            Key::Down => 125,
            Key::Up => 126,
            Key::F1 => 122,
            Key::F2 => 120,
            Key::F3 => 99,
            Key::F4 => 118,
            Key::F5 => 96,
            Key::F6 => 97,
            Key::F7 => 98,
            Key::F8 => 100,
            Key::F9 => 101,
            Key::F10 => 109,
            Key::F11 => 103,
            Key::F12 => 111,
            _ => return None,
        }),
        Name::Char(c) => layout_code(c),
    }
}

/// The key that types `c` with no modifier, found by asking the keyboard layout what each of the
/// keys types.
fn layout_code(c: char) -> Option<u16> {
    // SAFETY: returns a reference the caller owns, or null.
    let source = unsafe { TISCopyCurrentASCIICapableKeyboardLayoutInputSource() };
    if source.is_null() {
        return None;
    }
    // SAFETY: `source` is a live input source, and the key is the framework's own constant.
    let data = unsafe { TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData) };
    let found = if data.is_null() {
        None
    } else {
        // SAFETY: `data` is the layout's data, which `source` keeps alive.
        let layout = unsafe { CFDataGetBytePtr(data) };
        // SAFETY: returns the keyboard's type, no pointers.
        let keyboard = u32::from(unsafe { LMGetKbdType() });
        (0..128_u16).find(|&code| {
            let mut dead = 0;
            let mut length = 0;
            let mut text = [0_u16; 4];
            // SAFETY: `layout` is a layout's data and the buffers are as long as stated.
            let status = unsafe {
                UCKeyTranslate(
                    layout,
                    code,
                    0,
                    0,
                    keyboard,
                    1,
                    &raw mut dead,
                    text.len(),
                    &raw mut length,
                    text.as_mut_ptr(),
                )
            };
            status == 0 && length == 1 && text[0] == u16::from(c as u8)
        })
    };
    // SAFETY: releases the reference that was copied above, once.
    unsafe { CFRelease(source) };
    found
}
