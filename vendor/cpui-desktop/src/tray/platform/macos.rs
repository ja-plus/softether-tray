//! macOS: an `NSStatusItem` in the menu bar, with an `NSMenu` of the system's own.
//!
//! The menu bar opens the menu on any click, and sends no click of its own while there is one, as
//! the Human Interface Guidelines have it. With no menu, the button of the item sends the click.
//! Clicks and picks reach an object of ours that runs on the main thread, from the event loop the
//! application runs, and queue an event there.
//!
//! Scope: this module. Every `unsafe` block has a `// SAFETY:` comment.
#![allow(unsafe_code)] // Objective-C messaging

use std::ffi::c_void;
use std::sync::Arc;

use cpui::Bitmap;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, Sel};
use objc2::{
    AnyThread, DefinedClass, Encode, Encoding, RefEncode, class, define_class, msg_send, sel,
};

use crate::mailbox::Mailbox;
use crate::tray::menu::Entry;
use crate::{Error, TrayEvent, TrayMenu};

/// `NSVariableStatusItemLength`: as wide as the icon.
const VARIABLE_LENGTH: f64 = -1.0;
/// How high the icon is drawn, in points, which fits the menu bar's 24 with room around it.
const HEIGHT: f64 = 18.0;
/// `NSUTF8StringEncoding`.
const UTF8: usize = 4;
/// `NSControlStateValueOn` and `NSControlStateValueOff`.
const ON: isize = 1;
const OFF: isize = 0;

#[repr(C)]
#[derive(Clone, Copy)]
struct Size {
    width: f64,
    height: f64,
}

// SAFETY: a `CGSize` is two `CGFloat`s, which are `f64` on every 64-bit Apple platform.
unsafe impl Encode for Size {
    const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
}

// SAFETY: as above, for a reference to one.
unsafe impl RefEncode for Size {
    const ENCODING_REF: Encoding = Encoding::Pointer(&<Self as Encode>::ENCODING);
}

struct Ivars {
    inbox: Arc<Mailbox<TrayEvent>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and `Target` does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "CpuiTrayTarget"]
    #[ivars = Ivars]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        /// The button of the item, when it has no menu.
        // SAFETY: the signature of a control's action: the sender is the control.
        #[unsafe(method(clicked:))]
        fn clicked(&self, _sender: &AnyObject) {
            self.ivars().inbox.push(TrayEvent::Clicked);
        }

        /// An item of the menu, which carries its id as its represented object.
        // SAFETY: the signature of a menu item's action: the sender is the item.
        #[unsafe(method(picked:))]
        fn picked(&self, sender: &AnyObject) {
            // SAFETY: a public NSMenuItem method; the result is nil or the NSString we set.
            let id: Option<Retained<AnyObject>> = unsafe { msg_send![sender, representedObject] };
            // SAFETY: the object is an NSString.
            let id = unsafe { rust_string(id.as_deref()) };
            self.ivars().inbox.push(TrayEvent::Menu(id));
        }
    }
);

impl Target {
    fn new(inbox: Arc<Mailbox<TrayEvent>>) -> Retained<Target> {
        let this = Target::alloc().set_ivars(Ivars { inbox });
        // SAFETY: NSObject's designated initializer, on a freshly allocated object.
        unsafe { msg_send![super(this), init] }
    }
}

#[derive(Debug)]
pub(crate) struct Backend {
    item: Retained<AnyObject>,
    button: Retained<AnyObject>,
    /// The item and the menu hold their target weakly, so it is kept here.
    target: Retained<Target>,
}

impl std::fmt::Debug for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Target").finish_non_exhaustive()
    }
}

impl Backend {
    pub(crate) fn new(
        inbox: &Arc<Mailbox<TrayEvent>>,
        _app_id: &str,
        icon: &Bitmap,
    ) -> Result<Backend, Error> {
        // SAFETY: takes no arguments.
        if unsafe { libc::pthread_main_np() } != 1 {
            return Err(Error::Unavailable(
                "the tray icon on macOS is made on the main thread".into(),
            ));
        }
        // SAFETY: public AppKit methods on the main thread; the application exists by now, and the
        // status item is retained here, as the system does not retain it.
        let (item, button) = unsafe {
            let _: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let bar: Option<Retained<AnyObject>> = msg_send![class!(NSStatusBar), systemStatusBar];
            let item: Option<Retained<AnyObject>> = bar
                .as_deref()
                .and_then(|bar| msg_send![bar, statusItemWithLength: VARIABLE_LENGTH]);
            let item =
                item.ok_or_else(|| Error::Unavailable("the menu bar gave no item".into()))?;
            let button: Option<Retained<AnyObject>> = msg_send![&*item, button];
            let button = button
                .ok_or_else(|| Error::Unavailable("the menu bar item has no button".into()))?;
            (item, button)
        };
        let target = Target::new(inbox.clone());
        // SAFETY: public NSControl methods; the target outlives the button's use of it, as the
        // backend holds it, and `clicked:` is a method of its class.
        unsafe {
            let _: () = msg_send![&*button, setTarget: &*target];
            let _: () = msg_send![&*button, setAction: sel!(clicked:)];
        }
        let backend = Backend {
            item,
            button,
            target,
        };
        backend.set_icon(icon);
        Ok(backend)
    }

    pub(crate) fn set_icon(&self, icon: &Bitmap) {
        let image = image(icon);
        // SAFETY: a public NSButton method; the image is nil or an NSImage.
        unsafe {
            let _: () = msg_send![&*self.button, setImage: image.as_deref()];
        }
    }

    pub(crate) fn set_tooltip(&self, tooltip: &str) {
        let tooltip = ns_string(tooltip);
        // SAFETY: a public NSView method; the tooltip is an NSString.
        unsafe {
            let _: () = msg_send![&*self.button, setToolTip: tooltip.as_deref()];
        }
    }

    pub(crate) fn set_menu(&self, menu: &TrayMenu) {
        let menu = (!menu.entries().is_empty()).then(|| self.menu(menu));
        // SAFETY: a public NSStatusItem method; the menu is nil or an NSMenu, which it retains.
        unsafe {
            let _: () = msg_send![&*self.item, setMenu: menu.as_deref()];
        }
    }

    fn menu(&self, menu: &TrayMenu) -> Retained<AnyObject> {
        // SAFETY: public AppKit methods on freshly made objects; the target stays alive, and the
        // selectors are methods of its class.
        unsafe {
            let ns_menu: Allocated<AnyObject> = msg_send![class!(NSMenu), alloc];
            let ns_menu: Retained<AnyObject> = msg_send![ns_menu, init];
            // Disabled items stay as given, not as the system's validation sees them.
            let _: () = msg_send![&*ns_menu, setAutoenablesItems: Bool::NO];
            for entry in menu.entries() {
                let item = match entry {
                    Entry::Separator => msg_send![class!(NSMenuItem), separatorItem],
                    Entry::Item(item) => {
                        let ns_item = self.menu_item(&item.label, Some(sel!(picked:)));
                        let id = ns_string(&item.id);
                        let _: () = msg_send![&*ns_item, setRepresentedObject: id.as_deref()];
                        let _: () = msg_send![&*ns_item, setEnabled: Bool::new(!item.disabled)];
                        let state = if item.checked == Some(true) { ON } else { OFF };
                        let _: () = msg_send![&*ns_item, setState: state];
                        ns_item
                    }
                    Entry::Submenu { label, menu } => {
                        let ns_item = self.menu_item(label, None);
                        let submenu = self.menu(menu);
                        let _: () = msg_send![&*ns_item, setSubmenu: &*submenu];
                        ns_item
                    }
                };
                let _: () = msg_send![&*ns_menu, addItem: &*item];
            }
            ns_menu
        }
    }

    /// # Safety
    ///
    /// On the main thread, with a `picked:` that the target has if there is an action.
    unsafe fn menu_item(&self, title: &str, action: Option<Sel>) -> Retained<AnyObject> {
        let title = ns_string(title);
        let key = ns_string("");
        // SAFETY: guaranteed by the caller; the strings are NSStrings, and the allocated item is
        // initialized at once.
        unsafe {
            let item: Allocated<AnyObject> = msg_send![class!(NSMenuItem), alloc];
            let item: Retained<AnyObject> = msg_send![
                item,
                initWithTitle: title.as_deref(),
                action: action,
                keyEquivalent: key.as_deref()
            ];
            let _: () = msg_send![&*item, setTarget: &*self.target];
            item
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        // SAFETY: public AppKit methods; the item is the one the bar gave. The button and the menu
        // no longer send to the target, which is about to go.
        unsafe {
            let _: () = msg_send![&*self.button, setTarget: None::<&AnyObject>];
            let _: () = msg_send![&*self.item, setMenu: None::<&AnyObject>];
            let bar: Option<Retained<AnyObject>> = msg_send![class!(NSStatusBar), systemStatusBar];
            if let Some(bar) = bar {
                let _: () = msg_send![&*bar, removeStatusItem: &*self.item];
            }
        }
    }
}

/// The icon as an `NSImage` `HEIGHT` points high, in the pixels it has, or nothing for an icon
/// with no pixels.
fn image(icon: &Bitmap) -> Option<Retained<AnyObject>> {
    let (width, height) = icon.size();
    if width == 0 || height == 0 {
        return None;
    }
    let space = ns_string("NSDeviceRGBColorSpace");
    // SAFETY: public AppKit methods on freshly made objects. The representation owns the buffer it
    // makes for `width * 4 * height` bytes, and the pixels are copied into it, premultiplied by
    // alpha as an image of no bitmap format is.
    unsafe {
        let rep: Allocated<AnyObject> = msg_send![class!(NSBitmapImageRep), alloc];
        let rep: Option<Retained<AnyObject>> = msg_send![
            rep,
            initWithBitmapDataPlanes: std::ptr::null_mut::<*mut u8>(),
            pixelsWide: width as isize,
            pixelsHigh: height as isize,
            bitsPerSample: 8_isize,
            samplesPerPixel: 4_isize,
            hasAlpha: Bool::YES,
            isPlanar: Bool::NO,
            colorSpaceName: space.as_deref(),
            bytesPerRow: (width * 4) as isize,
            bitsPerPixel: 32_isize
        ];
        let rep = rep?;
        let data: *mut u8 = msg_send![&*rep, bitmapData];
        if data.is_null() {
            return None;
        }
        let pixels = std::slice::from_raw_parts_mut(data, width as usize * height as usize * 4);
        for (to, from) in
            pixels.as_chunks_mut::<4>().0.iter_mut().zip(icon.rgba().as_chunks::<4>().0)
        {
            let alpha = u16::from(from[3]);
            for channel in 0..3 {
                to[channel] = ((u16::from(from[channel]) * alpha + 127) / 255) as u8;
            }
            to[3] = from[3];
        }
        let size = Size {
            width: HEIGHT * f64::from(width) / f64::from(height),
            height: HEIGHT,
        };
        let _: () = msg_send![&*rep, setSize: size];
        let image: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
        let image: Retained<AnyObject> = msg_send![image, initWithSize: size];
        let _: () = msg_send![&*image, addRepresentation: &*rep];
        let _: () = msg_send![&*image, setTemplate: Bool::new(is_template(icon))];
        Some(image)
    }
}

/// Whether the icon is black and transparent pixels alone, which the menu bar draws in the color
/// it needs, white on a dark bar, as a template image.
fn is_template(icon: &Bitmap) -> bool {
    let mut any = false;
    for pixel in icon.rgba().as_chunks::<4>().0 {
        if pixel[3] != 0 {
            any = true;
            if pixel[..3] != [0, 0, 0] {
                return false;
            }
        }
    }
    any
}

fn ns_string(text: &str) -> Option<Retained<AnyObject>> {
    // SAFETY: the uninitialized `alloc` result is initialized at once; the bytes are valid for the
    // call with the right length; failure returns nil.
    unsafe {
        let string: Allocated<AnyObject> = msg_send![class!(NSString), alloc];
        let bytes = text.as_ptr().cast::<c_void>();
        msg_send![string, initWithBytes: bytes, length: text.len(), encoding: UTF8]
    }
}

/// Copies an `NSString`; nil is empty.
///
/// # Safety
///
/// `string` is nil or an `NSString`.
unsafe fn rust_string(string: Option<&AnyObject>) -> String {
    let Some(string) = string else {
        return String::new();
    };
    // SAFETY: guaranteed by the caller; the data object owns `length` bytes at `bytes`, which are
    // copied while it is alive.
    unsafe {
        let data: Option<Retained<AnyObject>> = msg_send![string, dataUsingEncoding: UTF8];
        let Some(data) = data else {
            return String::new();
        };
        let length: usize = msg_send![&*data, length];
        let bytes: *const c_void = msg_send![&*data, bytes];
        if bytes.is_null() || length == 0 {
            return String::new();
        }
        String::from_utf8_lossy(std::slice::from_raw_parts(bytes.cast::<u8>(), length)).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_black_and_transparent_pixels_make_a_template() {
        let black = [[0, 0, 0, 255], [255, 255, 255, 0]].concat();
        assert!(is_template(&Bitmap::from_rgba(2, 1, black).unwrap()));
        let colored = [[0, 0, 0, 255], [0, 0, 255, 255]].concat();
        assert!(!is_template(&Bitmap::from_rgba(2, 1, colored).unwrap()));
        assert!(!is_template(
            &Bitmap::from_rgba(1, 1, vec![0, 0, 0, 0]).unwrap()
        ));
    }
}
