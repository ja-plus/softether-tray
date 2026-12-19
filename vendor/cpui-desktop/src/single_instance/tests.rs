use std::ffi::OsString;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

/// A name no other test, and no other run, uses.
fn unique(test: &str) -> String {
    format!("cpui.test.{test}.{}", std::process::id())
}

fn held(acquired: Result<Acquired, Error>) -> SingleInstance {
    match acquired {
        Ok(Acquired::Held(instance)) => instance,
        other => panic!("expected to hold the instance, got {other:?}"),
    }
}

#[test]
fn a_later_launch_hands_over_its_arguments_and_the_name_is_free_once_the_instance_is_dropped() {
    let id = unique("hand-over");
    let first = held(SingleInstance::acquire_with(&id, ["first"]));
    let woken = Arc::new(AtomicUsize::new(0));
    let count = woken.clone();
    first.wake_with(Waker::new(move || {
        count.fetch_add(1, Ordering::SeqCst);
    }));

    // Two launches, handing over in turn, the second with the desktop's token.
    for (args, token) in [(["a.txt", "b c.txt"], None), (["--new", ""], Some("t0k3n"))] {
        let args = args.map(OsString::from).to_vec();
        let launch = SingleInstance::acquire_with_token(&id, args, token.map(String::from));
        assert!(matches!(launch, Ok(Acquired::Forwarded)), "{launch:?}");
    }
    let got: Vec<Activation> = first.activations().collect();
    let args: Vec<Vec<&str>> = got
        .iter()
        .map(|a| a.args().iter().map(|arg| arg.to_str().unwrap()).collect())
        .collect();
    assert_eq!(args, [vec!["a.txt", "b c.txt"], vec!["--new", ""]]);
    assert_eq!(got[0].activation_token(), None);
    assert_eq!(got[1].activation_token(), Some("t0k3n"));
    assert_eq!(got[0].cwd(), std::env::current_dir().unwrap());
    assert_eq!(woken.load(Ordering::SeqCst), 2);
    // Taken once: the next call has nothing, and `first`'s own arguments never arrive.
    assert_eq!(first.activations().count(), 0);

    drop(first);
    let again = SingleInstance::acquire_with(&id, [] as [&str; 0]);
    drop(held(again));
}

#[test]
fn a_message_keeps_any_text_and_is_refused_when_it_is_not_whole() {
    // Text the system holds as bytes or as unpaired UTF-16 is not always UTF-8.
    #[cfg(unix)]
    let odd = <OsString as std::os::unix::ffi::OsStringExt>::from_vec(vec![b'f', 0xff, 0xfe]);
    #[cfg(windows)]
    let odd = <OsString as std::os::windows::ffi::OsStringExt>::from_wide(&[0x66, 0xd800]);
    #[cfg(not(any(unix, windows)))]
    let odd = OsString::from("f");
    let args = vec![odd, OsString::from("日本語"), OsString::new()];
    let cwd = Path::new("work");

    let message = message::encode(Some("token 日本"), cwd, &args).unwrap();
    let (header, body) = message.split_at(message::HEADER);
    let header: [u8; message::HEADER] = header.try_into().unwrap();
    assert_eq!(message::body_len(&header), Some(body.len()));
    let activation = message::decode(body).unwrap();
    assert_eq!((activation.args(), activation.cwd()), (&args[..], cwd));
    assert_eq!(activation.activation_token(), Some("token 日本"));

    // Cut short, with a stray byte after it, or announced longer than any message.
    assert_eq!(message::decode(&body[..body.len() - 1]), None);
    assert_eq!(message::decode(&[body, &[0]].concat()), None);
    let mut foreign = header;
    foreign[0] ^= 1;
    assert_eq!(message::body_len(&foreign), None);
    let mut long = header;
    long[4..].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(message::body_len(&long), None);
}

#[cfg(unix)]
#[test]
fn what_a_crashed_instance_left_behind_does_not_stop_the_next() {
    let id = unique("crashed");
    let (_, socket) = platform::paths(&id).unwrap();
    // The socket of an instance that died: nothing listens, and nothing holds the lock.
    std::fs::write(&socket, b"").unwrap();
    let first = held(SingleInstance::acquire_with(&id, ["x"]));
    let launch = SingleInstance::acquire_with(&id, ["y"]);
    assert!(matches!(launch, Ok(Acquired::Forwarded)), "{launch:?}");
    assert_eq!(first.activations().count(), 1);
    drop(first);
    // Its own socket goes with it.
    assert!(!socket.exists());
}
