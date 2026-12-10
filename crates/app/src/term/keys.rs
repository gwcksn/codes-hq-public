//! GPUI key presses to terminal input. Printable text does NOT go through
//! here: it arrives through the input handler, which keeps keyboard layouts,
//! dead keys and IMEs working. This handles special keys and chords.
//! Based on Sheprd's `key_input` (Apache-2.0, see THIRD_PARTY.md).

use gpui::{KeyDownEvent, Keystroke};
use sheprd_protocol::{ClientKeyCode, ClientKeyKind, ClientPaneInputEvent};

/// What the terminal view does with a key press.
#[derive(Debug, PartialEq, Eq)]
pub enum KeyAction {
    Copy,
    Paste,
    ScrollPageUp,
    ScrollPageDown,
    ScrollTop,
    ScrollBottom,
    Send(ClientPaneInputEvent),
    /// Bytes as they are (Shift+Enter when the program doesn't speak the
    /// kitty keyboard protocol).
    Raw(Vec<u8>),
    /// Not ours: let it become text.
    Text,
}

pub fn action(event: &KeyDownEvent, kitty_keyboard: u8) -> KeyAction {
    let k = &event.keystroke;
    let m = k.modifiers;
    match (m.control, m.shift, m.alt, k.key.as_str()) {
        (true, true, false, "c") => return KeyAction::Copy,
        (true, true, false, "v") | (false, true, false, "insert") => return KeyAction::Paste,
        (false, true, false, "pageup") => return KeyAction::ScrollPageUp,
        (false, true, false, "pagedown") => return KeyAction::ScrollPageDown,
        (false, true, false, "home") => return KeyAction::ScrollTop,
        (false, true, false, "end") => return KeyAction::ScrollBottom,
        // Claude Code reads ESC CR as "new line" when the terminal can't
        // report Shift+Enter itself.
        (false, true, false, "enter") if kitty_keyboard == 0 => return KeyAction::Raw(b"\x1b\r".to_vec()),
        _ => {}
    }
    // Windows-style AltGr typing (Ctrl+Alt + a character) stays text.
    if event.prefer_character_input && m.control && m.alt && k.key_char.is_some() {
        return KeyAction::Text;
    }
    match key_code(k) {
        Some(code) => KeyAction::Send(ClientPaneInputEvent::Key {
            code,
            modifiers: u8::from(m.shift) | (u8::from(m.control) << 1) | (u8::from(m.alt) << 2),
            kind: if event.is_held { ClientKeyKind::Repeat } else { ClientKeyKind::Press },
            repeat_count: 1,
            shifted_codepoint: None,
            generated_text: None,
            tracks_release: false,
            physical_key_id: None,
            windows_record: None,
        }),
        None => KeyAction::Text,
    }
}

fn key_code(key: &Keystroke) -> Option<ClientKeyCode> {
    use ClientKeyCode::*;
    let m = key.modifiers;
    if m.platform {
        return None;
    }
    Some(match key.key.as_str() {
        "enter" => Enter,
        "backspace" | "back" => Backspace,
        "escape" => Esc,
        "tab" if m.shift => BackTab,
        "tab" => Tab,
        "up" => Up,
        "down" => Down,
        "left" => Left,
        "right" => Right,
        "home" => Home,
        "end" => End,
        "pageup" => PageUp,
        "pagedown" => PageDown,
        "delete" => Delete,
        "insert" => Insert,
        name if name.len() > 1 && name.starts_with('f') && name[1..].parse::<u8>().is_ok_and(|n| (1..=24).contains(&n)) => {
            F(name[1..].parse().ok()?)
        }
        "space" if m.control || m.alt => Char(' '),
        name if m.control && name.chars().count() == 1 => Char(name.chars().next()?),
        // Alt+letter sends ESC + letter (Claude Code: Alt+B / Alt+F word moves).
        name if m.alt && name.chars().count() == 1 => {
            let ch = name.chars().next()?;
            Char(if m.shift { ch.to_ascii_uppercase() } else { ch })
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Modifiers;

    fn press(key: &str, m: Modifiers, ch: Option<&str>) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke { modifiers: m, key: key.into(), key_char: ch.map(String::from) },
            is_held: false,
            prefer_character_input: false,
        }
    }

    fn code(a: KeyAction) -> (ClientKeyCode, u8) {
        match a {
            KeyAction::Send(ClientPaneInputEvent::Key { code, modifiers, .. }) => (code, modifiers),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn plain_letters_are_text() {
        assert_eq!(action(&press("a", Modifiers::default(), Some("a")), 0), KeyAction::Text);
        assert_eq!(action(&press("a", Modifiers::shift(), Some("A")), 0), KeyAction::Text);
    }

    #[test]
    fn keys_claude_code_uses() {
        let none = Modifiers::default();
        assert_eq!(code(action(&press("enter", none, None), 0)), (ClientKeyCode::Enter, 0));
        assert_eq!(code(action(&press("escape", none, None), 0)), (ClientKeyCode::Esc, 0));
        assert_eq!(code(action(&press("up", none, None), 0)), (ClientKeyCode::Up, 0));
        assert_eq!(code(action(&press("c", Modifiers::control(), Some("c")), 0)), (ClientKeyCode::Char('c'), 2));
        assert_eq!(code(action(&press("r", Modifiers::control(), Some("r")), 0)), (ClientKeyCode::Char('r'), 2));
        assert_eq!(code(action(&press("tab", Modifiers::shift(), None), 0)), (ClientKeyCode::BackTab, 1));
        assert_eq!(code(action(&press("b", Modifiers::alt(), Some("b")), 0)), (ClientKeyCode::Char('b'), 4));
    }

    #[test]
    fn shift_enter_without_kitty_is_esc_cr() {
        assert_eq!(action(&press("enter", Modifiers::shift(), None), 0), KeyAction::Raw(b"\x1b\r".to_vec()));
        // With the kitty protocol on, the encoder reports Shift+Enter itself.
        assert_eq!(code(action(&press("enter", Modifiers::shift(), None), 1)), (ClientKeyCode::Enter, 1));
    }

    #[test]
    fn terminal_shortcuts() {
        let cs = Modifiers { control: true, shift: true, ..Default::default() };
        assert_eq!(action(&press("c", cs, None), 0), KeyAction::Copy);
        assert_eq!(action(&press("v", cs, None), 0), KeyAction::Paste);
        assert_eq!(action(&press("insert", Modifiers::shift(), None), 0), KeyAction::Paste);
        assert_eq!(action(&press("pageup", Modifiers::shift(), None), 0), KeyAction::ScrollPageUp);
    }

    #[test]
    fn super_key_is_left_to_the_desktop() {
        assert_eq!(action(&press("q", Modifiers::command(), None), 0), KeyAction::Text);
    }
}
