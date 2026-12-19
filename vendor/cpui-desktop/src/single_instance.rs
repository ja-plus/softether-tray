//! One running process per application, and the arguments of the launches it turned away.

mod message;
mod platform;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cpui::Waker;

use crate::Error;
use crate::mailbox::Mailbox;
use platform::{Claim, Sent};

/// How many times a launch tries again when the instance it found is gone by the time it knocks.
const ATTEMPTS: usize = 3;

/// The result of [`SingleInstance::acquire`].
///
/// # Examples
///
/// ```
/// use cpui_desktop::{Acquired, SingleInstance};
///
/// # fn run() -> Result<(), cpui_desktop::Error> {
/// let instance = match SingleInstance::acquire("com.example.reader")? {
///     Acquired::Held(instance) => instance,
///     Acquired::Forwarded => return Ok(()),
/// };
/// # drop(instance);
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
#[must_use = "an instance that is not kept is let go at once"]
pub enum Acquired {
    /// This process is the instance. Keep the [`SingleInstance`] for as long as it runs.
    Held(SingleInstance),
    /// Another instance runs and has this process's working directory and arguments. Exit.
    Forwarded,
}

/// The one running instance of an application, which later launches hand their arguments to.
///
/// Holding it is what makes this process the instance, so keep it for as long as the program
/// runs. Dropping it, or the process ending in any way, lets the next launch take its place.
///
/// # Examples
///
/// ```
/// use cpui::Waker;
/// use cpui_desktop::{Acquired, SingleInstance};
///
/// # let id = format!("com.example.doc.{}", std::process::id());
/// if let Ok(Acquired::Held(instance)) = SingleInstance::acquire(&id) {
///     instance.wake_with(Waker::new(|| {}));
///     assert_eq!(instance.activations().count(), 0);
/// }
/// ```
#[derive(Debug)]
pub struct SingleInstance {
    shared: Arc<Shared>,
    _endpoint: platform::Endpoint,
}

impl SingleInstance {
    /// Makes this process the instance named `id`, or hands this process's arguments, without
    /// the program's own name, to the instance that is. The working directory goes with them.
    ///
    /// `id` names the application, and the same one must be used by every launch of it, so
    /// reverse a domain you own, as `com.example.notes`. Two applications with the same `id`
    /// take each other for the same program. The name is the user's: another user running the
    /// same application is another instance.
    ///
    /// Call it first in `main`, before any window opens, so that a launch that is turned away
    /// leaves no trace.
    ///
    /// # Errors
    ///
    /// [`Error::Unavailable`] when the system gives no place to keep the name, and
    /// [`Error::Unreachable`] when an instance holds it but does not take the arguments within
    /// a few seconds, as one that hangs, or that runs elevated on Windows when this process does
    /// not. An application may run on regardless, losing the guarantee of one instance.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_desktop::{Acquired, SingleInstance};
    ///
    /// # let id = format!("com.example.acquire.{}", std::process::id());
    /// match SingleInstance::acquire(&id) {
    ///     Ok(Acquired::Held(_instance)) => { /* run the application */ }
    ///     Ok(Acquired::Forwarded) => { /* leave */ }
    ///     Err(error) => eprintln!("running without a check for another instance: {error}"),
    /// }
    /// ```
    pub fn acquire(id: &str) -> Result<Acquired, Error> {
        SingleInstance::acquire_with(id, std::env::args_os().skip(1))
    }

    /// As [`SingleInstance::acquire`], handing over `args` in place of this process's own, such
    /// as the part of them that names what to open.
    ///
    /// The launch's activation token, which the desktop gives a program it starts in the
    /// environment variable `XDG_ACTIVATION_TOKEN`, or else `DESKTOP_STARTUP_ID`, goes with
    /// them; see [`Activation::activation_token`].
    ///
    /// # Errors
    ///
    /// As [`SingleInstance::acquire`]; also [`Error::Unavailable`] when `args` are longer than
    /// the 4 MiB the first instance takes.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_desktop::{Acquired, SingleInstance};
    ///
    /// # let id = format!("com.example.args.{}", std::process::id());
    /// let files = std::env::args_os().skip(1).filter(|arg| !arg.to_string_lossy().starts_with('-'));
    /// let acquired = SingleInstance::acquire_with(&id, files);
    /// # drop(acquired);
    /// ```
    pub fn acquire_with<A: Into<OsString>>(
        id: &str,
        args: impl IntoIterator<Item = A>,
    ) -> Result<Acquired, Error> {
        let args: Vec<OsString> = args.into_iter().map(Into::into).collect();
        SingleInstance::acquire_with_token(id, args, launch_token())
    }

    /// As [`SingleInstance::acquire_with`], handing over `token` as the launch's.
    fn acquire_with_token(
        id: &str,
        args: Vec<OsString>,
        token: Option<String>,
    ) -> Result<Acquired, Error> {
        let mut message = None;
        let shared = Arc::new(Shared::default());
        for _ in 0..ATTEMPTS {
            match platform::claim(id, &shared)? {
                Claim::Held(endpoint) => {
                    return Ok(Acquired::Held(SingleInstance {
                        shared,
                        _endpoint: endpoint,
                    }));
                }
                Claim::Taken => {
                    if message.is_none() {
                        let cwd = std::env::current_dir().unwrap_or_default();
                        message = Some(message::encode(token.as_deref(), &cwd, &args)?);
                    }
                    if let Some(message) = &message
                        && platform::forward(id, message)? == Sent::Done
                    {
                        return Ok(Acquired::Forwarded);
                    }
                }
            }
        }
        Err(Error::Unreachable)
    }

    /// Sets the waker that requests a frame whenever a launch hands its arguments over, so that
    /// [`App::update`](cpui::App::update) runs and reads them. Call it from `update` with
    /// [`AppControl::waker`](cpui::AppControl::waker); the first waker is kept, so it may be
    /// called on every run.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_desktop::{Acquired, SingleInstance};
    ///
    /// # let id = format!("com.example.wake.{}", std::process::id());
    /// # cpui::doctest::show(move |ui| {
    /// if let Ok(Acquired::Held(instance)) = SingleInstance::acquire(&id) {
    ///     instance.wake_with(ui.waker());
    /// }
    /// # });
    /// ```
    pub fn wake_with(&self, waker: Waker) {
        self.shared.wake_with(waker);
    }

    /// Takes the launches that handed their arguments over since the last call, oldest first.
    /// Those that came before [`SingleInstance::wake_with`] are here too.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_desktop::{Acquired, SingleInstance};
    ///
    /// # let id = format!("com.example.activations.{}", std::process::id());
    /// if let Ok(Acquired::Held(instance)) = SingleInstance::acquire(&id) {
    ///     for activation in instance.activations() {
    ///         println!("open {:?} from {:?}", activation.args(), activation.cwd());
    ///     }
    /// }
    /// ```
    pub fn activations(&self) -> impl Iterator<Item = Activation> + use<> {
        self.shared.take()
    }
}

/// A later launch's hand-over: what it was started with, and from where, and the token that lets
/// the window it asks for come to the front.
///
/// # Examples
///
/// ```
/// use cpui_desktop::{Acquired, SingleInstance};
///
/// # let id = format!("com.example.activation.{}", std::process::id());
/// if let Ok(Acquired::Held(instance)) = SingleInstance::acquire(&id) {
///     for activation in instance.activations() {
///         let first = activation.args().first().map(|arg| activation.cwd().join(arg));
///         println!("{first:?}");
///     }
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activation {
    args: Vec<OsString>,
    cwd: PathBuf,
    token: Option<String>,
}

impl Activation {
    /// The arguments the launch was started with, without the program's own name. A path among
    /// them is relative to [`Activation::cwd`].
    pub fn args(&self) -> &[OsString] {
        &self.args
    }

    /// The directory the launch was started in.
    pub fn cwd(&self) -> &Path {
        &self.cwd
    }

    /// The token the desktop gave the launch, as the user's own action, to bring this
    /// application's window forward, if it gave one: the launcher's `XDG_ACTIVATION_TOKEN`, or
    /// else `DESKTOP_STARTUP_ID`. Hand it to
    /// [`AppControl::focus_window_with_token`](cpui::AppControl::focus_window_with_token), with
    /// which a Wayland compositor that keeps a window from taking focus on its own raises the
    /// window. It is good for one use, and for a short time.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Window, AppControl};
    /// use cpui_desktop::Activation;
    ///
    /// fn raise(app: &mut AppControl<'_>, activation: &Activation) {
    ///     app.focus_window_with_token(Window::MAIN, activation.activation_token());
    /// }
    /// ```
    pub fn activation_token(&self) -> Option<&str> {
        self.token.as_deref()
    }
}

/// The token the desktop gave this process to start with, if any. A launch that is not the user's
/// own, as one from a script, has none.
fn launch_token() -> Option<String> {
    ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"]
        .into_iter()
        .find_map(|name| std::env::var(name).ok().filter(|token| !token.is_empty()))
}

/// What the door of the instance fills, from its own thread, and the application empties.
pub(crate) type Shared = Mailbox<Activation>;

/// The name of `id` in the system, as `cpui-` and 16 hex digits, whatever `id` holds: the same
/// on every build, short enough for a socket's path. `scope` makes it the user's where the
/// system's namespace is not.
pub(crate) fn name(id: &str, scope: &OsStr) -> String {
    // FNV-1a: fixed by definition, unlike the standard library's hasher.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let scoped = id.as_bytes().iter().chain(b"\0").chain(scope.as_encoded_bytes());
    for byte in scoped {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("cpui-{hash:016x}")
}

#[cfg(all(
    test,
    any(windows, all(unix, not(any(target_os = "android", target_os = "ios"))))
))]
mod tests;
