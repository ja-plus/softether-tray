//! Wayland: the desktop portal's `GlobalShortcuts`, where the compositor owns the keyboard. A
//! program names its shortcuts and a key it would like for each; the desktop decides, often by
//! asking the user, who may choose another key or none.
//!
//! The portal binds the shortcuts of a session once, so a change of what is registered is a new
//! session with all of them. Shortcuts bound before stay bound, so the user is asked only about
//! the new ones. The calls run on a thread of their own, since the answer may wait for the user.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use async_channel::{Receiver, Sender};
use cpui::{Key, Shortcut};
use futures_lite::{StreamExt, future};
use zbus::message::Message;
use zbus::proxy::SignalStream;
use zbus::proxy::{Builder, CacheProperties};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, Proxy};

use crate::global_shortcuts::{Name, Target};
use crate::mailbox::Mailbox;
use crate::{Error, Event};

const SERVICE: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SHORTCUTS: &str = "org.freedesktop.portal.GlobalShortcuts";
const REQUEST: &str = "org.freedesktop.portal.Request";
const SESSION: &str = "org.freedesktop.portal.Session";
const REGISTRY: &str = "org.freedesktop.host.portal.Registry";
/// How long to wait for more changes before binding, so that the shortcuts an application
/// registers one after the other are asked about together.
const SETTLE: Duration = Duration::from_millis(100);

#[derive(Debug)]
pub(crate) struct Backend {
    commands: Sender<Command>,
}

/// What callers queue for the thread.
enum Command {
    Register(Wish),
    Unregister(Shortcut),
}

/// A shortcut the application registered.
#[derive(Clone)]
struct Wish {
    shortcut: Shortcut,
    /// The portal's name for it, and the text the user is shown.
    id: String,
    description: String,
    /// The key it would like, as the shortcuts specification writes one.
    trigger: String,
}

/// What ends the wait for the desktop's answer.
enum Interrupt {
    Command(Command),
    Stop,
}

/// What the thread waits for.
enum Input {
    Command(Command),
    /// Every sender is gone.
    Stop,
    Activated(Message),
}

impl Backend {
    pub(crate) fn new(inbox: &Arc<Mailbox<Event>>, app_id: &str) -> Result<Backend, Error> {
        let (connection, proxy, activated) = zbus::block_on(connect(app_id))?;
        let (commands, queue) = async_channel::unbounded();
        let mut server = Server {
            connection,
            proxy,
            inbox: inbox.clone(),
            wishes: Vec::new(),
            session: None,
        };
        std::thread::Builder::new()
            .name("cpui-global-shortcuts".into())
            .spawn(move || zbus::block_on(server.run(activated, queue)))
            .map_err(unavailable)?;
        Ok(Backend { commands })
    }

    pub(crate) fn register(
        &self,
        shortcut: Shortcut,
        target: Target,
        description: &str,
    ) -> Result<(), Error> {
        let id = shortcut.to_text().ok_or(Error::Unsupported)?;
        let wish = Wish {
            shortcut,
            id,
            description: description.to_owned(),
            trigger: trigger(target)?,
        };
        self.queue(Command::Register(wish))
    }

    pub(crate) fn unregister(&self, shortcut: Shortcut) {
        let _ = self.queue(Command::Unregister(shortcut));
    }

    fn queue(&self, command: Command) -> Result<(), Error> {
        self.commands
            .try_send(command)
            .map_err(|_| Error::Unavailable("the session bus connection was lost".into()))
    }
}

/// Connects to the portal, and follows the shortcuts that are pressed.
async fn connect(
    app_id: &str,
) -> Result<(Connection, Proxy<'static>, SignalStream<'static>), Error> {
    let connection = Connection::session().await.map_err(bus)?;
    // The portal needs to know which application this is. A launcher or a sandbox has told it
    // already, and an old portal has no registry: then this is refused, and the portal's own
    // answer to the first call follows.
    let registry = Proxy::new(&connection, SERVICE, PATH, REGISTRY).await.map_err(bus)?;
    let _ = registry
        .call_method("Register", &(app_id, HashMap::<&str, Value<'_>>::new()))
        .await;
    let proxy = Builder::<Proxy<'static>>::new(&connection)
        .destination(SERVICE)
        .and_then(|builder| builder.path(PATH))
        .and_then(|builder| builder.interface(SHORTCUTS))
        .map_err(bus)?
        .cache_properties(CacheProperties::No)
        .build()
        .await
        .map_err(bus)?;
    // The interface exists where the portal has a backend for it.
    proxy
        .get_property::<u32>("version")
        .await
        .map_err(|_| Error::Unavailable("the desktop portal has no global shortcuts".into()))?;
    let activated = proxy.receive_signal("Activated").await.map_err(bus)?;
    Ok((connection, proxy, activated))
}

struct Server {
    connection: Connection,
    proxy: Proxy<'static>,
    inbox: Arc<Mailbox<Event>>,
    wishes: Vec<Wish>,
    session: Option<OwnedObjectPath>,
}

impl Server {
    async fn run(&mut self, mut activated: SignalStream<'static>, queue: Receiver<Command>) {
        'serve: loop {
            let command = async {
                match queue.recv().await {
                    Ok(command) => Input::Command(command),
                    Err(_) => Input::Stop,
                }
            };
            let signal = async {
                match activated.next().await {
                    Some(message) => Input::Activated(message),
                    None => Input::Stop,
                }
            };
            match future::or(command, signal).await {
                Input::Command(command) => {
                    let mut next = Some(command);
                    while let Some(command) = next.take() {
                        self.apply(command);
                        // More may follow at once: bind them together.
                        std::thread::sleep(SETTLE);
                        while let Ok(command) = queue.try_recv() {
                            self.apply(command);
                        }
                        // The desktop may ask the user first, and the user may take long.
                        match self.bind(&queue).await {
                            Ok(()) => {}
                            Err(Interrupt::Command(command)) => next = Some(command),
                            Err(Interrupt::Stop) => break 'serve,
                        }
                    }
                }
                Input::Activated(message) => self.press(&message),
                Input::Stop => break,
            }
        }
        self.close().await;
    }

    fn apply(&mut self, command: Command) {
        match command {
            Command::Register(wish) => self.wishes.push(wish),
            Command::Unregister(shortcut) => self.wishes.retain(|wish| wish.shortcut != shortcut),
        }
    }

    /// Queues the shortcut of an `Activated` signal of the current session.
    fn press(&self, message: &Message) {
        let body = message.body();
        let Ok((session, id, _, _)) =
            body.deserialize::<(OwnedObjectPath, String, u64, HashMap<String, OwnedValue>)>()
        else {
            return;
        };
        if self.session.as_ref() != Some(&session) {
            return;
        }
        if let Some(wish) = self.wishes.iter().find(|wish| wish.id == id) {
            self.inbox.push(Event::Pressed(wish.shortcut));
        }
    }

    /// Makes a session that binds what is registered, and tells of what the desktop refuses.
    async fn bind(&mut self, queue: &Receiver<Command>) -> Result<(), Interrupt> {
        self.close().await;
        if self.wishes.is_empty() {
            return Ok(());
        }
        let Ok(session) = until_command(queue, self.create_session()).await? else {
            self.reject(|_| true);
            return Ok(());
        };
        self.session = Some(session.clone());
        let shortcuts: Vec<(&str, HashMap<&str, Value<'_>>)> = self
            .wishes
            .iter()
            .map(|wish| {
                let options = HashMap::from([
                    ("description", Value::from(wish.description.as_str())),
                    ("preferred_trigger", Value::from(wish.trigger.as_str())),
                ]);
                (wish.id.as_str(), options)
            })
            .collect();
        let bound = self.request("BindShortcuts", |token| {
            let options = HashMap::from([("handle_token", Value::from(token))]);
            (session.clone(), shortcuts.clone(), "", options)
        });
        let bound = until_command(queue, bound).await?;
        // A refusal, or a request that ended without one, leaves nothing bound.
        let bound = match bound {
            Ok((0, results)) => results.get("shortcuts").map(bound_ids),
            _ => None,
        }
        .unwrap_or_default();
        self.reject(|wish| !bound.contains(&wish.id));
        Ok(())
    }

    /// Drops the wishes the desktop turned down, and tells the application of each.
    fn reject(&mut self, turned_down: impl Fn(&Wish) -> bool) {
        let (rejected, kept) =
            std::mem::take(&mut self.wishes).into_iter().partition(|wish| turned_down(wish));
        self.wishes = kept;
        for wish in rejected {
            self.inbox.push(Event::Rejected(wish.shortcut));
        }
    }

    async fn create_session(&self) -> Result<OwnedObjectPath, Error> {
        let (code, results) = self
            .request("CreateSession", |token| {
                let session = format!("{token}_session");
                HashMap::from([
                    ("handle_token", Value::from(token)),
                    ("session_handle_token", Value::from(session)),
                ])
            })
            .await?;
        let handle = results.get("session_handle").and_then(|value| match &**value {
            Value::Str(path) => Some(path.to_string()),
            _ => None,
        });
        match (code, handle) {
            (0, Some(path)) => OwnedObjectPath::try_from(path).map_err(bus),
            _ => Err(Error::Unavailable("the portal refused a session".into())),
        }
    }

    async fn close(&mut self) {
        if let Some(session) = self.session.take()
            && let Ok(session) = Proxy::new(&self.connection, SERVICE, session, SESSION).await
        {
            let _ = session.call_method("Close", &()).await;
        }
    }

    /// Calls `method`, whose answer is a `Response` signal of the request it makes, and waits for
    /// that. `body` is given the token that names the request.
    async fn request<B>(
        &self,
        method: &str,
        body: impl FnOnce(String) -> B,
    ) -> Result<(u32, HashMap<String, OwnedValue>), Error>
    where
        B: zbus::export::serde::Serialize + zbus::zvariant::DynamicType,
    {
        static TOKEN: AtomicU32 = AtomicU32::new(0);
        let token = format!("cpui_{}", TOKEN.fetch_add(1, Ordering::Relaxed));
        let sender = self.connection.unique_name().map(|name| name.as_str().to_owned());
        let sender = sender.unwrap_or_default().trim_start_matches(':').replace('.', "_");
        let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
        // Followed before the call, or a quick answer would be missed.
        let request = Proxy::new(&self.connection, SERVICE, path.as_str(), REQUEST)
            .await
            .map_err(bus)?;
        let mut responses = request.receive_signal("Response").await.map_err(bus)?;
        let handle: OwnedObjectPath =
            self.proxy.call(method, &body(token.clone())).await.map_err(bus)?;
        if handle.as_str() != path {
            return Err(Error::Unavailable(
                "the portal named the request otherwise".into(),
            ));
        }
        let message = responses
            .next()
            .await
            .ok_or_else(|| Error::Unavailable("the portal went away".into()))?;
        message.body().deserialize::<(u32, HashMap<String, OwnedValue>)>().map_err(bus)
    }
}

/// Waits for `work`, or for the application to ask for something else, which makes it moot.
async fn until_command<T>(
    queue: &Receiver<Command>,
    work: impl Future<Output = T>,
) -> Result<T, Interrupt> {
    future::or(async { Ok(work.await) }, async {
        Err(match queue.recv().await {
            Ok(command) => Interrupt::Command(command),
            Err(_) => Interrupt::Stop,
        })
    })
    .await
}

/// The ids of the shortcuts a `BindShortcuts` answer holds.
fn bound_ids(shortcuts: &OwnedValue) -> Vec<String> {
    let Value::Array(array) = &**shortcuts else {
        return Vec::new();
    };
    array
        .iter()
        .filter_map(|shortcut| match shortcut {
            Value::Structure(structure) => match structure.fields().first() {
                Some(Value::Str(id)) => Some(id.to_string()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// The key a shortcut would like, as the shortcuts specification writes it: modifiers, then the
/// key's name in the keyboard library, joined by `+`.
fn trigger(target: Target) -> Result<String, Error> {
    let mut parts = Vec::new();
    for (held, name) in [
        (target.mods.ctrl, "CTRL"),
        (target.mods.alt, "ALT"),
        (target.mods.shift, "SHIFT"),
    ] {
        if held {
            parts.push(name.to_owned());
        }
    }
    parts.push(match target.key {
        Name::Char(c) if c.is_ascii_alphanumeric() => c.to_string(),
        Name::Char(c) => match c {
            '`' => "grave",
            '-' => "minus",
            '=' => "equal",
            '[' => "bracketleft",
            ']' => "bracketright",
            '\\' => "backslash",
            ';' => "semicolon",
            '\'' => "apostrophe",
            ',' => "comma",
            '.' => "period",
            '/' => "slash",
            _ => return Err(Error::Unsupported),
        }
        .to_owned(),
        Name::Named(key) => match key {
            Key::Backspace => "BackSpace".to_owned(),
            Key::Tab => "Tab".to_owned(),
            Key::Enter => "Return".to_owned(),
            Key::Escape => "Escape".to_owned(),
            Key::Space => "space".to_owned(),
            Key::Home => "Home".to_owned(),
            Key::End => "End".to_owned(),
            Key::Left => "Left".to_owned(),
            Key::Up => "Up".to_owned(),
            Key::Right => "Right".to_owned(),
            Key::Down => "Down".to_owned(),
            Key::PageUp => "Page_Up".to_owned(),
            Key::PageDown => "Page_Down".to_owned(),
            Key::Insert => "Insert".to_owned(),
            Key::Delete => "Delete".to_owned(),
            Key::F1 => "F1".to_owned(),
            Key::F2 => "F2".to_owned(),
            Key::F3 => "F3".to_owned(),
            Key::F4 => "F4".to_owned(),
            Key::F5 => "F5".to_owned(),
            Key::F6 => "F6".to_owned(),
            Key::F7 => "F7".to_owned(),
            Key::F8 => "F8".to_owned(),
            Key::F9 => "F9".to_owned(),
            Key::F10 => "F10".to_owned(),
            Key::F11 => "F11".to_owned(),
            Key::F12 => "F12".to_owned(),
            _ => return Err(Error::Unsupported),
        },
    });
    Ok(parts.join("+"))
}

fn bus(error: impl std::fmt::Display) -> Error {
    Error::Unavailable(format!("the desktop portal: {error}"))
}

fn unavailable(error: impl std::fmt::Display) -> Error {
    Error::Unavailable(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// Needs the mock portal of `scripts/portal-test.sh`, which binds every shortcut but one with
    /// "f12" in its name and presses each it bound.
    #[test]
    #[ignore = "needs the mock desktop portal"]
    fn the_portal_presses_what_it_binds_and_what_it_refuses_is_rejected() {
        let accepted = Shortcut::parse("mod-shift-space").unwrap();
        let refused = Shortcut::parse("alt-f12").unwrap();
        let inbox = Arc::new(Mailbox::default());
        let backend = Backend::new(&inbox, "com.example.CpuiTest").unwrap();
        for shortcut in [accepted, refused] {
            let target = Target::of(shortcut).unwrap();
            backend.register(shortcut, target, "A test").unwrap();
        }
        let until = Instant::now() + Duration::from_secs(5);
        let mut events = Vec::new();
        while events.len() < 2 && Instant::now() < until {
            events.extend(inbox.take());
            std::thread::sleep(Duration::from_millis(50));
        }
        events.sort_by_key(|event| matches!(event, Event::Rejected(_)));
        assert_eq!(events, [Event::Pressed(accepted), Event::Rejected(refused)]);
    }

    /// Needs the mock portal, which never answers a bind with "f11" in a shortcut's id.
    #[test]
    #[ignore = "needs the mock desktop portal"]
    fn a_question_the_user_leaves_open_does_not_hold_up_a_change() {
        let unanswered = Shortcut::parse("alt-f11").unwrap();
        let later = Shortcut::parse("mod-shift-space").unwrap();
        let inbox = Arc::new(Mailbox::default());
        let backend = Backend::new(&inbox, "com.example.CpuiTest").unwrap();
        backend.register(unanswered, Target::of(unanswered).unwrap(), "A test").unwrap();
        std::thread::sleep(Duration::from_millis(500));
        backend.unregister(unanswered);
        backend.register(later, Target::of(later).unwrap(), "A test").unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        let mut events = Vec::new();
        while events.is_empty() && Instant::now() < until {
            events.extend(inbox.take());
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(events, [Event::Pressed(later)]);
    }
}
