//! One standard input action. Hosts translate platform events into these and
//! never send raw key codes past this boundary.

/// Modifier state that changes what a character means to the engine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    /// Bare Shift plus a letter (the engine's local-mode entry).
    pub shift: bool,
}

/// A single input action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// A printable ASCII character. Non-ASCII input never reaches the engine.
    Character {
        ch: char,
        modifiers: Modifiers,
    },
    /// An ASCII punctuation key, subject to spelling and punctuation policy.
    Punctuation(char),
    Backspace,
    Space,
    Enter,
    Escape,
    /// A number-row key: `1`..=`9`, and `0` for the tenth row.
    Digit(u8),
    PagePrev,
    PageNext,
    CandidatePrev,
    CandidateNext,
    /// A repeated mode shortcut is consumed without toggling or inserting text.
    Consume,
    /// Explicit user gesture; never inferred from Shift plus a letter.
    ToggleMode,
}

impl Key {
    /// The page-local row this digit selects, if any.
    pub fn digit_row(digit: u8) -> Option<usize> {
        match digit {
            1..=9 => Some(usize::from(digit) - 1),
            0 => Some(9),
            _ => None,
        }
    }
}
