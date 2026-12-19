//! How the icon is made, on each platform. `Backend::new` puts it there, the setters change it,
//! and what the user does reaches the mailbox as a [`TrayEvent`].
//!
//! [`TrayEvent`]: crate::TrayEvent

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
