//! Key-down mapping and bare-Shift gesture recognition. Shortcuts are never
//! converted into text, and Shift plus another key is not a language toggle.

use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
use qiyan_core::{Key, Modifiers};

const KEY_BACKSPACE: u16 = 51;
const KEY_RETURN: u16 = 36;
const KEY_KEYPAD_ENTER: u16 = 76;
const KEY_ESCAPE: u16 = 53;
const KEY_SPACE: u16 = 49;
const KEY_LEFT_SHIFT: u16 = 56;
const KEY_RIGHT_SHIFT: u16 = 60;

#[derive(Default)]
pub struct EventMapper {
    shift_down: bool,
    shift_tap: bool,
}

impl EventMapper {
    pub fn action(&mut self, event: &NSEvent) -> Option<Key> {
        let flags = event.modifierFlags();
        let shift = flags.contains(NSEventModifierFlags::Shift);
        let shortcut = flags.intersects(
            NSEventModifierFlags::Command
                | NSEventModifierFlags::Control
                | NSEventModifierFlags::Option,
        );
        match event.r#type() {
            NSEventType::FlagsChanged => self.modifiers(event.keyCode(), shift, shortcut),
            NSEventType::KeyDown => {
                self.shift_tap = false;
                self.shift_down = shift;
                if shortcut {
                    return None;
                }
                let text = event.characters().map(|text| text.to_string());
                key_down(event.keyCode(), text.as_deref(), shift)
            }
            _ => {
                self.shift_tap = false;
                None
            }
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn modifiers(&mut self, code: u16, shift: bool, shortcut: bool) -> Option<Key> {
        let is_shift = matches!(code, KEY_LEFT_SHIFT | KEY_RIGHT_SHIFT);
        let was_down = self.shift_down;
        self.shift_down = shift;
        if is_shift && shift && !was_down {
            self.shift_tap = !shortcut;
            None
        } else if is_shift && !shift && was_down {
            let toggle = self.shift_tap && !shortcut;
            self.shift_tap = false;
            toggle.then_some(Key::ToggleMode)
        } else {
            self.shift_tap = false;
            None
        }
    }
}

pub fn is_mouse_down(event: &NSEvent) -> bool {
    matches!(
        event.r#type(),
        NSEventType::LeftMouseDown | NSEventType::RightMouseDown | NSEventType::OtherMouseDown
    )
}

fn key_down(code: u16, text: Option<&str>, shift: bool) -> Option<Key> {
    match code {
        KEY_BACKSPACE => return Some(Key::Backspace),
        KEY_RETURN | KEY_KEYPAD_ENTER => return Some(Key::Enter),
        KEY_ESCAPE => return Some(Key::Escape),
        KEY_SPACE => return Some(Key::Space),
        _ => {}
    }
    match text?.chars().next()? {
        digit @ '1'..='9' => Some(Key::Digit(digit as u8 - b'0')),
        '0' => Some(Key::Digit(0)),
        '[' => Some(Key::PagePrev),
        ']' => Some(Key::PageNext),
        ' ' => Some(Key::Space),
        ch if ch.is_ascii_punctuation() => Some(Key::Punctuation(ch)),
        ch if ch.is_ascii() => Some(Key::Character {
            ch: ch.to_ascii_lowercase(),
            modifiers: Modifiers { shift },
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn either_shift_key_toggles_only_on_a_bare_release() {
        for code in [KEY_LEFT_SHIFT, KEY_RIGHT_SHIFT] {
            let mut mapper = EventMapper::default();
            assert_eq!(mapper.modifiers(code, true, false), None);
            assert_eq!(mapper.modifiers(code, false, false), Some(Key::ToggleMode));
            assert_eq!(mapper.modifiers(code, false, false), None);
        }
    }
    #[test]
    fn shortcuts_and_two_shift_keys_do_not_toggle() {
        let mut mapper = EventMapper::default();
        mapper.modifiers(KEY_LEFT_SHIFT, true, true);
        assert_eq!(mapper.modifiers(KEY_LEFT_SHIFT, false, false), None);
        mapper.modifiers(KEY_LEFT_SHIFT, true, false);
        mapper.modifiers(59, true, true);
        assert_eq!(mapper.modifiers(KEY_LEFT_SHIFT, false, false), None);
        mapper.modifiers(KEY_LEFT_SHIFT, true, false);
        mapper.modifiers(KEY_RIGHT_SHIFT, true, false);
        assert_eq!(mapper.modifiers(KEY_RIGHT_SHIFT, false, false), None);
    }
    #[test]
    fn focus_reset_does_not_turn_an_orphan_release_into_a_toggle() {
        let mut mapper = EventMapper::default();
        mapper.modifiers(KEY_LEFT_SHIFT, true, false);
        mapper.reset();
        assert_eq!(mapper.modifiers(KEY_LEFT_SHIFT, false, false), None);
    }
    #[test]
    fn special_keys_and_shifted_letters_keep_their_actions() {
        assert_eq!(key_down(KEY_SPACE, None, false), Some(Key::Space));
        assert_eq!(key_down(KEY_BACKSPACE, None, false), Some(Key::Backspace));
        assert_eq!(
            key_down(0, Some("A"), true),
            Some(Key::Character {
                ch: 'a',
                modifiers: Modifiers { shift: true }
            })
        );
        assert_eq!(key_down(0, Some("你"), false), None);
    }

    #[test]
    fn shifted_punctuation_is_not_a_digit_or_a_language_toggle() {
        for ch in "!@#$%^&*()?:<>\"{}".chars() {
            assert_eq!(
                key_down(0, Some(&ch.to_string()), true),
                Some(Key::Punctuation(ch))
            );
        }
        assert_eq!(key_down(33, Some("["), false), Some(Key::PagePrev));
        assert_eq!(key_down(30, Some("]"), false), Some(Key::PageNext));
    }
}
