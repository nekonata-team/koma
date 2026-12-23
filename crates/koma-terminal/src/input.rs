//! UI-independent key and mouse encoding for `libghostty-vt`.

use libghostty_vt::{key, mouse};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyModifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub logo: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Press,
    Repeat,
    Release,
}

impl KeyAction {
    pub(crate) fn to_vt(self) -> key::Action {
        match self {
            Self::Press => key::Action::Press,
            Self::Repeat => key::Action::Repeat,
            Self::Release => key::Action::Release,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyCode {
    KeyA,
    KeyB,
    KeyC,
    KeyD,
    KeyE,
    KeyF,
    KeyG,
    KeyH,
    KeyI,
    KeyJ,
    KeyK,
    KeyL,
    KeyM,
    KeyN,
    KeyO,
    KeyP,
    KeyQ,
    KeyR,
    KeyS,
    KeyT,
    KeyU,
    KeyV,
    KeyW,
    KeyX,
    KeyY,
    KeyZ,
    Key0,
    Key1,
    Key2,
    Key3,
    Key4,
    Key5,
    Key6,
    Key7,
    Key8,
    Key9,
    Minus,
    Equals,
    LBracket,
    RBracket,
    Backslash,
    Semicolon,
    Quote,
    Backtick,
    Comma,
    Period,
    Slash,
    Space,
    ReturnKey,
    Tab,
    Backspace,
    Escape,
    Insert,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    Numpad0,
    Numpad1,
    Numpad2,
    Numpad3,
    Numpad4,
    Numpad5,
    Numpad6,
    Numpad7,
    Numpad8,
    Numpad9,
    NumpadAdd,
    NumpadSubtract,
    NumpadMultiply,
    NumpadDivide,
    NumpadDecimal,
    NumpadEqual,
}

impl KeyCode {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "a" | "keya" => Self::KeyA,
            "b" | "keyb" => Self::KeyB,
            "c" | "keyc" => Self::KeyC,
            "d" | "keyd" => Self::KeyD,
            "e" | "keye" => Self::KeyE,
            "f" | "keyf" => Self::KeyF,
            "g" | "keyg" => Self::KeyG,
            "h" | "keyh" => Self::KeyH,
            "i" | "keyi" => Self::KeyI,
            "j" | "keyj" => Self::KeyJ,
            "k" | "keyk" => Self::KeyK,
            "l" | "keyl" => Self::KeyL,
            "m" | "keym" => Self::KeyM,
            "n" | "keyn" => Self::KeyN,
            "o" | "keyo" => Self::KeyO,
            "p" | "keyp" => Self::KeyP,
            "q" | "keyq" => Self::KeyQ,
            "r" | "keyr" => Self::KeyR,
            "s" | "keys" => Self::KeyS,
            "t" | "keyt" => Self::KeyT,
            "u" | "keyu" => Self::KeyU,
            "v" | "keyv" => Self::KeyV,
            "w" | "keyw" => Self::KeyW,
            "x" | "keyx" => Self::KeyX,
            "y" | "keyy" => Self::KeyY,
            "z" | "keyz" => Self::KeyZ,
            "0" | "key0" | "digit0" => Self::Key0,
            "1" | "key1" | "digit1" => Self::Key1,
            "2" | "key2" | "digit2" => Self::Key2,
            "3" | "key3" | "digit3" => Self::Key3,
            "4" | "key4" | "digit4" => Self::Key4,
            "5" | "key5" | "digit5" => Self::Key5,
            "6" | "key6" | "digit6" => Self::Key6,
            "7" | "key7" | "digit7" => Self::Key7,
            "8" | "key8" | "digit8" => Self::Key8,
            "9" | "key9" | "digit9" => Self::Key9,
            "-" | "minus" => Self::Minus,
            "=" | "equals" | "equal" => Self::Equals,
            "[" | "lbracket" | "bracketleft" => Self::LBracket,
            "]" | "rbracket" | "bracketright" => Self::RBracket,
            "\\" | "backslash" => Self::Backslash,
            ";" | "semicolon" => Self::Semicolon,
            "'" | "quote" => Self::Quote,
            "`" | "backtick" | "backquote" => Self::Backtick,
            "," | "comma" => Self::Comma,
            "." | "period" => Self::Period,
            "/" | "slash" => Self::Slash,
            " " | "space" => Self::Space,
            "enter" | "return" | "returnkey" | "numpadenter" => Self::ReturnKey,
            "tab" => Self::Tab,
            "backspace" => Self::Backspace,
            "esc" | "escape" => Self::Escape,
            "insert" => Self::Insert,
            "delete" | "del" => Self::Delete,
            "home" => Self::Home,
            "end" => Self::End,
            "pageup" => Self::PageUp,
            "pagedown" => Self::PageDown,
            "up" | "arrowup" => Self::ArrowUp,
            "down" | "arrowdown" => Self::ArrowDown,
            "left" | "arrowleft" => Self::ArrowLeft,
            "right" | "arrowright" => Self::ArrowRight,
            "f1" => Self::F1,
            "f2" => Self::F2,
            "f3" => Self::F3,
            "f4" => Self::F4,
            "f5" => Self::F5,
            "f6" => Self::F6,
            "f7" => Self::F7,
            "f8" => Self::F8,
            "f9" => Self::F9,
            "f10" => Self::F10,
            "f11" => Self::F11,
            "f12" => Self::F12,
            "numpad0" => Self::Numpad0,
            "numpad1" => Self::Numpad1,
            "numpad2" => Self::Numpad2,
            "numpad3" => Self::Numpad3,
            "numpad4" => Self::Numpad4,
            "numpad5" => Self::Numpad5,
            "numpad6" => Self::Numpad6,
            "numpad7" => Self::Numpad7,
            "numpad8" => Self::Numpad8,
            "numpad9" => Self::Numpad9,
            "numpadadd" => Self::NumpadAdd,
            "numpadsubtract" => Self::NumpadSubtract,
            "numpadmultiply" => Self::NumpadMultiply,
            "numpaddivide" => Self::NumpadDivide,
            "numpaddecimal" => Self::NumpadDecimal,
            "numpadequal" => Self::NumpadEqual,
            _ => return None,
        })
    }

    pub fn to_char(self, shift: bool) -> Option<char> {
        Some(match (self, shift) {
            (Self::KeyA, false) => 'a',
            (Self::KeyA, true) => 'A',
            (Self::KeyB, false) => 'b',
            (Self::KeyB, true) => 'B',
            (Self::KeyC, false) => 'c',
            (Self::KeyC, true) => 'C',
            (Self::KeyD, false) => 'd',
            (Self::KeyD, true) => 'D',
            (Self::KeyE, false) => 'e',
            (Self::KeyE, true) => 'E',
            (Self::KeyF, false) => 'f',
            (Self::KeyF, true) => 'F',
            (Self::KeyG, false) => 'g',
            (Self::KeyG, true) => 'G',
            (Self::KeyH, false) => 'h',
            (Self::KeyH, true) => 'H',
            (Self::KeyI, false) => 'i',
            (Self::KeyI, true) => 'I',
            (Self::KeyJ, false) => 'j',
            (Self::KeyJ, true) => 'J',
            (Self::KeyK, false) => 'k',
            (Self::KeyK, true) => 'K',
            (Self::KeyL, false) => 'l',
            (Self::KeyL, true) => 'L',
            (Self::KeyM, false) => 'm',
            (Self::KeyM, true) => 'M',
            (Self::KeyN, false) => 'n',
            (Self::KeyN, true) => 'N',
            (Self::KeyO, false) => 'o',
            (Self::KeyO, true) => 'O',
            (Self::KeyP, false) => 'p',
            (Self::KeyP, true) => 'P',
            (Self::KeyQ, false) => 'q',
            (Self::KeyQ, true) => 'Q',
            (Self::KeyR, false) => 'r',
            (Self::KeyR, true) => 'R',
            (Self::KeyS, false) => 's',
            (Self::KeyS, true) => 'S',
            (Self::KeyT, false) => 't',
            (Self::KeyT, true) => 'T',
            (Self::KeyU, false) => 'u',
            (Self::KeyU, true) => 'U',
            (Self::KeyV, false) => 'v',
            (Self::KeyV, true) => 'V',
            (Self::KeyW, false) => 'w',
            (Self::KeyW, true) => 'W',
            (Self::KeyX, false) => 'x',
            (Self::KeyX, true) => 'X',
            (Self::KeyY, false) => 'y',
            (Self::KeyY, true) => 'Y',
            (Self::KeyZ, false) => 'z',
            (Self::KeyZ, true) => 'Z',
            (Self::Key0, false) | (Self::Numpad0, _) => '0',
            (Self::Key0, true) => ')',
            (Self::Key1, false) | (Self::Numpad1, _) => '1',
            (Self::Key1, true) => '!',
            (Self::Key2, false) | (Self::Numpad2, _) => '2',
            (Self::Key2, true) => '@',
            (Self::Key3, false) | (Self::Numpad3, _) => '3',
            (Self::Key3, true) => '#',
            (Self::Key4, false) | (Self::Numpad4, _) => '4',
            (Self::Key4, true) => '$',
            (Self::Key5, false) | (Self::Numpad5, _) => '5',
            (Self::Key5, true) => '%',
            (Self::Key6, false) | (Self::Numpad6, _) => '6',
            (Self::Key6, true) => '^',
            (Self::Key7, false) | (Self::Numpad7, _) => '7',
            (Self::Key7, true) => '&',
            (Self::Key8, false) | (Self::Numpad8, _) => '8',
            (Self::Key8, true) | (Self::NumpadMultiply, _) => '*',
            (Self::Key9, false) | (Self::Numpad9, _) => '9',
            (Self::Key9, true) => '(',
            (Self::Minus, false) | (Self::NumpadSubtract, _) => '-',
            (Self::Minus, true) => '_',
            (Self::Equals, false) | (Self::NumpadEqual, _) => '=',
            (Self::Equals, true) | (Self::NumpadAdd, _) => '+',
            (Self::LBracket, false) => '[',
            (Self::LBracket, true) => '{',
            (Self::RBracket, false) => ']',
            (Self::RBracket, true) => '}',
            (Self::Backslash, false) => '\\',
            (Self::Backslash, true) => '|',
            (Self::Semicolon, false) => ';',
            (Self::Semicolon, true) => ':',
            (Self::Quote, false) => '\'',
            (Self::Quote, true) => '"',
            (Self::Backtick, false) => '`',
            (Self::Backtick, true) => '~',
            (Self::Comma, false) => ',',
            (Self::Comma, true) => '<',
            (Self::Period, false) | (Self::NumpadDecimal, _) => '.',
            (Self::Period, true) => '>',
            (Self::Slash, false) | (Self::NumpadDivide, _) => '/',
            (Self::Slash, true) => '?',
            (Self::Space, _) => ' ',
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    Four,
    Five,
}

impl MouseButton {
    pub(crate) fn to_vt(self) -> mouse::Button {
        match self {
            Self::Left => mouse::Button::Left,
            Self::Middle => mouse::Button::Middle,
            Self::Right => mouse::Button::Right,
            Self::Four => mouse::Button::Four,
            Self::Five => mouse::Button::Five,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseAction {
    Press,
    Release,
    Motion,
}

impl MouseAction {
    pub(crate) fn to_vt(self) -> mouse::Action {
        match self {
            Self::Press => mouse::Action::Press,
            Self::Release => mouse::Action::Release,
            Self::Motion => mouse::Action::Motion,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct MouseInput {
    pub x: f32,
    pub y: f32,
    pub width_px: u32,
    pub height_px: u32,
    pub cell_width_px: u32,
    pub cell_height_px: u32,
    pub action: MouseAction,
    pub button: Option<MouseButton>,
    pub mods: KeyModifiers,
    pub any_button_pressed: bool,
}

pub fn parse_key_chord(chord: &str) -> Result<(KeyCode, KeyModifiers), String> {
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
        KeyCode::from_name(unshifted)
    } else {
        KeyCode::from_name(name)
    };
    let code = code.ok_or_else(invalid)?;
    Ok((code, modifiers))
}

pub fn encode_key(
    encoder: &mut key::Encoder<'_>,
    code: KeyCode,
    mods: KeyModifiers,
    action: KeyAction,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    let key = map_keycode(code);
    let mut event = key::Event::new().map_err(|e| e.to_string())?;
    event
        .set_action(action.to_vt())
        .set_key(key)
        .set_mods(map_mods(mods));
    if !is_special_key(code) {
        let unshifted = code.to_char(false).filter(|ch| !ch.is_control());
        if let Some(ch) = unshifted {
            event.set_unshifted_codepoint(ch);
        }
        if action != KeyAction::Release && !mods.control && !mods.logo {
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

pub fn encode_mouse(
    encoder: &mut mouse::Encoder<'_>,
    input: MouseInput,
    out: &mut Vec<u8>,
) -> Result<bool, String> {
    let mut event = mouse::Event::new().map_err(|e| e.to_string())?;
    event
        .set_action(input.action.to_vt())
        .set_button(input.button.map(MouseButton::to_vt))
        .set_mods(map_mods(input.mods))
        .set_position(mouse::Position {
            x: input.x,
            y: input.y,
        });
    encoder
        .set_size(mouse::EncoderSize {
            screen_width: input.width_px,
            screen_height: input.height_px,
            cell_width: input.cell_width_px.max(1),
            cell_height: input.cell_height_px.max(1),
            padding_top: 0,
            padding_bottom: 0,
            padding_right: 0,
            padding_left: 0,
        })
        .map_err(|e| e.to_string())?;
    encoder.set_any_button_pressed(input.any_button_pressed);
    encoder.set_track_last_cell(true);
    let before = out.len();
    encoder
        .encode_to_vec(&event, out)
        .map_err(|e| e.to_string())?;
    Ok(out.len() > before)
}

pub fn map_mods(m: KeyModifiers) -> key::Mods {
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

pub fn is_special_key(code: KeyCode) -> bool {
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

pub fn map_keycode(code: KeyCode) -> key::Key {
    use key::Key as K;
    match code {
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
        KeyCode::Numpad0 => K::Numpad0,
        KeyCode::Numpad1 => K::Numpad1,
        KeyCode::Numpad2 => K::Numpad2,
        KeyCode::Numpad3 => K::Numpad3,
        KeyCode::Numpad4 => K::Numpad4,
        KeyCode::Numpad5 => K::Numpad5,
        KeyCode::Numpad6 => K::Numpad6,
        KeyCode::Numpad7 => K::Numpad7,
        KeyCode::Numpad8 => K::Numpad8,
        KeyCode::Numpad9 => K::Numpad9,
        KeyCode::NumpadAdd => K::NumpadAdd,
        KeyCode::NumpadSubtract => K::NumpadSubtract,
        KeyCode::NumpadMultiply => K::NumpadMultiply,
        KeyCode::NumpadDivide => K::NumpadDivide,
        KeyCode::NumpadDecimal => K::NumpadDecimal,
        KeyCode::NumpadEqual => K::NumpadEqual,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            for action in [KeyAction::Press, KeyAction::Release] {
                encode_key(&mut encoder, code, mods, action, &mut bytes).unwrap();
            }
            assert_eq!(bytes, expected, "{chord}");
        }
        assert!(parse_key_chord("Shift+Shift+Tab").is_err());
        assert!(parse_key_chord("not-a-key").is_err());
    }

    #[test]
    fn numpad_keys_parse_and_encode_characters() {
        let mut encoder = key::Encoder::new().unwrap();
        for (name, expected) in [
            ("Numpad0", b"0".as_slice()),
            ("Numpad9", b"9"),
            ("NumpadAdd", b"+"),
            ("NumpadSubtract", b"-"),
            ("NumpadMultiply", b"*"),
            ("NumpadDivide", b"/"),
            ("NumpadDecimal", b"."),
            ("NumpadEqual", b"="),
        ] {
            let (code, mods) = parse_key_chord(name).unwrap();
            let mut bytes = Vec::new();
            encode_key(&mut encoder, code, mods, KeyAction::Press, &mut bytes).unwrap();
            assert_eq!(bytes, expected, "{name}");
        }
    }

    #[test]
    fn kitty_disambiguate_and_report_events_encodes_shifted_text() {
        let mut encoder = key::Encoder::new().unwrap();
        encoder
            .set_kitty_flags(key::KittyKeyFlags::DISAMBIGUATE | key::KittyKeyFlags::REPORT_EVENTS);
        for (chord, expected) in [(":", b":".as_slice()), ("Shift+;", b":"), ("Shift+a", b"A")] {
            let (code, mods) = parse_key_chord(chord).unwrap();
            let mut bytes = Vec::new();
            encode_key(&mut encoder, code, mods, KeyAction::Press, &mut bytes).unwrap();
            assert_eq!(bytes, expected, "{chord}");
        }
    }

    #[test]
    fn mouse_encoder_encodes_sgr_press_and_release() {
        let mut encoder = mouse::Encoder::new().unwrap();
        encoder.set_tracking_mode(mouse::TrackingMode::Normal);
        encoder.set_format(mouse::Format::Sgr);
        let mut out = Vec::new();
        let sent = encode_mouse(
            &mut encoder,
            MouseInput {
                x: 25.0,
                y: 45.0,
                width_px: 800,
                height_px: 480,
                cell_width_px: 10,
                cell_height_px: 20,
                action: MouseAction::Press,
                button: Some(MouseButton::Left),
                mods: KeyModifiers::default(),
                any_button_pressed: true,
            },
            &mut out,
        )
        .unwrap();
        assert!(sent);
        assert_eq!(out, b"\x1b[<0;3;3M");

        out.clear();
        let sent = encode_mouse(
            &mut encoder,
            MouseInput {
                x: 25.0,
                y: 45.0,
                width_px: 800,
                height_px: 480,
                cell_width_px: 10,
                cell_height_px: 20,
                action: MouseAction::Release,
                button: Some(MouseButton::Left),
                mods: KeyModifiers::default(),
                any_button_pressed: false,
            },
            &mut out,
        )
        .unwrap();
        assert!(sent);
        assert_eq!(out, b"\x1b[<0;3;3m");
    }

    #[test]
    fn mouse_encoder_encodes_sgr_drag_motion() {
        let mut encoder = mouse::Encoder::new().unwrap();
        encoder.set_tracking_mode(mouse::TrackingMode::Button);
        encoder.set_format(mouse::Format::Sgr);
        let mut out = Vec::new();
        let sent = encode_mouse(
            &mut encoder,
            MouseInput {
                x: 25.0,
                y: 45.0,
                width_px: 800,
                height_px: 480,
                cell_width_px: 10,
                cell_height_px: 20,
                action: MouseAction::Motion,
                button: Some(MouseButton::Left),
                mods: KeyModifiers::default(),
                any_button_pressed: true,
            },
            &mut out,
        )
        .unwrap();
        assert!(sent);
        assert_eq!(out, b"\x1b[<32;3;3M");

        // Without the held button, button-event tracking drops the drag motion.
        encoder.reset();
        out.clear();
        let sent = encode_mouse(
            &mut encoder,
            MouseInput {
                x: 35.0,
                y: 45.0,
                width_px: 800,
                height_px: 480,
                cell_width_px: 10,
                cell_height_px: 20,
                action: MouseAction::Motion,
                button: None,
                mods: KeyModifiers::default(),
                any_button_pressed: true,
            },
            &mut out,
        )
        .unwrap();
        assert!(!sent);
        assert!(out.is_empty());
    }
}
