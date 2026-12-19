//! Where there is no way to register a shortcut that works in other applications.

use std::sync::Arc;

use cpui::Shortcut;

use super::super::Target;
use crate::mailbox::Mailbox;
use crate::{Error, Event};

#[derive(Debug)]
pub(crate) struct Backend;

impl Backend {
    pub(crate) fn new(_inbox: &Arc<Mailbox<Event>>, _app_id: &str) -> Result<Backend, Error> {
        Err(Error::Unavailable(
            "this platform has no shortcuts that work in other applications".into(),
        ))
    }

    pub(crate) fn register(&self, _: Shortcut, _: Target, _: &str) -> Result<(), Error> {
        Err(Error::Unsupported)
    }

    pub(crate) fn unregister(&self, _: Shortcut) {}
}
