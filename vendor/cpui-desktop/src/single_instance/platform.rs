//! How an instance is found, on each platform: `claim` makes this process the instance or finds
//! that another is, and `forward` hands that one a message.

#[cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]
mod unix;
#[cfg(any(target_os = "android", target_os = "ios", not(any(unix, windows))))]
mod unsupported;
#[cfg(windows)]
mod windows;

#[cfg(all(test, unix, not(any(target_os = "android", target_os = "ios"))))]
pub(super) use unix::paths;
#[cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]
pub(super) use unix::{Endpoint, claim, forward};
#[cfg(any(target_os = "android", target_os = "ios", not(any(unix, windows))))]
pub(super) use unsupported::{Endpoint, claim, forward};
#[cfg(windows)]
pub(super) use windows::{Endpoint, claim, forward};

/// What `claim` found.
pub(super) enum Claim {
    /// Nothing held the name: this process does now, for as long as the endpoint lives.
    Held(Endpoint),
    /// Another process holds it.
    Taken,
}

/// What `forward` came to.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Sent {
    /// The instance has the message.
    Done,
    /// The instance went away before it could take it: claim the name again.
    Gone,
}
