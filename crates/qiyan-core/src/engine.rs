//! The boundary an input engine implements. Adapters translate their own API
//! into these calls; nothing above this trait knows which engine is used.

use crate::snapshot::Candidate;

/// An engine-level edit command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineCommand {
    Backspace,
    Cancel,
    /// Commit the composing text as typed.
    CommitRaw,
    /// Commit the current first candidate.
    CommitCandidate,
}

/// What one engine call produced.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EngineOutcome {
    /// The engine consumed the action.
    pub handled: bool,
    /// Text to insert into the target application.
    pub commit: Option<String>,
}

impl EngineOutcome {
    pub fn unhandled() -> Self {
        Self::default()
    }

    pub fn handled() -> Self {
        Self {
            handled: true,
            commit: None,
        }
    }

    pub fn committed(text: impl Into<String>) -> Self {
        Self {
            handled: true,
            commit: Some(text.into()),
        }
    }
}

/// The engine's composition, read as a value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EngineSnapshot {
    /// Text shown as marked text in the target application.
    pub preedit: String,
    pub candidates: Vec<Candidate>,
}

/// Composition, candidates, ranking and learning.
///
/// `revision` must change whenever a call may have changed the candidate list.
pub trait Engine {
    fn revision(&self) -> u64;
    fn character(&mut self, ch: char, modifiers: crate::key::Modifiers) -> EngineOutcome;
    /// Finish the current composition using the highlighted global candidate,
    /// then append the mark. Spelling symbols must remain composition input.
    fn punctuation(&mut self, _ch: char, _candidate: Option<usize>) -> EngineOutcome {
        EngineOutcome::unhandled()
    }
    /// Whether a symbol belongs to an engine-local input mode instead of navigation.
    fn takes_symbol(&self, _ch: char) -> bool {
        false
    }
    /// Live preference changes must preserve composition and candidate stamps.
    fn set_punctuation_mode(&mut self, _mode: crate::punctuation::PunctuationMode) {}
    fn punctuation_mode(&self) -> crate::punctuation::PunctuationMode {
        crate::punctuation::PunctuationMode::Chinese
    }
    fn command(&mut self, command: EngineCommand) -> EngineOutcome;
    /// Select a row of the engine's whole candidate list, not of a page.
    fn select(&mut self, index: usize) -> EngineOutcome;
    fn snapshot(&self) -> EngineSnapshot;
}
