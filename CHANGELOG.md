# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.6.1] - 2026-12-21

### Changed

- Renamed the Rust crate directory from `src-tauri` to `app`, since the application no longer depends on Tauri.
- Refreshed the README screenshots for the CPUI interface, with server, hub, profile and adapter details redacted.
- Reworked the settings choices into segmented toggle groups, aligned the default account selector with the other rows on wide windows, and removed the config-directory subtitle.
- The auto-save status line only appears while saving or after a change instead of always showing an idle hint.
- Reduced the initial window height cap to 600 px for a more compact default window.
- Added a starting state across the overview, profiles, adapter page, tray menu, tooltip and status while the launch-time client service start is in progress, and applied the resulting overview immediately when it finishes.
- Kept the main window opaque on X11 with a background matching the page, avoiding the white flash before the first frame is painted.
- Quitting from the tray now removes the tray icon immediately instead of leaving it visible while the client shuts down.

### Fixed

- Reopening the hidden window from the tray on X11 now triggers a full repaint after it is mapped again, fixing the blank window.
- Avoided a false prompt to switch SoftEther clients while the service is starting and the live account list is still empty.
- The sidebar app icon now uses the high-resolution bitmap and stays sharp on HiDPI displays.
- The RPM package no longer owns the system polkit directories.
- The release workflow now checks the actual `soft-ether-tray` binary path after installing the RPM.

## [0.6.0] - 2026-12-20

### Added

- Appearance setting with three choices — Follow system (default), Light and Dark — applied immediately and remembered across restarts.

### Changed

- Rebuilt the entire interface on CPUI 0.4, a native Rust immediate-mode UI rendered on the CPU. The Vue 3 front-end, Tauri runtime, WebKitGTK/WebView process, Node toolchain and GPU dependencies are gone; the app is now a single native Rust binary with a much smaller memory footprint.
- Ported every page and workflow to CPUI: overview with live rate sparklines, profiles, diagnostics, SoftEther client selection, virtual adapters, tunnel routes, settings (Chinese/English), dialogs, tray menu, notifications, single-instance handoff and XDG autostart.
- The main window now uses the desktop's native title bar instead of a custom-drawn one.
- Added `Tools/build-packages.sh` to build the release binary and produce the `.deb` and `.rpm` packages directly from Cargo, and updated the release workflow to use it.
- Vendored `cpui-desktop` with the same Deepin tray fix as before: Linux StatusNotifierItem now publishes `IconName` from `TRAY_ICON_NAME` so Deepin panels render the icon.

## [0.5.5] - 2026-12-19

### Changed

- The main window is now created on demand instead of at startup, so launching hidden to the tray (`--hidden`) no longer starts WebKit processes at all (about 385 MB less resident memory while hidden at startup).
- WebKitGTK's DMA-BUF renderer is disabled by default (still overridable with `WEBKIT_DISABLE_DMABUF_RENDERER`), and capabilities the UI never uses (WebGL, media playback, WebRTC, HTML5 database, local storage, offline cache, DNS prefetch) are turned off. The web process drops from roughly 240 MB to 135 MB RSS while the window is open.
- The WebKit web context now uses the `DocumentViewer` cache model (no page/resource cache) and spell checking is disabled, further reducing web-process memory for this single-window local UI.
- glibc's malloc arena count is capped at 2 at startup so the GTK/WebKit/zbus threads do not keep separate retained heaps in the main process.
- After the web view is destroyed while hidden, the leftover WebKit network process is terminated too and freed heap pages are returned to the system.
- The delayed web-view destroy timer now uses one persistent thread instead of spawning a sleeping thread for every hide/show cycle.
- Overview, settings, and other whole-object UI state use shallow references so periodic refreshes do not allocate deep reactive proxies for every nested field.
- Traffic sparkline arrays are only rebuilt when samples change instead of on every one-second clock update, and the elapsed connection clock now lives in its own component so the rest of the overview page no longer re-renders every second.

## [0.5.4] - 2026-12-19

### Changed

- The desktop entry is now installed as `soft-ether-tray.desktop` with a valid `Categories=Network;` entry, matching the package name required by the Spark Store. The package metadata now sets a proper maintainer address, homepage, and section.
- Building from source no longer aborts under npm/yarn; pnpm remains the configured package manager, but the install-time guard was removed.

### Removed

- All remaining in-app updater code and UI, including the hidden startup `check_update` call and update strings, so store packages contain no self-update behavior or network update references at all.
- The bundled Lucide icon license notice is now included under `/usr/share/doc/softether-tray/Lucide-LICENSE.txt`.

### Fixed

- The release workflow now passes `ASSET` into the Spark Store submission step, so failure summaries no longer abort with `ASSET: unbound variable`.

## [0.5.3] - 2026-12-17

### Changed

- The web view is now released about a minute after the window is hidden to the tray: the WebKit web process (roughly 240 MB on this machine) is terminated with `webkit_web_view_terminate_web_process()` and the window itself is destroyed with its web view. Opening the window again recreates it from the window configuration, so the page is loaded from scratch (the dev server in development, the embedded assets in release). Opening it again within that minute just shows the existing window.
- The tokio runtime is now limited to 4 worker threads instead of one per CPU core (21 on a 20-core machine). The blocking pool keeps its default limit; capping that too stalled every IPC call and left the window blank.

### Fixed

- While the window is hidden, the update clock no longer ticks every second and the traffic history is discarded instead of accumulating samples a 10-second poll cannot produce.

## [0.5.2] - 2026-11-12

### Changed

- The in-app updater is now an opt-in build feature (`--features updater`) and is compiled out of the released packages: the Spark Store requires updates to go through the store, so the shipped app no longer checks GitHub or downloads and installs packages itself. The sidebar update arrow only appears in builds with the feature enabled.
- `curl` is no longer a package dependency; it was only used by the updater.

## [0.5.1] - 2026-11-07

### Added

- In-app updates: the version in the sidebar grows an arrow when a newer GitHub release is available. Clicking it downloads and verifies the package; installing can be postponed and done later without downloading again.
- Launching the app again while it is already running (tray or launcher icon) now brings up the existing window instead of starting a second instance.

### Changed

- Status polling resolves the virtual adapter's IPv4 address once per refresh instead of running `ip` three times.
- `curl` is now a package dependency, used for update checks and downloads.

### Fixed

- Connecting or disconnecting from the tray while another action is running no longer races over the same client; the second action reports that an operation is in progress.
- A connection whose tunnel comes up without a usable virtual adapter now warns that subnet routes were not installed instead of reporting success.
- Account names that look like command-line options are rejected before reaching `vpncmd`.
- The no-root route check now distinguishes `DEAD` (route present, tunnel down) from `OK`, matching the privileged helper.
- `Tools/install-sudoers.sh` no longer assumes a hard-coded home directory and accepts the `vpnclient` path as an argument.

## [0.5.0] - 2026-11-05

### Added

- Dedicated "Tunnels & routes" page, moved out of Settings, for the subnet list, tunnel MTU, and DHCP cleanup.
- Start/stop service and rescan actions in the "SoftEther client" page header.
- Shared naming dialog for creating virtual adapters, with a free-name suggestion (`softether`, `softether2`, …); it stays open when creation fails.
- App version in the sidebar, above the quit button.

### Changed

- Settings: startup and client-service options are grouped into labeled rows with switches.
- Closing the window minimizes to tray by default and can be configured to quit instead; quitting from the sidebar now asks for confirmation.
- Subnet chips show a count and require a second click before deleting.
- Settings section intros now expand from a hover info icon instead of occupying space under the title.
- "Start the client service when the app starts" and "Stop the client service when the app exits" default to on, so a fresh install follows the app without extra setup.
- Dropdown popovers now stack above modal dialogs.
- Docs updated for the new "Tunnels & routes" page.

### Fixed

- Closing the window with minimize-on-close disabled now runs shutdown cleanup and exits, instead of leaving the client running.
- Removed the redundant "saved automatically" hints under the language and style pickers.

## [0.4.1] - 2026-11-03

### Added

- RPM bundle for Fedora/openSUSE, built alongside the `.deb`; the release workflow smoke-tests the RPM in a Fedora container before uploading.
- The connections page links to the profiles page when no profile is configured.

### Changed

- Release workflow builds the `.deb` on release, attaches it to the GitHub release, and submits it to the Spark Store in auto mode.

### Fixed

- New-connection placeholders no longer use real profile details (account name and hostname) as examples.

## [0.4.0] - 2026-10-28

### Added

- Virtual NIC management: create, delete, enable, and disable adapters from a dedicated page.
- Client page to browse every SoftEther client directory on disk, switch the active one, and see which profiles live where.
- Connect timeout with human-readable failure explanations (permission prompts, missing DHCP lease, network errors).
- Confirmation dialog for destructive actions.
- `claim-config` action in the privileged helper.

### Changed

- Settings autosave and draft handling improvements.
- Overview and profiles layout polish; i18n and style updates.

### Fixed

- Passwords containing non-ASCII or long passwords are now hashed locally and written to `vpn_client.config`, instead of being silently truncated or stripped by SoftEther's interactive password prompt.

## [0.3.0] - 2026-10-26

### Added

- Unified shutdown cleanup: SIGTERM (shutdown/logout) now performs the same cleanup as quitting from the tray, and cleanup is idempotent.
- Info tips: tab subtitles expand on hover instead of occupying permanent space.

### Changed

- Connection page layout rework: session duration on the disconnect button, cumulative traffic on the title row, and a compact disconnected state.
- Tray menu keeps only "Open window" and the account entries.
- Desktop notifications now use `notify-rust`, since `tauri-plugin-notification` is unusable on Linux.

### Fixed

- Disconnect the current account on app exit; the client service is stopped only if the setting says so and the app started it.
- Missing notifications and leftover `vpnclient` processes after shutdown/logout.

## [0.2.0] - 2026-10-26

### Added

- Bilingual interface (Simplified Chinese and English) with system-locale detection on first launch; tray menu, notifications, and command errors are localized.
- Selectable SoftEther client directory: bundled, auto-detected, or custom.
- UI style selected from the distribution on first install.
- macOS interface style alongside Windows 11 (Fluent) and Deepin 25.
- Dedicated profiles page split from the overview.
- Custom number-input steppers with press-and-hold repeat.
- Settings save on change with a status bar (idle/saving/saved/blocked/error).
- English README and bilingual usage docs.

### Changed

- Settings page split into six card components.
- Account, NIC, and status reads are cached; live rates use sysfs link counters to avoid extra `vpncmd` processes.
- Connection-state re-check TTL relaxed from 3 s to 5 s.

### Fixed

- Left-clicking the tray icon did nothing under DDE/KDE; switched to the `ksni` backend.
- Tray icon missing on Deepin because the backend only emitted `IconPixmap`; vendored `tray-icon` to emit `IconName`.

## [0.1.0] - 2026-10-25

### Added

- Tray-resident SoftEther VPN client GUI for Linux (Tauri + Vue 3).
- Read and manage all existing SoftEther client connection profiles; connect and disconnect.
- Status panel with tunnel IP, server, HUB, MTU, cumulative traffic, and live up/down rate charts.
- Network diagnostics: packet loss and latency checks against any target.
- Subnet route push after a successful connection, with a default-route safety net.
- Desktop notifications on connection changes and optional launch at login.
- Windows 11 (Fluent) and Deepin 25 interface styles.
- Bundled SoftEther client binaries, polkit policy, and privileged network helper.

[Unreleased]: https://github.com/ja-plus/softether-tray/compare/v0.6.1...HEAD
[0.6.1]: https://github.com/ja-plus/softether-tray/compare/v0.6.0...v0.6.1
[0.6.0]: https://github.com/ja-plus/softether-tray/compare/v0.5.5...v0.6.0
[0.5.5]: https://github.com/ja-plus/softether-tray/compare/v0.5.4...v0.5.5
[0.5.4]: https://github.com/ja-plus/softether-tray/compare/v0.5.3...v0.5.4
[0.5.3]: https://github.com/ja-plus/softether-tray/compare/v0.5.2...v0.5.3
[0.5.2]: https://github.com/ja-plus/softether-tray/compare/v0.5.1...v0.5.2
[0.5.1]: https://github.com/ja-plus/softether-tray/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/ja-plus/softether-tray/compare/v0.4.1...v0.5.0
[0.4.1]: https://github.com/ja-plus/softether-tray/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/ja-plus/softether-tray/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/ja-plus/softether-tray/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/ja-plus/softether-tray/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/ja-plus/softether-tray/releases/tag/v0.1.0
