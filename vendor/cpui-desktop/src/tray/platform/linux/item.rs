//! The `StatusNotifierItem` object: the icon, its tooltip, and the clicks on it.

use std::sync::Arc;

use zbus::object_server::SignalEmitter;
use zbus::zvariant::ObjectPath;
use zbus::{Connection, interface};

use super::{ITEM_PATH, MENU_PATH, State};
use crate::TrayEvent;

type Pixmaps = Vec<(i32, i32, Vec<u8>)>;

pub(super) struct Item {
    state: Arc<State>,
}

impl Item {
    pub(super) fn new(state: Arc<State>) -> Item {
        Item { state }
    }

    fn pixmaps(&self) -> Pixmaps {
        self.state.inner.lock().map(|inner| inner.pixmaps.clone()).unwrap_or_default()
    }

    fn tooltip(&self) -> String {
        self.state.inner.lock().map(|inner| inner.tooltip.clone()).unwrap_or_default()
    }
}

#[interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> String {
        self.state.app_id.clone()
    }

    #[zbus(property)]
    fn title(&self) -> String {
        self.state.app_id.clone()
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property)]
    fn window_id(&self) -> u32 {
        0
    }

    /// Empty, so that a panel draws the pixmap and not an icon of the theme by the same name.
    /// A panel such as Deepin's does not fall back to the pixmap when this is empty and hides
    /// the icon instead; `TRAY_ICON_NAME` names an installed theme icon to use there as well.
    #[zbus(property)]
    fn icon_name(&self) -> String {
        std::env::var("TRAY_ICON_NAME").unwrap_or_default()
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Pixmaps {
        self.pixmaps()
    }

    #[zbus(property)]
    fn overlay_icon_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn overlay_icon_pixmap(&self) -> Pixmaps {
        Pixmaps::new()
    }

    #[zbus(property)]
    fn attention_icon_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn attention_icon_pixmap(&self) -> Pixmaps {
        Pixmaps::new()
    }

    #[zbus(property)]
    fn attention_movie_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn tool_tip(&self) -> (String, Pixmaps, String, String) {
        (String::new(), Pixmaps::new(), self.tooltip(), String::new())
    }

    /// False, so that a panel that activates on a click does, and one that opens the menu on it
    /// opens it.
    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'static> {
        ObjectPath::from_static_str_unchecked(MENU_PATH)
    }

    fn activate(&self, _x: i32, _y: i32) {
        self.state.inbox.push(TrayEvent::Clicked);
    }

    /// A panel that has the menu draws it itself, so there is nothing to do with these.
    fn context_menu(&self, _x: i32, _y: i32) {}

    fn secondary_activate(&self, _x: i32, _y: i32) {}

    fn scroll(&self, _delta: i32, _orientation: &str) {}

    #[zbus(signal)]
    async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

pub(super) async fn icon_changed(connection: &Connection) -> zbus::Result<()> {
    let item = connection.object_server().interface::<_, Item>(ITEM_PATH).await?;
    Item::new_icon(item.signal_emitter()).await
}

pub(super) async fn tooltip_changed(connection: &Connection) -> zbus::Result<()> {
    let item = connection.object_server().interface::<_, Item>(ITEM_PATH).await?;
    Item::new_tool_tip(item.signal_emitter()).await
}
