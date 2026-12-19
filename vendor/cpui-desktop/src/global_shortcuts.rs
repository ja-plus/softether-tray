//! Shortcuts that work whichever application has the keyboard.

mod platform;

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use cpui::{Key, KeyCode, Mods, Shortcut, Waker};

use crate::Error;
use crate::mailbox::Mailbox;

/// What happened to a registered shortcut.
///
/// # Examples
///
/// ```
/// use cpui::Shortcut;
/// use cpui_desktop::{Event, GlobalShortcuts};
///
/// # fn handle(shortcuts: &GlobalShortcuts) {
/// for event in shortcuts.events() {
///     match event {
///         Event::Pressed(shortcut) => println!("{shortcut} was pressed"),
///         Event::Rejected(shortcut) => println!("{shortcut} is not in use"),
///         _ => {}
///     }
/// }
/// # }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// The shortcut was pressed, in whichever application had the keyboard. Holding it down does
    /// not repeat it.
    Pressed(Shortcut),
    /// The system turned a shortcut down after [`GlobalShortcuts::register`] accepted it. This is
    /// only on Wayland, where the desktop asks the user and may refuse.
    Rejected(Shortcut),
}

/// Shortcuts that work whichever application has the keyboard, such as one that brings a window
/// forward from the tray.
///
/// Keep it for as long as the shortcuts should work: dropping it registers none of them any
/// longer. On macOS it must be made on the main thread, as `main` and [`App::update`] are, and
/// stays there.
///
/// [`App::update`]: cpui::App::update
///
/// # Examples
///
/// ```no_run
/// use cpui::{App, AppControl, Shortcut, Ui, Window};
/// use cpui_desktop::{Event, GlobalShortcuts};
///
/// struct Launcher(GlobalShortcuts);
///
/// impl App for Launcher {
///     fn ui(&mut self, ui: &mut Ui<'_>) {
///         ui.text("Press Ctrl+Shift+Space anywhere.");
///     }
///
///     fn update(&mut self, app: &mut AppControl<'_>) {
///         self.0.wake_with(app.waker());
///         for event in self.0.events() {
///             if let Event::Pressed(_) = event {
///                 app.focus_window(Window::MAIN);
///             }
///         }
///     }
/// }
///
/// fn main() -> Result<(), Box<dyn std::error::Error>> {
///     let shortcuts = GlobalShortcuts::new("com.example.Launcher")?;
///     let summon = Shortcut::parse("mod-shift-space").unwrap();
///     shortcuts.register(summon, "Bring the launcher forward")?;
///     cpui::run(cpui::Options::new("Launcher"), Launcher(shortcuts))?;
///     Ok(())
/// }
/// ```
#[derive(Debug)]
pub struct GlobalShortcuts {
    inbox: Arc<Mailbox<Event>>,
    held: Mutex<HashSet<Shortcut>>,
    backend: platform::Backend,
}

impl GlobalShortcuts {
    /// Connects to what the system registers shortcuts with. `app_id` names the application, as
    /// [`Options::app_id`](cpui::Options::app_id) does: on Wayland the desktop knows the
    /// application by it, so it is the name of the application's desktop file without `.desktop`,
    /// such as `com.example.Launcher`. Other platforms do not use it.
    ///
    /// # Errors
    ///
    /// [`Error::Unavailable`] with the reason when the system gives no way to: no display
    /// server, a Wayland desktop without the shortcuts portal, a thread that is not the main one
    /// on macOS, or a platform that has no global shortcuts, as Android, iOS and the web.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use cpui_desktop::GlobalShortcuts;
    ///
    /// match GlobalShortcuts::new("com.example.Launcher") {
    ///     Ok(shortcuts) => { /* register */ drop(shortcuts) }
    ///     Err(error) => eprintln!("no global shortcuts: {error}"),
    /// }
    /// ```
    pub fn new(app_id: &str) -> Result<GlobalShortcuts, Error> {
        let inbox = Arc::new(Mailbox::default());
        let backend = platform::Backend::new(&inbox, app_id)?;
        Ok(GlobalShortcuts {
            inbox,
            held: Mutex::default(),
            backend,
        })
    }

    /// Registers `shortcut`, which then comes as [`Event::Pressed`] whichever application has the
    /// keyboard. `description` says what it does, for the system to show the user: only Wayland
    /// does.
    ///
    /// A key is a letter, a digit, one of `` `-=[]\;',./ ``, or one of Backspace, Delete,
    /// Insert, the arrows, Home, End, Enter, Tab, Space, Escape, Page Up, Page Down and F1 to F12.
    /// A letter or digit is the one the current keyboard layout types without a modifier. `mod`
    /// is Command on macOS and Control elsewhere, and `cmd` is for macOS only.
    ///
    /// On Wayland the desktop owns the keys: it may ask the user, who can choose another key or
    /// none, and the result is not known when this returns. A shortcut it turns down comes as
    /// [`Event::Rejected`].
    ///
    /// # Errors
    ///
    /// [`Error::Taken`] when this application, or another, holds the shortcut,
    /// [`Error::Unsupported`] when the system cannot register it, and [`Error::Unavailable`] with
    /// the reason when the system refuses to.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use cpui::Shortcut;
    /// use cpui_desktop::{Error, GlobalShortcuts};
    ///
    /// # fn run(shortcuts: &GlobalShortcuts) {
    /// let capture = Shortcut::parse("mod-shift-4").unwrap();
    /// match shortcuts.register(capture, "Take a screenshot") {
    ///     Err(Error::Taken) => eprintln!("another application has {capture}"),
    ///     other => other.unwrap(),
    /// }
    /// # }
    /// ```
    pub fn register(&self, shortcut: Shortcut, description: &str) -> Result<(), Error> {
        let target = Target::of(shortcut)?;
        let mut held = self.held.lock().map_err(|_| poisoned())?;
        if held.contains(&shortcut) {
            return Err(Error::Taken);
        }
        self.backend.register(shortcut, target, description)?;
        held.insert(shortcut);
        Ok(())
    }

    /// Stops `shortcut`, which `register` registered, from being taken from the other applications.
    /// A shortcut that is not registered is left as it is.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use cpui::Shortcut;
    /// use cpui_desktop::GlobalShortcuts;
    ///
    /// # fn run(shortcuts: &GlobalShortcuts) {
    /// shortcuts.unregister(Shortcut::parse("mod-shift-space").unwrap());
    /// # }
    /// ```
    pub fn unregister(&self, shortcut: Shortcut) {
        if let Ok(mut held) = self.held.lock()
            && held.remove(&shortcut)
        {
            self.backend.unregister(shortcut);
        }
    }

    /// Sets the waker that requests a frame whenever a shortcut is pressed, so that
    /// [`App::update`](cpui::App::update) runs and reads it. Call it from `update` with
    /// [`AppControl::waker`](cpui::AppControl::waker); the first waker is kept, so it may be
    /// called on every run.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use cpui_desktop::GlobalShortcuts;
    ///
    /// # cpui::doctest::show(move |ui| {
    /// if let Ok(shortcuts) = GlobalShortcuts::new("com.example.Launcher") {
    ///     shortcuts.wake_with(ui.waker());
    /// }
    /// # });
    /// ```
    pub fn wake_with(&self, waker: Waker) {
        self.inbox.wake_with(waker);
    }

    /// Takes what happened to the shortcuts since the last call, oldest first.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use cpui_desktop::{Event, GlobalShortcuts};
    ///
    /// # fn run(shortcuts: &GlobalShortcuts) {
    /// let pressed = shortcuts.events().filter(|event| matches!(event, Event::Pressed(_))).count();
    /// # }
    /// ```
    pub fn events(&self) -> impl Iterator<Item = Event> + use<> {
        let events: Vec<Event> = self.inbox.take().collect();
        // A shortcut the system turned down is free to register again.
        if let Ok(mut held) = self.held.lock() {
            for event in &events {
                if let Event::Rejected(shortcut) = event {
                    held.remove(shortcut);
                }
            }
        }
        events.into_iter()
    }
}

fn poisoned() -> Error {
    Error::Unavailable("a thread panicked while registering a shortcut".into())
}

/// The key of a shortcut, as the keys that every system names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Target {
    pub(crate) mods: Mods,
    pub(crate) key: Name,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Name {
    /// A character of the base layer, in lower case.
    Char(char),
    Named(Key),
}

/// The characters, besides letters and digits, a key may be.
const PUNCTUATION: &str = "`-=[]\\;',./";

impl Target {
    /// What `shortcut` asks for, or [`Error::Unsupported`].
    pub(crate) fn of(shortcut: Shortcut) -> Result<Target, Error> {
        let Shortcut { mods, key } = shortcut;
        if mods.cmd && !cfg!(target_vendor = "apple") {
            return Err(Error::Unsupported);
        }
        let key = match key {
            KeyCode::Char(c) => {
                let c = c.to_ascii_lowercase();
                if !(c.is_ascii_alphanumeric() || PUNCTUATION.contains(c)) {
                    return Err(Error::Unsupported);
                }
                Name::Char(c)
            }
            KeyCode::Named(
                key @ (Key::Backspace
                | Key::Delete
                | Key::Insert
                | Key::Left
                | Key::Right
                | Key::Up
                | Key::Down
                | Key::Home
                | Key::End
                | Key::Enter
                | Key::Tab
                | Key::Space
                | Key::Escape
                | Key::PageUp
                | Key::PageDown
                | Key::F1
                | Key::F2
                | Key::F3
                | Key::F4
                | Key::F5
                | Key::F6
                | Key::F7
                | Key::F8
                | Key::F9
                | Key::F10
                | Key::F11
                | Key::F12),
            ) => Name::Named(key),
            KeyCode::Named(_) => return Err(Error::Unsupported),
        };
        Ok(Target { mods, key })
    }
}

#[cfg(test)]
mod tests;
