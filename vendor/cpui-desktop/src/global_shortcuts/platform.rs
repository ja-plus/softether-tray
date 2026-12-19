//! How a shortcut is registered, on each platform. `Backend::new` connects, `register` and
//! `unregister` change what is registered, and a press reaches the mailbox as an [`Event`].
//!
//! [`Event`]: crate::Event

#[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(
    target_os = "macos",
    windows,
    all(unix, not(any(target_vendor = "apple", target_os = "android")))
)))]
mod unsupported;
#[cfg(windows)]
mod windows;

#[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
pub(super) use linux::Backend;
#[cfg(target_os = "macos")]
pub(super) use macos::Backend;
#[cfg(not(any(
    target_os = "macos",
    windows,
    all(unix, not(any(target_vendor = "apple", target_os = "android")))
)))]
pub(super) use unsupported::Backend;
#[cfg(windows)]
pub(super) use windows::Backend;
