//! macOS, Linux and BSD: a lock on a file says which process is the instance, and a Unix socket
//! beside it takes what later launches hand over.
//!
//! The system drops the lock when the process ends, however it ends, so a crash leaves nothing
//! that stops the next launch. The files live in a directory only the user can enter.
//!
//! Scope: this module. Every `unsafe` block has a `// SAFETY:` comment.
#![allow(unsafe_code)] // The user's id

use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::{Claim, Sent};
use crate::Error;
use crate::single_instance::message::{self, ACK, HEADER};
use crate::single_instance::{Shared, name};

/// How long either side waits on the other, and how long a launch waits for an instance that
/// holds the lock but has not yet opened its socket.
const WAIT: Duration = Duration::from_secs(2);

/// What this process keeps while it is the instance.
#[derive(Debug)]
pub(crate) struct Endpoint {
    socket: PathBuf,
    closing: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// Held until the endpoint is dropped, after the socket is gone.
    _lock: File,
}

pub(crate) fn claim(id: &str, shared: &Arc<Shared>) -> Result<Claim, Error> {
    let (lock, socket) = paths(id).map_err(unavailable)?;
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .mode(0o600)
        .open(&lock)
        .map_err(unavailable)?;
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(Claim::Taken),
        Err(TryLockError::Error(error)) => return Err(unavailable(error)),
    }
    // Only the instance gets here, so a socket left by one that crashed is nobody's.
    let _ = fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).map_err(unavailable)?;
    let closing = Arc::new(AtomicBool::new(false));
    let thread = {
        let (shared, closing) = (shared.clone(), closing.clone());
        thread::Builder::new()
            .name("cpui-single-instance".into())
            .spawn(move || serve(&listener, &shared, &closing))
            .map_err(unavailable)?
    };
    Ok(Claim::Held(Endpoint {
        socket,
        closing,
        thread: Some(thread),
        _lock: file,
    }))
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::Release);
        // The thread waits in `accept`: a connection wakes it, to see that it is to stop.
        let _ = UnixStream::connect(&self.socket);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let _ = fs::remove_file(&self.socket);
    }
}

/// Takes what launches hand over until the endpoint closes.
fn serve(listener: &UnixListener, shared: &Shared, closing: &AtomicBool) {
    for stream in listener.incoming() {
        if closing.load(Ordering::Acquire) {
            return;
        }
        match stream {
            Ok(stream) => receive(stream, shared),
            // Out of descriptors or memory: wait for some to come back.
            Err(_) => thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// Reads one message from `stream`, queues it and answers. Anything else is let go.
fn receive(mut stream: UnixStream, shared: &Shared) {
    let _ = stream.set_read_timeout(Some(WAIT));
    let _ = stream.set_write_timeout(Some(WAIT));
    let mut header = [0; HEADER];
    let Ok(()) = stream.read_exact(&mut header) else {
        return;
    };
    let Some(len) = message::body_len(&header) else {
        return;
    };
    let mut body = vec![0; len];
    let Ok(()) = stream.read_exact(&mut body) else {
        return;
    };
    if let Some(activation) = message::decode(&body) {
        shared.push(activation);
        let _ = stream.write_all(&[ACK]);
    }
}

pub(crate) fn forward(id: &str, message: &[u8]) -> Result<Sent, Error> {
    let (_, socket) = paths(id).map_err(unavailable)?;
    let deadline = Instant::now() + WAIT;
    let mut stream = loop {
        match UnixStream::connect(&socket) {
            Ok(stream) => break stream,
            // The instance may hold the lock and not yet have bound the socket; if it never
            // does, it is gone.
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) =>
            {
                if Instant::now() >= deadline {
                    return Ok(Sent::Gone);
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(error) => return Err(unavailable(error)),
        }
    };
    stream.set_read_timeout(Some(WAIT)).map_err(unavailable)?;
    stream.set_write_timeout(Some(WAIT)).map_err(unavailable)?;
    let mut answer = [0];
    let sent = stream.write_all(message).and_then(|()| stream.read_exact(&mut answer));
    match sent {
        Ok(()) if answer[0] == ACK => Ok(Sent::Done),
        _ => Err(Error::Unreachable),
    }
}

/// The lock file and the socket of `id`.
pub(crate) fn paths(id: &str) -> io::Result<(PathBuf, PathBuf)> {
    // The directory is the user's, so the name need not be.
    let name = name(id, "".as_ref());
    let dir = directory()?;
    Ok((
        dir.join(format!("{name}.lock")),
        dir.join(format!("{name}.sock")),
    ))
}

/// A directory only the user can enter: the one the system makes for them, or one made here.
fn directory() -> io::Result<PathBuf> {
    // Linux: `/run/user/<id>`, if it is the user's alone, as the specification requires. macOS
    // has none, but its temporary directory is the user's.
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    if let Some(dir) = runtime.filter(|dir| dir.is_absolute() && is_private(dir)) {
        return Ok(dir);
    }
    let path = std::env::temp_dir().join(format!("cpui-{}", user()));
    match DirBuilder::new().mode(0o700).create(&path) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
        _ => {}
    }
    if !is_private(&path) {
        let reason = format!("{} is not private to the user", path.display());
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, reason));
    }
    Ok(path)
}

/// Whether `path` is a directory of the user's that no one else can enter. A link is not one:
/// that planted in a shared directory could lead anywhere.
fn is_private(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    meta.is_dir() && meta.uid() == user() && meta.mode() & 0o077 == 0
}

fn user() -> u32 {
    // SAFETY: `geteuid` takes no arguments, cannot fail, and touches no memory.
    unsafe { libc::geteuid() }
}

fn unavailable(error: io::Error) -> Error {
    Error::Unavailable(error.to_string())
}
