//! Translate physical gameplay keys without changing logical text input.

fn physical_gameplay_character(physical: Option<&winit::keyboard::PhysicalKey>) -> Option<char> {
    use winit::keyboard::{KeyCode, PhysicalKey};
    let Some(PhysicalKey::Code(code)) = physical else {
        return None;
    };
    Some(match code {
        KeyCode::KeyA => 'A',
        KeyCode::KeyB => 'B',
        KeyCode::KeyC => 'C',
        KeyCode::KeyD => 'D',
        KeyCode::KeyE => 'E',
        KeyCode::KeyF => 'F',
        KeyCode::KeyG => 'G',
        KeyCode::KeyH => 'H',
        KeyCode::KeyI => 'I',
        KeyCode::KeyJ => 'J',
        KeyCode::KeyK => 'K',
        KeyCode::KeyL => 'L',
        KeyCode::KeyM => 'M',
        KeyCode::KeyN => 'N',
        KeyCode::KeyO => 'O',
        KeyCode::KeyP => 'P',
        KeyCode::KeyQ => 'Q',
        KeyCode::KeyR => 'R',
        KeyCode::KeyS => 'S',
        KeyCode::KeyT => 'T',
        KeyCode::KeyU => 'U',
        KeyCode::KeyV => 'V',
        KeyCode::KeyW => 'W',
        KeyCode::KeyX => 'X',
        KeyCode::KeyY => 'Y',
        KeyCode::KeyZ => 'Z',
        KeyCode::Digit0 => '0',
        KeyCode::Digit1 => '1',
        KeyCode::Digit2 => '2',
        KeyCode::Digit3 => '3',
        KeyCode::Digit4 => '4',
        KeyCode::Digit5 => '5',
        KeyCode::Digit6 => '6',
        KeyCode::Digit7 => '7',
        KeyCode::Digit8 => '8',
        KeyCode::Digit9 => '9',
        _ => return None,
    })
}

pub(super) fn fallback_gameplay_key(
    key: &winit::keyboard::Key,
    physical: Option<&winit::keyboard::PhysicalKey>,
) -> winit::keyboard::Key {
    physical_gameplay_character(physical)
        .map(|ch| winit::keyboard::Key::Character(ch.to_string().into()))
        .unwrap_or_else(|| key.clone())
}

pub(super) fn os_key_to_command_map_vk(
    key: &winit::keyboard::Key,
    physical: Option<&winit::keyboard::PhysicalKey>,
) -> Option<u32> {
    use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
    if let Some(ch) = physical_gameplay_character(physical) {
        return Some(ch as u32);
    }
    if let Some(PhysicalKey::Code(code)) = physical {
        let from_physical = match code {
            KeyCode::Numpad0 => Some(0x60),
            KeyCode::Numpad1 => Some(0x61),
            KeyCode::Numpad2 => Some(0x62),
            KeyCode::Numpad3 => Some(0x63),
            KeyCode::Numpad4 => Some(0x64),
            KeyCode::Numpad5 => Some(0x65),
            KeyCode::Numpad6 => Some(0x66),
            KeyCode::Numpad7 => Some(0x67),
            KeyCode::Numpad8 => Some(0x68),
            KeyCode::Numpad9 => Some(0x69),
            KeyCode::NumpadDecimal => Some(0x6E),
            KeyCode::NumpadMultiply => Some(0x6A),
            KeyCode::NumpadSubtract => Some(0x6D),
            KeyCode::NumpadAdd => Some(0x6B),
            KeyCode::NumpadDivide => Some(0x6F),
            KeyCode::NumpadEnter => Some(0x0D),
            KeyCode::Minus => Some(0xBD),
            KeyCode::Equal => Some(0xBB),
            KeyCode::BracketLeft => Some(0xDB),
            KeyCode::BracketRight => Some(0xDD),
            KeyCode::Semicolon => Some(0xBA),
            KeyCode::Quote => Some(0xDE),
            KeyCode::Backquote => Some(0xC0),
            KeyCode::Backslash => Some(0xDC),
            KeyCode::Comma => Some(0xBC),
            KeyCode::Period => Some(0xBE),
            KeyCode::Slash => Some(0xBF),
            KeyCode::Insert => Some(0x2D),
            _ => None,
        };
        if from_physical.is_some() {
            return from_physical;
        }
    }
    match key {
        Key::Character(c) => {
            let raw = c.as_str();
            let ch = raw.chars().next()?.to_ascii_uppercase();
            if ch.is_ascii_alphanumeric() {
                Some(ch as u32)
            } else {
                match raw {
                    "," | "<" => Some(0xBC),
                    "." | ">" => Some(0xBE),
                    "-" | "_" => Some(0xBD),
                    "=" | "+" => Some(0xBB),
                    "[" | "{" => Some(0xDB),
                    "]" | "}" => Some(0xDD),
                    ";" | ":" => Some(0xBA),
                    "'" | "\"" => Some(0xDE),
                    "`" | "~" => Some(0xC0),
                    "\\" | "|" => Some(0xDC),
                    "/" | "?" => Some(0xBF),
                    _ => None,
                }
            }
        }
        Key::Named(NamedKey::Space) => Some(0x20),
        Key::Named(NamedKey::Enter) => Some(0x0D),
        Key::Named(NamedKey::Escape) => Some(0x1B),
        Key::Named(NamedKey::Tab) => Some(0x09),
        Key::Named(NamedKey::Backspace) => Some(0x08),
        Key::Named(NamedKey::Delete) => Some(0x2E),
        Key::Named(NamedKey::Home) => Some(0x24),
        Key::Named(NamedKey::End) => Some(0x23),
        Key::Named(NamedKey::PageUp) => Some(0x21),
        Key::Named(NamedKey::PageDown) => Some(0x22),
        Key::Named(NamedKey::ArrowLeft) => Some(0x25),
        Key::Named(NamedKey::ArrowUp) => Some(0x26),
        Key::Named(NamedKey::ArrowRight) => Some(0x27),
        Key::Named(NamedKey::ArrowDown) => Some(0x28),
        Key::Named(NamedKey::F1) => Some(0x70),
        Key::Named(NamedKey::F2) => Some(0x71),
        Key::Named(NamedKey::F3) => Some(0x72),
        Key::Named(NamedKey::F4) => Some(0x73),
        Key::Named(NamedKey::F5) => Some(0x74),
        Key::Named(NamedKey::F6) => Some(0x75),
        Key::Named(NamedKey::F7) => Some(0x76),
        Key::Named(NamedKey::F8) => Some(0x77),
        Key::Named(NamedKey::F9) => Some(0x78),
        Key::Named(NamedKey::F10) => Some(0x79),
        Key::Named(NamedKey::F11) => Some(0x7A),
        Key::Named(NamedKey::F12) => Some(0x7B),
        _ => None,
    }
}
