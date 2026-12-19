//! What a second launch hands to the first: its working directory, arguments and the token the
//! desktop gave it to raise a window, framed so that the first can tell a message from anything
//! else that reaches its door.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::{Activation, Error};

/// The most a message may carry, header excluded. A command line is far shorter.
pub(super) const MAX_BODY: usize = 4 << 20;
/// The first bytes of a message: what it is, and the version of its layout.
const MAGIC: [u8; 4] = *b"CPI\x02";
/// Bytes of the header: the magic and the length of the body.
pub(super) const HEADER: usize = 8;
/// What the first instance answers once it holds the message.
pub(super) const ACK: u8 = 0x06;

/// Frames `token`, `cwd` and `args`: the header, then each as a length and its bytes, the token,
/// empty if none, first and the working directory next.
pub(super) fn encode(token: Option<&str>, cwd: &Path, args: &[OsString]) -> Result<Vec<u8>, Error> {
    let mut body = Vec::new();
    push(&mut body, token.unwrap_or_default().as_bytes());
    push(&mut body, &to_bytes(cwd.as_os_str()));
    for arg in args {
        push(&mut body, &to_bytes(arg));
    }
    if body.len() > MAX_BODY {
        return Err(Error::Unavailable(
            "the arguments are too long to hand over".into(),
        ));
    }
    let mut message = Vec::with_capacity(HEADER + body.len());
    message.extend_from_slice(&MAGIC);
    // Within `MAX_BODY`, so within 32 bits.
    message.extend_from_slice(&(body.len() as u32).to_le_bytes());
    message.extend_from_slice(&body);
    Ok(message)
}

/// The length of the body a header announces, or `None` if it is not a header of ours or the body
/// is longer than any message.
pub(super) fn body_len(header: &[u8; HEADER]) -> Option<usize> {
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    (header[..4] == MAGIC && len <= MAX_BODY).then_some(len)
}

/// The activation a body holds, or `None` if it is cut short or has bytes left over.
pub(super) fn decode(body: &[u8]) -> Option<Activation> {
    let mut rest = body;
    let token = String::from_utf8(take(&mut rest)?.to_vec()).ok()?;
    let cwd = PathBuf::from(from_bytes(take(&mut rest)?)?);
    let mut args = Vec::new();
    while !rest.is_empty() {
        args.push(from_bytes(take(&mut rest)?)?);
    }
    Some(Activation {
        args,
        cwd,
        token: (!token.is_empty()).then_some(token),
    })
}

fn push(body: &mut Vec<u8>, bytes: &[u8]) {
    // A longer item is refused by the check on the whole body; clamping keeps the frame whole.
    body.extend_from_slice(&u32::try_from(bytes.len()).unwrap_or(u32::MAX).to_le_bytes());
    body.extend_from_slice(bytes);
}

/// Splits the item at the front of `rest` off it.
fn take<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (len, tail) = rest.split_first_chunk::<4>()?;
    let len = u32::from_le_bytes(*len) as usize;
    let (item, tail) = tail.split_at_checked(len)?;
    *rest = tail;
    Some(item)
}

/// The bytes of `text` as the system holds them: UTF-8 or any bytes on Unix, UTF-16 on Windows.
#[cfg(unix)]
fn to_bytes(text: &OsStr) -> Vec<u8> {
    std::os::unix::ffi::OsStrExt::as_bytes(text).to_vec()
}

#[cfg(unix)]
fn from_bytes(bytes: &[u8]) -> Option<OsString> {
    Some(<OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(bytes).to_owned())
}

#[cfg(windows)]
fn to_bytes(text: &OsStr) -> Vec<u8> {
    let units = std::os::windows::ffi::OsStrExt::encode_wide(text);
    units.flat_map(u16::to_le_bytes).collect()
}

#[cfg(windows)]
fn from_bytes(bytes: &[u8]) -> Option<OsString> {
    let (units, rest) = bytes.as_chunks::<2>();
    let units: Vec<u16> = units.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
    rest.is_empty().then(|| std::os::windows::ffi::OsStringExt::from_wide(&units))
}

// Where nothing is handed over, the text only has to survive its own round trip.
#[cfg(not(any(unix, windows)))]
fn to_bytes(text: &OsStr) -> Vec<u8> {
    text.to_string_lossy().into_owned().into_bytes()
}

#[cfg(not(any(unix, windows)))]
fn from_bytes(bytes: &[u8]) -> Option<OsString> {
    Some(String::from_utf8_lossy(bytes).into_owned().into())
}
