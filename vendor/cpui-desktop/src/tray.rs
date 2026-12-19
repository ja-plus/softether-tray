//! An icon in the system's notification area or menu bar, with a tooltip and a menu, for an
//! application that keeps running without a window or hides it.

mod menu;
mod platform;

#[cfg(any(
    windows,
    all(unix, not(any(target_vendor = "apple", target_os = "android")))
))]
mod image;

use std::marker::PhantomData;
use std::sync::Arc;

use cpui::{Bitmap, Waker};

use crate::Error;
use crate::mailbox::Mailbox;

pub use menu::{TrayItem, TrayMenu};

/// What the user did to a [`Tray`], read with [`Tray::events`].
///
/// # Examples
///
/// ```no_run
/// use cpui_desktop::{Tray, TrayEvent};
///
/// # fn run(tray: &Tray) {
/// for event in tray.events() {
///     match event {
///         TrayEvent::Clicked => println!("the icon was clicked"),
///         TrayEvent::Menu(id) => println!("{id} was picked"),
///         _ => {}
///     }
/// }
/// # }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TrayEvent {
    /// The user clicked the icon, or chose it with the keyboard, where that does not open the
    /// menu. A menu opens from a click on macOS, and on GNOME, where a double click is this
    /// instead. An application that answers `Clicked` should have the same answer in its menu.
    Clicked,
    /// The user picked an item of the menu, which was made with this id.
    Menu(String),
}

/// An icon in the notification area of Windows, the menu bar of macOS, or the status area of a
/// Linux desktop, with a tooltip and a menu. Keep it for as long as the icon should stay: dropping
/// it removes the icon.
///
/// Make it in [`App::update`](cpui::App::update), where the event loop is running, and on the
/// thread that runs the application, as macOS needs; it cannot be sent to another thread. An
/// application with no window starts with [`cpui::run_in_background`], and opens its windows
/// when the icon or its menu asks.
///
/// A tray is not always there to be had: [`Tray::new`] gives [`Error::Unavailable`] where there is
/// no area to put the icon in, and the application then shows its window instead.
///
/// # Examples
///
/// ```no_run
/// use cpui::{App, AppControl, Bitmap, Options, Ui, Window};
/// use cpui_desktop::{Tray, TrayEvent, TrayItem, TrayMenu};
///
/// # fn icon() -> Bitmap { Bitmap::from_rgba(1, 1, vec![0, 0, 0, 255]).unwrap() }
/// #[derive(Default)]
/// struct Notes {
///     tray: Option<Tray>,
///     tried: bool,
/// }
///
/// impl App for Notes {
///     fn ui(&mut self, ui: &mut Ui<'_>) {
///         ui.text("Notes");
///     }
///
///     fn update(&mut self, app: &mut AppControl<'_>) {
///         if !self.tried {
///             self.tried = true;
///             match Tray::new("com.example.Notes", &icon()) {
///                 Ok(tray) => {
///                     tray.wake_with(app.waker());
///                     tray.set_tooltip("Notes");
///                     tray.set_menu(
///                         &TrayMenu::new()
///                             .item(TrayItem::new("open", "Open Notes"))
///                             .separator()
///                             .item(TrayItem::new("quit", "Quit")),
///                     );
///                     self.tray = Some(tray);
///                 }
///                 // No place for an icon: show the window instead.
///                 Err(_) => app.open_window(Window::MAIN, Options::new("Notes")),
///             }
///         }
///         let events: Vec<_> = self.tray.iter().flat_map(Tray::events).collect();
///         for event in events {
///             match event {
///                 TrayEvent::Clicked => app.open_window(Window::MAIN, Options::new("Notes")),
///                 TrayEvent::Menu(id) if id == "open" => {
///                     app.open_window(Window::MAIN, Options::new("Notes"));
///                 }
///                 TrayEvent::Menu(id) if id == "quit" => app.quit(),
///                 _ => {}
///             }
///         }
///     }
/// }
///
/// fn main() -> Result<(), cpui::Error> {
///     cpui::run_in_background(Options::new("Notes"), Notes::default())
/// }
/// ```
#[derive(Debug)]
pub struct Tray {
    inbox: Arc<Mailbox<TrayEvent>>,
    backend: platform::Backend,
    /// What the system keeps for the thread that made it.
    _thread: PhantomData<*const ()>,
}

impl Tray {
    /// Puts an icon in the system's area for them, showing `icon`. `app_id` names the
    /// application, as [`Options::app_id`](cpui::Options::app_id) does, for the desktop to tell
    /// its icons apart.
    ///
    /// The icon is a square or any other shape, drawn as large as the system asks for, at 16 to 32
    /// pixels, so give it at least 32 × 32 (and 64 × 64 for a Retina display). On macOS an icon of
    /// black and transparent pixels alone is a template image, which the menu bar draws white on a
    /// dark bar.
    ///
    /// # Errors
    ///
    /// [`Error::Unavailable`] with the reason when there is no place for the icon: no
    /// notification area on Windows, no host of status icons on Linux, which GNOME has only with
    /// an extension, a thread that is not the main one on macOS, or a platform that has no tray,
    /// as Android, iOS and the web.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use cpui::Bitmap;
    /// use cpui_desktop::Tray;
    ///
    /// let icon = Bitmap::from_rgba(32, 32, [0, 0, 0, 255].repeat(32 * 32)).unwrap();
    /// match Tray::new("com.example.Notes", &icon) {
    ///     Ok(tray) => { /* keep it */ drop(tray) }
    ///     Err(error) => eprintln!("no tray icon: {error}"),
    /// }
    /// ```
    pub fn new(app_id: &str, icon: &Bitmap) -> Result<Tray, Error> {
        let inbox = Arc::new(Mailbox::default());
        let backend = platform::Backend::new(&inbox, app_id, icon)?;
        Ok(Tray {
            inbox,
            backend,
            _thread: PhantomData,
        })
    }

    /// Shows `icon` instead, as [`Tray::new`] describes it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use cpui::Bitmap;
    /// use cpui_desktop::Tray;
    ///
    /// # fn run(tray: &Tray) {
    /// let unread = Bitmap::from_rgba(32, 32, [37, 99, 235, 255].repeat(32 * 32)).unwrap();
    /// tray.set_icon(&unread);
    /// # }
    /// ```
    pub fn set_icon(&self, icon: &Bitmap) {
        self.backend.set_icon(icon);
    }

    /// Sets the text shown when the pointer rests on the icon: at most 127 characters on Windows,
    /// where a longer one is cut. An empty text clears it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use cpui_desktop::Tray;
    ///
    /// # fn run(tray: &Tray) {
    /// tray.set_tooltip("Notes: 3 unread");
    /// # }
    /// ```
    pub fn set_tooltip(&self, tooltip: &str) {
        self.backend.set_tooltip(tooltip);
    }

    /// Sets the menu the user opens from the icon, in place of the one before. A tray made with
    /// no menu has an empty one, which is nothing to open on Windows and macOS.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use cpui_desktop::{Tray, TrayItem, TrayMenu};
    ///
    /// # fn run(tray: &Tray) {
    /// tray.set_menu(&TrayMenu::new().item(TrayItem::new("quit", "Quit")));
    /// # }
    /// ```
    pub fn set_menu(&self, menu: &TrayMenu) {
        self.backend.set_menu(menu);
    }

    /// Sets the waker that requests a frame whenever the user uses the icon, so that
    /// [`App::update`](cpui::App::update) runs and reads it. Call it with
    /// [`AppControl::waker`](cpui::AppControl::waker); the first waker is kept, so it may be
    /// called on every run.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use cpui_desktop::Tray;
    ///
    /// # cpui::doctest::show(move |ui| {
    /// # let icon = cpui::Bitmap::from_rgba(1, 1, vec![0, 0, 0, 255]).unwrap();
    /// if let Ok(tray) = Tray::new("com.example.Notes", &icon) {
    ///     tray.wake_with(ui.waker());
    /// }
    /// # });
    /// ```
    pub fn wake_with(&self, waker: Waker) {
        self.inbox.wake_with(waker);
    }

    /// Takes what the user did since the last call, oldest first.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use cpui_desktop::{Tray, TrayEvent};
    ///
    /// # fn run(tray: &Tray) {
    /// let quit = tray.events().any(|event| event == TrayEvent::Menu("quit".into()));
    /// # }
    /// ```
    pub fn events(&self) -> impl Iterator<Item = TrayEvent> + use<> {
        self.inbox.take()
    }
}

#[cfg(test)]
mod tests;
