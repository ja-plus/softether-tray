//! Where the system runs one instance of an application already: Android, iOS, and the web.

use std::sync::Arc;

use super::{Claim, Sent};
use crate::Error;
use crate::single_instance::Shared;

/// Nothing to keep.
#[derive(Debug)]
pub(crate) struct Endpoint;

pub(crate) fn claim(_id: &str, _shared: &Arc<Shared>) -> Result<Claim, Error> {
    Ok(Claim::Held(Endpoint))
}

pub(crate) fn forward(_id: &str, _message: &[u8]) -> Result<Sent, Error> {
    // `claim` never finds another instance, so nothing is forwarded.
    Err(Error::Unavailable(
        "this platform runs one instance of an application".into(),
    ))
}
