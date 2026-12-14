//! Translation from AppKit key events to the platform-free input actions.
//!
//! Anything that carries Command, Control or Option is left to the application:
//! the input method must not swallow its shortcuts.

use objc2_app_kit::{NSEvent, NSEventModifierFlags};

use qiyan_core::{Key, Modifiers};

/// Key codes of the keys that have no character of their own.
const KEY_BACKSPACE: u16 = 51;
const KEY_RETURN: u16 = 36;
const KEY_KEYPAD_ENTER: u16 = 76;
const KEY_ESCAPE: u16 = 53;
const KEY_SPACE: u16 = 49;

/// The action an event stands for, if the input method should consider it.
pub fn action(event: &NSEvent) -> Option<Key> {
    let flags = event.modifierFlags();
    if flags.intersects(
        NSEventModifierFlags::Command
            | NSEventModifierFlags::Control
            | NSEventModifierFlags::Option,
    ) {
        return None;
    }

    match event.keyCode() {
        KEY_BACKSPACE => return Some(Key::Backspace),
        KEY_RETURN | KEY_KEYPAD_ENTER => return Some(Key::Enter),
        KEY_ESCAPE => return Some(Key::Escape),
        KEY_SPACE => return Some(Key::Space),
        _ => {}
    }

    let text = event.charactersIgnoringModifiers()?;
    let text = text.to_string();
    let ch = text.chars().next()?;
    let shift = flags.contains(NSEventModifierFlags::Shift);
    match ch {
        '1'..='9' => Some(Key::Digit(ch as u8 - b'0')),
        '0' => Some(Key::Digit(0)),
        '[' => Some(Key::PagePrev),
        ']' => Some(Key::PageNext),
        ' ' => Some(Key::Space),
        c if c.is_ascii() => Some(Key::Character {
            ch: c.to_ascii_lowercase(),
            modifiers: Modifiers { shift },
        }),
        _ => None,
    }
}
