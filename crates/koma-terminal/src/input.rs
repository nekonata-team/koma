//! Key and modifier mapping between Makepad and `libghostty-vt`.

use libghostty_vt::key;
use makepad_widgets::{KeyCode, KeyModifiers};

pub(crate) fn parse_key_chord(chord: &str) -> Result<(KeyCode, KeyModifiers), String> {
    let invalid = || format!("Invalid terminal key chord: {chord}");
    let mut parts = chord.rsplit('+');
    let name = parts.next().unwrap_or_default();
    let mut modifiers = KeyModifiers::default();
    for name in parts {
        let flag = match name.to_ascii_lowercase().as_str() {
            "ctrl" => &mut modifiers.control,
            "alt" => &mut modifiers.alt,
            "shift" => &mut modifiers.shift,
            "meta" | "cmd" => &mut modifiers.logo,
            _ => return Err(invalid()),
        };
        if std::mem::replace(flag, true) {
            return Err(invalid());
        }
    }

    let name = if name.eq_ignore_ascii_case("plus") {
        "+"
    } else {
        name
    };
    let code = if let Some(index) = "~!@#$%^&*()_+{}|:\"<>?"
        .find(name)
        .filter(|_| name.len() == 1)
    {
        modifiers.shift = true;
        let unshifted = &"`1234567890-=[]\\;',./"[index..=index];
        KeyCode::from_name(unshifted).or_else(|| (unshifted == "\\").then_some(KeyCode::Backslash))
    } else {
        match name {
            " " => Some(KeyCode::Space),
            "\\" => Some(KeyCode::Backslash),
            _ => KeyCode::from_name(name),
        }
    };
    let code = code
        .filter(|code| map_keycode(*code).is_some())
        .ok_or_else(invalid)?;
    Ok((code, modifiers))
}

pub(crate) fn encode_key(
    encoder: &mut key::Encoder<'_>,
    code: KeyCode,
    mods: &KeyModifiers,
    action: key::Action,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    let key = map_keycode(code).ok_or_else(|| format!("Unsupported terminal key: {code:?}"))?;
    let mut event = key::Event::new().map_err(|e| e.to_string())?;
    event
        .set_action(action)
        .set_key(key)
        .set_mods(map_mods(mods));
    if !is_special_key(code) {
        let unshifted = code.to_char(false).filter(|ch| !ch.is_control());
        if let Some(ch) = unshifted {
            event.set_unshifted_codepoint(ch);
        }
        if action != key::Action::Release && !mods.control && !mods.logo {
            if let Some(ch) = code.to_char(mods.shift).filter(|ch| !ch.is_control()) {
                if mods.shift && !mods.alt && unshifted != Some(ch) {
                    event.set_consumed_mods(key::Mods::SHIFT);
                }
                event.set_utf8(Some(ch.to_string()));
            }
        }
    }
    encoder
        .encode_to_vec(&event, out)
        .map_err(|e| e.to_string())
}

pub(crate) fn map_mods(m: &KeyModifiers) -> key::Mods {
    let mut out = key::Mods::empty();
    if m.shift {
        out |= key::Mods::SHIFT;
    }
    if m.control {
        out |= key::Mods::CTRL;
    }
    if m.alt {
        out |= key::Mods::ALT;
    }
    if m.logo {
        out |= key::Mods::SUPER;
    }
    out
}

pub(crate) fn is_special_key(code: KeyCode) -> bool {
    matches!(
        code,
        KeyCode::ReturnKey
            | KeyCode::Tab
            | KeyCode::Backspace
            | KeyCode::Escape
            | KeyCode::Delete
            | KeyCode::Insert
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::PageUp
            | KeyCode::PageDown
            | KeyCode::ArrowUp
            | KeyCode::ArrowDown
            | KeyCode::ArrowLeft
            | KeyCode::ArrowRight
            | KeyCode::F1
            | KeyCode::F2
            | KeyCode::F3
            | KeyCode::F4
            | KeyCode::F5
            | KeyCode::F6
            | KeyCode::F7
            | KeyCode::F8
            | KeyCode::F9
            | KeyCode::F10
            | KeyCode::F11
            | KeyCode::F12
    )
}

pub(crate) fn map_keycode(code: KeyCode) -> Option<key::Key> {
    use key::Key as K;
    Some(match code {
        KeyCode::KeyA => K::A,
        KeyCode::KeyB => K::B,
        KeyCode::KeyC => K::C,
        KeyCode::KeyD => K::D,
        KeyCode::KeyE => K::E,
        KeyCode::KeyF => K::F,
        KeyCode::KeyG => K::G,
        KeyCode::KeyH => K::H,
        KeyCode::KeyI => K::I,
        KeyCode::KeyJ => K::J,
        KeyCode::KeyK => K::K,
        KeyCode::KeyL => K::L,
        KeyCode::KeyM => K::M,
        KeyCode::KeyN => K::N,
        KeyCode::KeyO => K::O,
        KeyCode::KeyP => K::P,
        KeyCode::KeyQ => K::Q,
        KeyCode::KeyR => K::R,
        KeyCode::KeyS => K::S,
        KeyCode::KeyT => K::T,
        KeyCode::KeyU => K::U,
        KeyCode::KeyV => K::V,
        KeyCode::KeyW => K::W,
        KeyCode::KeyX => K::X,
        KeyCode::KeyY => K::Y,
        KeyCode::KeyZ => K::Z,
        KeyCode::Key0 => K::Digit0,
        KeyCode::Key1 => K::Digit1,
        KeyCode::Key2 => K::Digit2,
        KeyCode::Key3 => K::Digit3,
        KeyCode::Key4 => K::Digit4,
        KeyCode::Key5 => K::Digit5,
        KeyCode::Key6 => K::Digit6,
        KeyCode::Key7 => K::Digit7,
        KeyCode::Key8 => K::Digit8,
        KeyCode::Key9 => K::Digit9,
        KeyCode::Minus => K::Minus,
        KeyCode::Equals => K::Equal,
        KeyCode::LBracket => K::BracketLeft,
        KeyCode::RBracket => K::BracketRight,
        KeyCode::Backslash => K::Backslash,
        KeyCode::Semicolon => K::Semicolon,
        KeyCode::Quote => K::Quote,
        KeyCode::Backtick => K::Backquote,
        KeyCode::Comma => K::Comma,
        KeyCode::Period => K::Period,
        KeyCode::Slash => K::Slash,
        KeyCode::Space => K::Space,
        KeyCode::ReturnKey => K::Enter,
        KeyCode::Tab => K::Tab,
        KeyCode::Backspace => K::Backspace,
        KeyCode::Escape => K::Escape,
        KeyCode::Insert => K::Insert,
        KeyCode::Delete => K::Delete,
        KeyCode::Home => K::Home,
        KeyCode::End => K::End,
        KeyCode::PageUp => K::PageUp,
        KeyCode::PageDown => K::PageDown,
        KeyCode::ArrowUp => K::ArrowUp,
        KeyCode::ArrowDown => K::ArrowDown,
        KeyCode::ArrowLeft => K::ArrowLeft,
        KeyCode::ArrowRight => K::ArrowRight,
        KeyCode::F1 => K::F1,
        KeyCode::F2 => K::F2,
        KeyCode::F3 => K::F3,
        KeyCode::F4 => K::F4,
        KeyCode::F5 => K::F5,
        KeyCode::F6 => K::F6,
        KeyCode::F7 => K::F7,
        KeyCode::F8 => K::F8,
        KeyCode::F9 => K::F9,
        KeyCode::F10 => K::F10,
        KeyCode::F11 => K::F11,
        KeyCode::F12 => K::F12,
        _ => return None,
    })
}

#[cfg(test)]
#[test]
fn terminal_chord_encodes_keys_instead_of_literal_chord_text() {
    let mut encoder = key::Encoder::new().unwrap();
    for (chord, expected) in [
        ("Shift+Tab", b"\x1b[Z".as_slice()),
        ("Ctrl+C", b"\x03"),
        ("Shift+a", b"A"),
        ("plus", b"+"),
        ("ArrowLeft", b"\x1b[D"),
    ] {
        let (code, mods) = parse_key_chord(chord).unwrap();
        let mut bytes = Vec::new();
        for action in [key::Action::Press, key::Action::Release] {
            encode_key(&mut encoder, code, &mods, action, &mut bytes).unwrap();
        }
        assert_eq!(bytes, expected, "{chord}");
    }
    assert!(parse_key_chord("Shift+Shift+Tab").is_err());
    assert!(parse_key_chord("not-a-key").is_err());
}

#[cfg(test)]
#[test]
fn kitty_disambiguate_and_report_events_encodes_shifted_text() {
    let mut encoder = key::Encoder::new().unwrap();
    encoder.set_kitty_flags(key::KittyKeyFlags::DISAMBIGUATE | key::KittyKeyFlags::REPORT_EVENTS);
    for (chord, expected) in [(":", b":".as_slice()), ("Shift+;", b":"), ("Shift+a", b"A")] {
        let (code, mods) = parse_key_chord(chord).unwrap();
        let mut bytes = Vec::new();
        encode_key(&mut encoder, code, &mods, key::Action::Press, &mut bytes).unwrap();
        assert_eq!(bytes, expected, "{chord}");
    }
}
