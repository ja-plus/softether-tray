//! Windows: an icon in the notification area, by `Shell_NotifyIconW` with the version 4 messages,
//! which also tell of a choice made with the keyboard.
//!
//! The area sends its messages to a window, so the icon has a hidden one, on a thread of its own
//! with the message loop that reads them: the application's loop is not the one to ask, and a
//! menu that is open does not hold it up. That window is a plain one, not a message-only window,
//! since only a plain window is told that the taskbar was made again, as when Explorer restarts,
//! which loses the icon and has it added again.
//!
//! Scope: this module. Every `unsafe` block has a `// SAFETY:` comment.
#![allow(unsafe_code)] // Win32 calls

use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Once};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use cpui::Bitmap;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, HGDIOBJ, RGBQUAD,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::StationsAndDesktops::{
    GetProcessWindowStation, GetUserObjectInformationW, UOI_FLAGS, USEROBJECTFLAGS,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CW_USEDEFAULT, ChangeWindowMessageFilterEx, CreateIconIndirect, CreatePopupMenu,
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW,
    EndMenu, FindWindowW, GWLP_USERDATA, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, HICON,
    HMENU, ICONINFO, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG, MSGFLT_ALLOW,
    PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON,
    SetForegroundWindow, SetWindowLongPtrW, TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenuEx, TranslateMessage, WM_APP, WM_CONTEXTMENU, WM_DESTROY, WM_NCCREATE, WM_NULL,
    WNDCLASSW, WS_EX_TOOLWINDOW, WS_OVERLAPPED,
};
use windows::core::{PCWSTR, w};

use crate::mailbox::Mailbox;
use crate::tray::image;
use crate::tray::menu::Entry;
use crate::{Error, TrayEvent, TrayMenu};

/// `NIN_KEYSELECT`: the icon was chosen with the keyboard, which is `NIN_SELECT` with `NINF_KEY`.
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
/// `WSF_VISIBLE`: the window station of the process is the one the user sees.
const WSF_VISIBLE: u32 = 1;
/// The message the area sends the window, whose low word is what the user did.
const NOTIFY: u32 = WM_APP;
/// The message that carries a `Box<Command>` to the window.
const COMMAND: u32 = WM_APP + 1;
/// The window of the taskbar, which there is none of until Explorer has made it.
const TASKBAR: PCWSTR = w!("Shell_TrayWnd");
const CLASS: PCWSTR = w!("CpuiTrayWindow");
/// A tip holds 128 UTF-16 units, the last of them the terminator.
const TIP_LEN: usize = 128;
/// How long a caller waits for the thread to make the icon.
const WAIT: Duration = Duration::from_secs(10);

/// What the window is asked to do, by a message that carries a pointer to it.
enum Command {
    Icon(Bitmap),
    Tooltip(String),
    Menu(TrayMenu),
    Stop,
}

/// What the window keeps, behind its `GWLP_USERDATA`.
struct Window {
    inbox: Arc<Mailbox<TrayEvent>>,
    /// The message that the taskbar was made again.
    taskbar_created: u32,
    /// The icon as given, to be made again at the size of a new taskbar.
    source: Bitmap,
    icon: HICON,
    tip: String,
    menu: Option<Popup>,
    added: bool,
    /// Whether the menu is open, which runs a loop of its own that hands this window the messages
    /// that are not its.
    open: bool,
    /// What was asked while the menu was open, done once it is closed.
    waiting: Vec<Command>,
}

/// A menu made for `TrackPopupMenuEx`, and what each of its commands is.
struct Popup {
    handle: HMENU,
    ids: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct Backend {
    window: isize,
    thread: Option<JoinHandle<()>>,
}

impl Backend {
    pub(crate) fn new(
        inbox: &Arc<Mailbox<TrayEvent>>,
        _app_id: &str,
        icon: &Bitmap,
    ) -> Result<Backend, Error> {
        if !interactive() {
            return Err(Error::Unavailable(
                "the process has no interactive desktop, so no notification area".into(),
            ));
        }
        let (ready, made) = mpsc::channel();
        let (inbox, icon) = (inbox.clone(), icon.clone());
        let thread = thread::Builder::new()
            .name("cpui-tray".into())
            .spawn(move || run(inbox, &icon, &ready))
            .map_err(unavailable)?;
        match made.recv_timeout(WAIT) {
            Ok(Ok(window)) => Ok(Backend {
                window,
                thread: Some(thread),
            }),
            Ok(Err(error)) => {
                let _ = thread.join();
                Err(error)
            }
            Err(error) => Err(unavailable(error)),
        }
    }

    pub(crate) fn set_icon(&self, icon: &Bitmap) {
        self.send(Command::Icon(icon.clone()));
    }

    pub(crate) fn set_tooltip(&self, tooltip: &str) {
        self.send(Command::Tooltip(tooltip.to_owned()));
    }

    pub(crate) fn set_menu(&self, menu: &TrayMenu) {
        self.send(Command::Menu(menu.clone()));
    }

    fn send(&self, command: Command) {
        let command = Box::into_raw(Box::new(command));
        // SAFETY: posts a message carrying `command`, which the window takes back with
        // `Box::from_raw`; if the post fails, nobody has it and it is taken back here.
        let posted = unsafe {
            PostMessageW(
                Some(HWND(self.window as *mut _)),
                COMMAND,
                WPARAM(0),
                LPARAM(command as isize),
            )
        };
        if posted.is_err() {
            // SAFETY: the message did not go, so `command` is still ours.
            drop(unsafe { Box::from_raw(command) });
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.send(Command::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Makes the window and the icon, tells `ready` how that went, and reads the window's messages
/// until it is told to stop.
fn run(inbox: Arc<Mailbox<TrayEvent>>, icon: &Bitmap, ready: &Sender<Result<isize, Error>>) {
    let window = match create(inbox, icon) {
        Ok(window) => window,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    let _ = ready.send(Ok(window.0 as isize));
    let mut message = MSG::default();
    // SAFETY: `message` is a live `MSG`; the call is 0 on `WM_QUIT` and -1 on failure.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        // SAFETY: a message that `GetMessageW` filled in.
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

fn create(inbox: Arc<Mailbox<TrayEvent>>, icon: &Bitmap) -> Result<HWND, Error> {
    static CLASS_MADE: Once = Once::new();
    // SAFETY: a null name asks for the module of this process.
    let instance = unsafe { GetModuleHandleW(None) }.map_err(unavailable)?;
    CLASS_MADE.call_once(|| {
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance.into(),
            lpszClassName: CLASS,
            ..WNDCLASSW::default()
        };
        // SAFETY: `class` is a live `WNDCLASSW` whose name lives for the program.
        unsafe { RegisterClassW(&class) };
    });
    let window = Box::new(Window {
        inbox,
        // SAFETY: a static, null-terminated name.
        taskbar_created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
        source: icon.clone(),
        icon: make_icon(icon),
        tip: String::new(),
        menu: None,
        added: false,
        open: false,
        waiting: Vec::new(),
    });
    let pointer = Box::into_raw(window);
    // SAFETY: the class is ours, and the pointer reaches `procedure` as the creation parameter,
    // which keeps it in the window's user data until the window is destroyed. A plain window, not
    // a message-only one, which would not hear that the taskbar was made again.
    let handle = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CLASS,
            w!(""),
            WS_OVERLAPPED,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            Some(pointer.cast()),
        )
    };
    let hwnd = match handle {
        Ok(hwnd) => hwnd,
        Err(error) => {
            // SAFETY: the window was not made, so nothing else has the pointer.
            drop(unsafe { Box::from_raw(pointer) });
            return Err(unavailable(error));
        }
    };
    // A process that runs elevated is told of the taskbar only if it lets that message through.
    // SAFETY: the window is ours, and the message is one the system registered.
    unsafe {
        let _ = ChangeWindowMessageFilterEx(hwnd, (*pointer).taskbar_created, MSGFLT_ALLOW, None);
    }
    // SAFETY: the window is ours, and its data is the box made above.
    let window = unsafe { &mut *pointer };
    if let Err(error) = add(hwnd, window) {
        // SAFETY: the window is ours; destroying it frees its data.
        let _ = unsafe { DestroyWindow(hwnd) };
        return Err(error);
    }
    Ok(hwnd)
}

/// Puts the icon in the area. With no taskbar yet, as when Explorer has not started, that is left
/// to the message that it was made, and it is no failure.
fn add(hwnd: HWND, window: &mut Window) -> Result<(), Error> {
    let mut data = notify_data(hwnd, window);
    // SAFETY: `data` is a live `NOTIFYICONDATAW` of this window.
    if unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool() {
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        // SAFETY: as above.
        let _ = unsafe { Shell_NotifyIconW(NIM_SETVERSION, &data) };
        window.added = true;
        return Ok(());
    }
    // SAFETY: a static, null-terminated class name.
    let taskbar = unsafe { FindWindowW(TASKBAR, PCWSTR::null()) };
    if taskbar.is_ok() {
        Err(Error::Unavailable(
            "the notification area refused the icon".into(),
        ))
    } else {
        Ok(())
    }
}

fn notify_data(hwnd: HWND, window: &Window) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
        uCallbackMessage: NOTIFY,
        hIcon: window.icon,
        ..NOTIFYICONDATAW::default()
    };
    for (to, unit) in data.szTip.iter_mut().zip(window.tip.encode_utf16().take(TIP_LEN - 1)) {
        *to = unit;
    }
    data
}

/// What the window does with its messages.
extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_NCCREATE {
        // SAFETY: the creation parameter of this window is the pointer `create` passed.
        unsafe {
            let create = lparam.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*create).lpCreateParams as isize);
        }
    }
    // SAFETY: the user data is the box `create` made, or 0 before the first message, which a
    // null pointer stands for; the box is freed in `WM_DESTROY`, after which no message comes.
    let window = unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Window).as_mut() };
    let Some(window) = window else {
        // SAFETY: the default handling of a message of this window.
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    };
    match message {
        NOTIFY => notified(hwnd, window, wparam, lparam),
        COMMAND => {
            // SAFETY: the pointer is the `Box` that `send` made and posted, taken once.
            let command = *unsafe { Box::from_raw(lparam.0 as *mut Command) };
            if window.open {
                // The open menu is the one in use, and a closed window cannot be waited on.
                if matches!(command, Command::Stop) {
                    // SAFETY: closes the menu that this thread has open.
                    let _ = unsafe { EndMenu() };
                }
                window.waiting.push(command);
            } else {
                command_received(hwnd, window, command);
            }
        }
        WM_DESTROY => {
            let data = notify_data(hwnd, window);
            // SAFETY: the icon is this window's, and nothing uses the handles after this.
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &data);
                let _ = DestroyIcon(window.icon);
                if let Some(menu) = window.menu.take() {
                    let _ = DestroyMenu(menu.handle);
                }
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(std::ptr::from_mut(window)));
                PostQuitMessage(0);
            }
        }
        _ if message == window.taskbar_created => {
            // The taskbar was made again, and has none of the icons: add it again, with the size
            // the new taskbar asks for.
            window.added = false;
            // SAFETY: the old icon is this window's, and is replaced at once.
            unsafe {
                let _ = DestroyIcon(window.icon);
            }
            window.icon = make_icon(&window.source);
            let _ = add(hwnd, window);
        }
        _ => {
            // SAFETY: the default handling of a message of this window.
            return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
        }
    }
    LRESULT(0)
}

fn notified(hwnd: HWND, window: &mut Window, wparam: WPARAM, lparam: LPARAM) {
    let event = (lparam.0 & 0xffff) as u32;
    if event == NIN_SELECT || event == NIN_KEYSELECT {
        window.inbox.push(TrayEvent::Clicked);
    } else if event == WM_CONTEXTMENU {
        // The point of the icon is in the word of `wparam`, as signed 16-bit numbers.
        let x = i32::from((wparam.0 & 0xffff) as u16 as i16);
        let y = i32::from(((wparam.0 >> 16) & 0xffff) as u16 as i16);
        if window.open {
            return;
        }
        if let Some(menu) = window.menu.take() {
            window.open = true;
            // SAFETY: the menu is this window's, and taken out of it, so that nothing but this
            // call has it while it is open. The window must be in front for the menu to close when
            // the user clicks elsewhere, and a message after it makes the next menu open and stay
            // open.
            let picked = unsafe {
                let _ = SetForegroundWindow(hwnd);
                let picked = TrackPopupMenuEx(
                    menu.handle,
                    (TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD).0,
                    x,
                    y,
                    hwnd,
                    None,
                );
                let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
                picked
            };
            let id = usize::try_from(picked.0).ok().and_then(|n| menu.ids.get(n.checked_sub(1)?));
            if let Some(id) = id {
                window.inbox.push(TrayEvent::Menu(id.clone()));
            }
            window.open = false;
            // A menu asked for while this one was open is the one to keep.
            let waiting = std::mem::take(&mut window.waiting);
            if waiting.iter().any(|command| matches!(command, Command::Menu(_))) {
                // SAFETY: the menu is this window's, and is closed.
                let _ = unsafe { DestroyMenu(menu.handle) };
            } else {
                window.menu = Some(menu);
            }
            for command in waiting {
                command_received(hwnd, window, command);
            }
        }
    }
}

fn command_received(hwnd: HWND, window: &mut Window, command: Command) {
    match command {
        Command::Icon(icon) => {
            // SAFETY: the old icon is this window's, and is replaced before it is drawn again.
            unsafe {
                let _ = DestroyIcon(window.icon);
            }
            window.icon = make_icon(&icon);
            window.source = icon;
            modify(hwnd, window);
        }
        Command::Tooltip(tip) => {
            window.tip = tip;
            modify(hwnd, window);
        }
        Command::Menu(menu) => {
            if let Some(old) = window.menu.take() {
                // SAFETY: the menu is this window's, and is not open: while one is open, the
                // commands wait, and the open menu is not in `window.menu`.
                unsafe {
                    let _ = DestroyMenu(old.handle);
                }
            }
            window.menu = popup(&menu);
        }
        Command::Stop => {
            // SAFETY: the window is ours; `WM_DESTROY` takes the icon off and frees the data.
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

fn modify(hwnd: HWND, window: &Window) {
    if window.added {
        let data = notify_data(hwnd, window);
        // SAFETY: `data` is a live `NOTIFYICONDATAW` of this window.
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
    }
}

/// The menu as a Win32 popup menu, whose commands are numbered from 1 in the order of `ids`. A
/// menu with nothing in it has no popup.
fn popup(menu: &TrayMenu) -> Option<Popup> {
    fn fill(menu: &TrayMenu, handle: HMENU, ids: &mut Vec<String>) {
        for entry in menu.entries() {
            // SAFETY: `handle` is a menu made here; the text is null-terminated and copied.
            unsafe {
                match entry {
                    Entry::Separator => {
                        let _ = AppendMenuW(handle, MF_SEPARATOR, 0, PCWSTR::null());
                    }
                    Entry::Item(item) => {
                        ids.push(item.id.clone());
                        let mut flags = MF_STRING;
                        if item.disabled {
                            flags |= MF_GRAYED;
                        }
                        if item.checked == Some(true) {
                            flags |= MF_CHECKED;
                        }
                        let text = wide(&item.label);
                        let _ = AppendMenuW(handle, flags, ids.len(), PCWSTR(text.as_ptr()));
                    }
                    Entry::Submenu { label, menu } => {
                        if let Ok(sub) = CreatePopupMenu() {
                            fill(menu, sub, ids);
                            let text = wide(label);
                            let _ = AppendMenuW(
                                handle,
                                MF_POPUP | MF_STRING,
                                sub.0 as usize,
                                PCWSTR(text.as_ptr()),
                            );
                        }
                    }
                }
            }
        }
    }
    if menu.entries().is_empty() {
        return None;
    }
    // SAFETY: makes a menu, which `Popup` owns, with its submenus, until it is destroyed.
    let handle = unsafe { CreatePopupMenu() }.ok()?;
    let mut ids = Vec::new();
    fill(menu, handle, &mut ids);
    Some(Popup { handle, ids })
}

/// `text` as a null-terminated UTF-16 label, in which `&` would mark a key, so it is doubled.
fn wide(text: &str) -> Vec<u16> {
    text.replace('&', "&&").encode_utf16().chain(Some(0)).collect()
}

/// The icon at the size the notification area draws, as a `HICON`.
fn make_icon(icon: &Bitmap) -> HICON {
    // SAFETY: takes a constant.
    let size = u32::try_from(unsafe { GetSystemMetrics(SM_CXSMICON) }).unwrap_or(16).max(16);
    let rgba = image::scaled(icon, size);
    let header = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: size as i32,
        // Negative: the rows run from the top.
        biHeight: -(size as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..BITMAPINFOHEADER::default()
    };
    let info = BITMAPINFO {
        bmiHeader: header,
        bmiColors: [RGBQUAD::default()],
    };
    // SAFETY: the section holds `size` × `size` 32-bit pixels, the length of `rgba`, which are
    // copied into it as BGRA, the layout of a 32-bit DIB. The bitmaps are deleted once the icon
    // has its own copies.
    unsafe {
        let mut bits = std::ptr::null_mut();
        let Ok(color) = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
            return HICON::default();
        };
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(color.0));
            return HICON::default();
        }
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<u8>(), rgba.len());
        for (to, from) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(rgba.as_chunks::<4>().0) {
            to.copy_from_slice(&[from[2], from[1], from[0], from[3]]);
        }
        // Unused with an alpha channel, but required.
        let mask = CreateBitmap(size as i32, size as i32, 1, 1, None);
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteObject(HGDIOBJ(color.0));
        let _ = DeleteObject(HGDIOBJ(mask.0));
        icon
    }
}

/// Whether the process runs on a desktop the user sees, not in a service or a remote shell, which
/// the notification area does not reach.
fn interactive() -> bool {
    let mut flags = USEROBJECTFLAGS::default();
    // SAFETY: the station is the process's own, and `flags` is a live `USEROBJECTFLAGS` of the size
    // given, which the call fills in.
    unsafe {
        let Ok(station) = GetProcessWindowStation() else {
            return false;
        };
        GetUserObjectInformationW(
            HANDLE(station.0),
            UOI_FLAGS,
            Some(std::ptr::from_mut(&mut flags).cast()),
            std::mem::size_of::<USEROBJECTFLAGS>() as u32,
            None,
        )
        .is_ok()
            && flags.dwFlags & WSF_VISIBLE != 0
    }
}

fn unavailable(error: impl std::fmt::Display) -> Error {
    Error::Unavailable(error.to_string())
}
