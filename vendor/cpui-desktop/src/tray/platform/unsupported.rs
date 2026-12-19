//! Where the system has no notification area or menu bar to put an icon in.

use std::sync::Arc;

use cpui::Bitmap;

use crate::mailbox::Mailbox;
use crate::{Error, TrayEvent, TrayMenu};

#[derive(Debug)]
pub(crate) struct Backend;

impl Backend {
    pub(crate) fn new(
        _inbox: &Arc<Mailbox<TrayEvent>>,
        _app_id: &str,
        _icon: &Bitmap,
    ) -> Result<Backend, Error> {
        Err(Error::Unavailable(
            "this platform has no notification area or menu bar for an icon".into(),
        ))
    }

    pub(crate) fn set_icon(&self, _: &Bitmap) {}

    pub(crate) fn set_tooltip(&self, _: &str) {}

    pub(crate) fn set_menu(&self, _: &TrayMenu) {}
}
