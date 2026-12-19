//! The menu of a tray icon: what the application describes, and each platform draws.

use std::fmt::Display;

/// A menu of a tray icon, which the system draws and the user opens from the icon.
///
/// A menu is a description: change what it shows by giving [`Tray::set_menu`] a new one. Nothing
/// is toggled by the click, so an item that shows a state is given the new state in the next
/// menu.
///
/// [`Tray::set_menu`]: crate::Tray::set_menu
///
/// # Examples
///
/// ```
/// use cpui_desktop::{TrayItem, TrayMenu};
///
/// let menu = TrayMenu::new()
///     .item(TrayItem::new("open", "Open Notes"))
///     .item(TrayItem::new("login", "Open at login").checked(true))
///     .separator()
///     .submenu("Recent", TrayMenu::new().item(TrayItem::new("a", "a.txt")))
///     .item(TrayItem::new("quit", "Quit"));
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrayMenu {
    entries: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Entry {
    Item(TrayItem),
    Separator,
    Submenu { label: String, menu: TrayMenu },
}

impl TrayMenu {
    /// Makes a menu with nothing in it.
    #[must_use]
    pub fn new() -> TrayMenu {
        TrayMenu::default()
    }

    /// Adds an item.
    #[must_use]
    pub fn item(mut self, item: TrayItem) -> TrayMenu {
        self.entries.push(Entry::Item(item));
        self
    }

    /// Adds a line between the items before it and the items after it.
    #[must_use]
    pub fn separator(mut self) -> TrayMenu {
        self.entries.push(Entry::Separator);
        self
    }

    /// Adds an item that opens `menu` beside it.
    #[must_use]
    pub fn submenu(mut self, label: impl Display, menu: TrayMenu) -> TrayMenu {
        self.entries.push(Entry::Submenu {
            label: label.to_string(),
            menu,
        });
        self
    }

    pub(crate) fn entries(&self) -> &[Entry] {
        &self.entries
    }
}

/// An item of a [`TrayMenu`]: a line the user picks, which comes back as
/// [`TrayEvent::Menu`](crate::TrayEvent::Menu) with its id.
///
/// # Examples
///
/// ```
/// use cpui_desktop::TrayItem;
///
/// let sync = TrayItem::new("sync", "Sync now").disabled(true);
/// let login = TrayItem::new("login", "Open at login").checked(true);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayItem {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) checked: Option<bool>,
    pub(crate) disabled: bool,
}

impl TrayItem {
    /// Makes an item that shows `label`, and is named `id` in the event of a pick.
    #[must_use]
    pub fn new(id: impl Display, label: impl Display) -> TrayItem {
        TrayItem {
            id: id.to_string(),
            label: label.to_string(),
            checked: None,
            disabled: false,
        }
    }

    /// Makes it an item with a check mark, shown when `checked`.
    #[must_use]
    pub fn checked(mut self, checked: bool) -> TrayItem {
        self.checked = Some(checked);
        self
    }

    /// Shows it grayed out, so that it cannot be picked, when `disabled`.
    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> TrayItem {
        self.disabled = disabled;
        self
    }
}
