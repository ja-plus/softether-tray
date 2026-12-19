use cpui::{Key, Shortcut};

use super::*;

#[test]
fn only_a_shortcut_with_a_key_every_system_names_can_be_registered() {
    for text in [
        "mod-shift-space",
        "alt-f12",
        "ctrl-/",
        "ctrl-alt-delete",
        "ctrl-9",
    ] {
        let shortcut = Shortcut::parse(text).unwrap();
        assert!(Target::of(shortcut).is_ok(), "{text}");
    }
    // A key with no name, a character outside ASCII, and Command where there is none.
    assert_eq!(
        Target::of(Shortcut::new(Key::SelectAll)),
        Err(Error::Unsupported)
    );
    assert_eq!(Target::of(Shortcut::command('é')), Err(Error::Unsupported));
    let command = Target::of(Shortcut::parse("cmd-k").unwrap());
    assert_eq!(command.is_ok(), cfg!(target_vendor = "apple"));
}
