//! The `com.canonical.dbusmenu` object: the menu as the panel asks for it, and the picks in it.
//!
//! The panel draws the menu itself, from a layout it fetches in full, and tells which item the
//! user picked. A change of the menu is a new layout under a new revision, which the panel is
//! told of and fetches again.

use std::collections::HashMap;
use std::sync::Arc;

use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedValue, StructureBuilder, Value};
use zbus::{Connection, fdo, interface};

use super::{MENU_PATH, State};
use crate::TrayEvent;
use crate::tray::menu::Entry;
use crate::{TrayItem, TrayMenu};

type Properties = HashMap<String, OwnedValue>;
/// An item as the protocol sends it: its id, its properties, and its children, each a variant of
/// this same structure.
type Layout3 = (i32, Properties, Vec<OwnedValue>);

/// The menu with an id for each node, which is how the panel names what the user picked.
pub(super) struct Layout {
    revision: u32,
    root: Node,
}

struct Node {
    id: i32,
    kind: Kind,
    children: Vec<Node>,
}

enum Kind {
    Root,
    Item(TrayItem),
    Separator,
    Submenu(String),
}

impl Layout {
    pub(super) fn new(menu: &TrayMenu, revision: u32) -> Layout {
        let mut next = 1;
        let children = nodes(menu, &mut next);
        Layout {
            revision,
            root: Node {
                id: 0,
                kind: Kind::Root,
                children,
            },
        }
    }

    pub(super) fn revision(&self) -> u32 {
        self.revision
    }

    fn find(&self, id: i32) -> Option<&Node> {
        fn search(node: &Node, id: i32) -> Option<&Node> {
            if node.id == id {
                return Some(node);
            }
            node.children.iter().find_map(|child| search(child, id))
        }
        search(&self.root, id)
    }
}

fn nodes(menu: &TrayMenu, next: &mut i32) -> Vec<Node> {
    menu.entries()
        .iter()
        .map(|entry| {
            let id = *next;
            *next += 1;
            match entry {
                Entry::Item(item) => Node {
                    id,
                    kind: Kind::Item(item.clone()),
                    children: Vec::new(),
                },
                Entry::Separator => Node {
                    id,
                    kind: Kind::Separator,
                    children: Vec::new(),
                },
                Entry::Submenu { label, menu } => Node {
                    id,
                    kind: Kind::Submenu(label.clone()),
                    children: nodes(menu, next),
                },
            }
        })
        .collect()
}

/// The properties of `node` that are `names`, or all of them with no names.
fn properties(node: &Node, names: &[String]) -> Properties {
    let value = |value: Value<'_>| value.try_to_owned().expect("a value with no file descriptor");
    let mut all = Properties::new();
    match &node.kind {
        Kind::Root => {
            all.insert("children-display".into(), value("submenu".into()));
        }
        Kind::Separator => {
            all.insert("type".into(), value("separator".into()));
        }
        Kind::Submenu(label) => {
            all.insert("label".into(), value(mnemonic_safe(label).into()));
            all.insert("children-display".into(), value("submenu".into()));
        }
        Kind::Item(item) => {
            all.insert("label".into(), value(mnemonic_safe(&item.label).into()));
            all.insert("enabled".into(), value((!item.disabled).into()));
            if let Some(checked) = item.checked {
                all.insert("toggle-type".into(), value("checkmark".into()));
                all.insert("toggle-state".into(), value(i32::from(checked).into()));
            }
        }
    }
    if !names.is_empty() {
        all.retain(|name, _| names.contains(name));
    }
    all
}

/// `label` with each underscore doubled, since a lone one marks the letter after it as a key.
fn mnemonic_safe(label: &str) -> String {
    label.replace('_', "__")
}

/// `node` and what is under it down to `depth` levels, or all with a negative depth.
fn layout(node: &Node, depth: i32, names: &[String]) -> Layout3 {
    let children = if depth == 0 {
        Vec::new()
    } else {
        node.children
            .iter()
            .map(|child| {
                let (id, properties, children) = layout(child, depth - 1, names);
                let structure = StructureBuilder::new()
                    .add_field(id)
                    .add_field(properties)
                    .add_field(children)
                    .build()
                    .expect("a structure of three fields");
                Value::Structure(structure)
                    .try_to_owned()
                    .expect("a value with no file descriptor")
            })
            .collect()
    };
    (node.id, properties(node, names), children)
}

pub(super) struct Menu {
    state: Arc<State>,
}

impl Menu {
    pub(super) fn new(state: Arc<State>) -> Menu {
        Menu { state }
    }

    fn click(&self, id: i32) {
        let event =
            self.state.inner.lock().ok().and_then(|inner| match &inner.menu.find(id)?.kind {
                Kind::Item(item) if !item.disabled => Some(item.id.clone()),
                _ => None,
            });
        if let Some(event) = event {
            self.state.inbox.push(TrayEvent::Menu(event));
        }
    }
}

#[interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    fn get_layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        property_names: Vec<String>,
    ) -> fdo::Result<(u32, Layout3)> {
        let inner = self.state.inner.lock().map_err(|_| fdo::Error::Failed("poisoned".into()))?;
        let parent = inner
            .menu
            .find(parent_id)
            .ok_or_else(|| fdo::Error::InvalidArgs("no such item".into()))?;
        Ok((
            inner.menu.revision,
            layout(parent, recursion_depth, &property_names),
        ))
    }

    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        property_names: Vec<String>,
    ) -> Vec<(i32, Properties)> {
        let Ok(inner) = self.state.inner.lock() else {
            return Vec::new();
        };
        fn collect<'a>(node: &'a Node, ids: &[i32], found: &mut Vec<&'a Node>) {
            if ids.is_empty() || ids.contains(&node.id) {
                found.push(node);
            }
            for child in &node.children {
                collect(child, ids, found);
            }
        }
        let mut found = Vec::new();
        collect(&inner.menu.root, &ids, &mut found);
        found
            .into_iter()
            .map(|node| (node.id, properties(node, &property_names)))
            .collect()
    }

    fn get_property(&self, id: i32, name: String) -> fdo::Result<OwnedValue> {
        let inner = self.state.inner.lock().map_err(|_| fdo::Error::Failed("poisoned".into()))?;
        let node = inner
            .menu
            .find(id)
            .ok_or_else(|| fdo::Error::InvalidArgs("no such item".into()))?;
        properties(node, std::slice::from_ref(&name))
            .remove(&name)
            .ok_or_else(|| fdo::Error::InvalidArgs("no such property".into()))
    }

    fn event(&self, id: i32, event_id: &str, _data: Value<'_>, _timestamp: u32) {
        if event_id == "clicked" {
            self.click(id);
        }
    }

    fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
        for (id, event_id, _, _) in events {
            if event_id == "clicked" {
                self.click(id);
            }
        }
        Vec::new()
    }

    /// Always answers that nothing changed: the layout holds the whole menu.
    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }

    #[zbus(signal)]
    async fn layout_updated(
        emitter: &SignalEmitter<'_>,
        revision: u32,
        parent: i32,
    ) -> zbus::Result<()>;
}

pub(super) async fn layout_changed(connection: &Connection, revision: u32) -> zbus::Result<()> {
    let menu = connection.object_server().interface::<_, Menu>(MENU_PATH).await?;
    Menu::layout_updated(menu.signal_emitter(), revision, 0).await
}
