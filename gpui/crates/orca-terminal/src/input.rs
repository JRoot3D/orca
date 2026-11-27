/// Keyboard modifiers relevant to terminal input encoding.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// Encodes a key press as bytes for the PTY (xterm conventions).
/// `key` is a GPUI-style key name ("enter", "left", "a"); `key_char` is the produced text, if any.
pub fn encode_key(key: &str, key_char: Option<&str>, mods: Mods, app_cursor: bool) -> Option<Vec<u8>> {
    let modifier_param = 1 + (mods.shift as u8) + 2 * (mods.alt as u8) + 4 * (mods.ctrl as u8);
    let csi_mod = |final_byte: char| -> Vec<u8> {
        if modifier_param > 1 {
            format!("\x1b[1;{modifier_param}{final_byte}").into_bytes()
        } else if app_cursor {
            format!("\x1bO{final_byte}").into_bytes()
        } else {
            format!("\x1b[{final_byte}").into_bytes()
        }
    };
    let tilde = |code: u8| -> Vec<u8> {
        if modifier_param > 1 {
            format!("\x1b[{code};{modifier_param}~").into_bytes()
        } else {
            format!("\x1b[{code}~").into_bytes()
        }
    };
    let bytes = match key {
        // Shift+Enter as ESC CR is what agent TUIs (Claude Code, Codex) read as "insert newline".
        "enter" => if mods.alt || mods.shift { b"\x1b\r".to_vec() } else { b"\r".to_vec() },
        "tab" => if mods.shift { b"\x1b[Z".to_vec() } else { b"\t".to_vec() },
        "backspace" => match (mods.ctrl, mods.alt) {
            (true, _) => vec![0x17],
            (_, true) => b"\x1b\x7f".to_vec(),
            _ => vec![0x7f],
        },
        "escape" => vec![0x1b],
        "up" => csi_mod('A'),
        "down" => csi_mod('B'),
        "right" => csi_mod('C'),
        "left" => csi_mod('D'),
        "home" => csi_mod('H'),
        "end" => csi_mod('F'),
        "insert" => tilde(2),
        "delete" => tilde(3),
        "pageup" => tilde(5),
        "pagedown" => tilde(6),
        "f1" => b"\x1bOP".to_vec(),
        "f2" => b"\x1bOQ".to_vec(),
        "f3" => b"\x1bOR".to_vec(),
        "f4" => b"\x1bOS".to_vec(),
        "f5" => tilde(15),
        "f6" => tilde(17),
        "f7" => tilde(18),
        "f8" => tilde(19),
        "f9" => tilde(20),
        "f10" => tilde(21),
        "f11" => tilde(23),
        "f12" => tilde(24),
        "space" if mods.ctrl => vec![0],
        _ if mods.ctrl && key.chars().count() == 1 => {
            let c = key.chars().next()?.to_ascii_lowercase();
            let code = match c {
                'a'..='z' => c as u8 - b'a' + 1,
                '@' | '2' => 0,
                '[' | '3' => 0x1b,
                '\\' | '4' => 0x1c,
                ']' | '5' => 0x1d,
                '^' | '6' => 0x1e,
                '_' | '7' | '-' => 0x1f,
                '8' => 0x7f,
                _ => return None,
            };
            if mods.alt { vec![0x1b, code] } else { vec![code] }
        }
        _ => {
            let text = key_char.filter(|t| !t.is_empty()).map(str::to_string).or_else(|| {
                (key == "space").then(|| " ".to_string())
            })?;
            if mods.alt {
                let mut v = vec![0x1b];
                v.extend_from_slice(text.as_bytes());
                v
            } else {
                text.into_bytes()
            }
        }
    };
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_control_and_cursor_keys() {
        let ctrl = Mods { ctrl: true, ..Mods::default() };
        assert_eq!(encode_key("c", Some("c"), ctrl, false), Some(vec![3]));
        assert_eq!(encode_key("up", None, Mods::default(), false), Some(b"\x1b[A".to_vec()));
        assert_eq!(encode_key("up", None, Mods::default(), true), Some(b"\x1bOA".to_vec()));
        assert_eq!(encode_key("left", None, ctrl, true), Some(b"\x1b[1;5D".to_vec()));
        assert_eq!(encode_key("a", Some("A"), Mods { shift: true, ..Mods::default() }, false), Some(b"A".to_vec()));
        assert_eq!(encode_key("shift", None, Mods::default(), false), None);
        assert_eq!(encode_key("enter", None, Mods { shift: true, ..Mods::default() }, false), Some(b"\x1b\r".to_vec()));
    }
}
