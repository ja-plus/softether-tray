//! Linux and BSD: a `StatusNotifierItem`, which the desktop's panel draws as an icon, with a
//! `com.canonical.dbusmenu` for its menu. Both are objects on the session bus, and the panel asks
//! them what to draw and tells them what the user did, so the icon works the same on Wayland and
//! X11.
//!
//! A panel that hosts status icons has a `StatusNotifierWatcher` on the bus, and the icon makes
//! itself known to it. GNOME has none without an extension, and the icon is then
//! [`Error::Unavailable`], which is better for the application to know than to keep running with
//! nothing to show. A watcher that comes back, as when the shell restarts, is told again.

mod item;
mod menu;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use async_channel::{Receiver, Sender};
use cpui::Bitmap;
use futures_lite::{StreamExt, future};
use zbus::fdo::DBusProxy;
use zbus::names::{BusName, WellKnownName};
use zbus::{Connection, Proxy, connection};

use crate::mailbox::Mailbox;
use crate::tray::image;
use crate::{Error, TrayEvent, TrayMenu};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
/// The sizes the icon is given in, for the panel to take the closest to what it draws.
const SIZES: [u32; 6] = [16, 22, 24, 32, 48, 64];

/// What the objects on the bus answer from, and the thread changes.
pub(super) struct State {
    inbox: Arc<Mailbox<TrayEvent>>,
    app_id: String,
    inner: Mutex<Inner>,
}

struct Inner {
    /// The icon as ARGB pixmaps of each size, which the protocol asks for.
    pixmaps: Vec<(i32, i32, Vec<u8>)>,
    tooltip: String,
    menu: menu::Layout,
}

/// What a caller asks of the thread: to tell the panel of a change.
enum Command {
    Icon,
    Tooltip,
    Menu(u32),
}

#[derive(Debug)]
pub(crate) struct Backend {
    state: Arc<State>,
    commands: Option<Sender<Command>>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State").finish_non_exhaustive()
    }
}

impl Backend {
    pub(crate) fn new(
        inbox: &Arc<Mailbox<TrayEvent>>,
        app_id: &str,
        icon: &Bitmap,
    ) -> Result<Backend, Error> {
        let state = Arc::new(State {
            inbox: inbox.clone(),
            app_id: app_id.to_owned(),
            inner: Mutex::new(Inner {
                pixmaps: pixmaps(icon),
                tooltip: String::new(),
                menu: menu::Layout::new(&TrayMenu::new(), 1),
            }),
        });
        let (connection, service) = zbus::block_on(connect(&state))?;
        let (commands, queue) = async_channel::unbounded();
        let thread = thread::Builder::new()
            .name("cpui-tray".into())
            .spawn(move || zbus::block_on(run(&connection, &service, &queue)))
            .map_err(unavailable)?;
        Ok(Backend {
            state,
            commands: Some(commands),
            thread: Some(thread),
        })
    }

    pub(crate) fn set_icon(&self, icon: &Bitmap) {
        if let Ok(mut inner) = self.state.inner.lock() {
            inner.pixmaps = pixmaps(icon);
        }
        self.send(Command::Icon);
    }

    pub(crate) fn set_tooltip(&self, tooltip: &str) {
        if let Ok(mut inner) = self.state.inner.lock() {
            inner.tooltip = tooltip.to_owned();
        }
        self.send(Command::Tooltip);
    }

    pub(crate) fn set_menu(&self, menu: &TrayMenu) {
        let revision = self.state.inner.lock().ok().map(|mut inner| {
            let revision = inner.menu.revision() + 1;
            inner.menu = menu::Layout::new(menu, revision);
            revision
        });
        if let Some(revision) = revision {
            self.send(Command::Menu(revision));
        }
    }

    fn send(&self, command: Command) {
        if let Some(commands) = &self.commands {
            let _ = commands.try_send(command);
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        // The thread ends with its queue, and the name it held goes with its connection, which
        // takes the icon off the panel.
        self.commands.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Makes the objects, takes a name for the item, and makes it known to the watcher.
async fn connect(state: &Arc<State>) -> Result<(Connection, String), Error> {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let service = format!(
        "org.kde.StatusNotifierItem-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let connection = connection::Builder::session()
        .map_err(bus)?
        .name(service.as_str())
        .map_err(bus)?
        .serve_at(ITEM_PATH, item::Item::new(state.clone()))
        .map_err(bus)?
        .serve_at(MENU_PATH, menu::Menu::new(state.clone()))
        .map_err(bus)?
        .build()
        .await
        .map_err(bus)?;
    let owner = DBusProxy::new(&connection).await.map_err(bus)?;
    let watcher = WellKnownName::try_from(WATCHER).map_err(bus)?;
    if !owner.name_has_owner(BusName::from(watcher)).await.map_err(bus)? {
        return Err(Error::Unavailable(
            "no panel hosts status icons (GNOME needs its AppIndicator extension)".into(),
        ));
    }
    register(&connection, &service).await?;
    Ok((connection, service))
}

async fn register(connection: &Connection, service: &str) -> Result<(), Error> {
    let watcher = Proxy::new(connection, WATCHER, WATCHER_PATH, WATCHER).await.map_err(bus)?;
    watcher
        .call_method("RegisterStatusNotifierItem", &(service,))
        .await
        .map_err(bus)?;
    Ok(())
}

/// Tells the panel of what the caller changes, and tells the watcher again when it comes back.
async fn run(connection: &Connection, service: &str, queue: &Receiver<Command>) {
    let Ok(owners) = async {
        let proxy = DBusProxy::new(connection).await?;
        proxy.receive_name_owner_changed_with_args(&[(0, WATCHER)]).await
    }
    .await
    else {
        return;
    };
    let mut owners = owners;
    loop {
        let command = async { queue.recv().await.ok().map(Input::Command) };
        let owner = async { owners.next().await.map(Input::Owner) };
        match future::or(command, owner).await {
            Some(Input::Command(command)) => changed(connection, command).await,
            Some(Input::Owner(change)) => {
                let appeared = change.args().is_ok_and(|args| args.new_owner().is_some());
                if appeared {
                    let _ = register(connection, service).await;
                }
            }
            None => break,
        }
    }
}

enum Input {
    Command(Command),
    Owner(zbus::fdo::NameOwnerChanged),
}

async fn changed(connection: &Connection, command: Command) {
    let _ = match command {
        Command::Icon => item::icon_changed(connection).await,
        Command::Tooltip => item::tooltip_changed(connection).await,
        Command::Menu(revision) => menu::layout_changed(connection, revision).await,
    };
}

/// The pixmaps of `icon` in each size, as ARGB in network byte order.
fn pixmaps(icon: &Bitmap) -> Vec<(i32, i32, Vec<u8>)> {
    SIZES
        .iter()
        .map(|&size| {
            let argb = image::scaled(icon, size)
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[3], p[0], p[1], p[2]])
                .collect();
            (size as i32, size as i32, argb)
        })
        .collect()
}

fn bus(error: impl std::fmt::Display) -> Error {
    Error::Unavailable(format!("the session bus: {error}"))
}

fn unavailable(error: impl std::fmt::Display) -> Error {
    Error::Unavailable(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::{TrayItem, TrayMenu};

    /// Needs the mock panel of `scripts/portal-test.sh`, which reads the icon and the menu, and
    /// if they are as made here, activates the item and picks "Open" and "a.txt".
    #[test]
    #[ignore = "needs the mock panel for status icons"]
    fn a_panel_reads_the_icon_and_menu_and_what_it_picks_comes_back() {
        let icon = Bitmap::from_rgba(2, 2, [255, 0, 0, 255].repeat(4)).unwrap();
        let inbox = Arc::new(Mailbox::default());
        let backend = Backend::new(&inbox, "com.example.CpuiTest", &icon).unwrap();
        backend.set_menu(
            &TrayMenu::new()
                .item(TrayItem::new("open", "Open"))
                .item(TrayItem::new("login", "Open at login").checked(true))
                .separator()
                .submenu("Recent", TrayMenu::new().item(TrayItem::new("a", "a.txt")))
                .item(TrayItem::new("quit", "Quit")),
        );
        let until = Instant::now() + Duration::from_secs(5);
        let mut events = Vec::new();
        while events.len() < 3 && Instant::now() < until {
            events.extend(inbox.take());
            std::thread::sleep(Duration::from_millis(50));
        }
        let picks = [
            TrayEvent::Clicked,
            TrayEvent::Menu("open".into()),
            TrayEvent::Menu("a".into()),
        ];
        assert_eq!(events, picks);
    }
}
