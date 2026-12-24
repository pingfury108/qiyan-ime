//! The input session: it interprets an action, applies it through the engine,
//! and hands the host an ordered list of effects plus the new snapshot.

use crate::engine::{Engine, EngineCommand, EngineOutcome, EngineSnapshot};
use crate::key::Key;
use crate::mode::InputMode;
use crate::snapshot::{CandidateSnapshot, CandidateStamp, SessionId};

/// Session settings that belong to the product, not to the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionConfig {
    /// Rows per candidate page.
    pub page_size: u32,
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self { page_size: 6 }
    }
}

/// One thing the host must do to the target application, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Replace the marked text, or set it when there was none.
    SetMarked(String),
    /// Remove the marked text.
    ClearMarked,
    /// Insert committed text at the caret.
    Insert(String),
}

impl Effect {
    /// Whether this effect changes text in the target application.
    pub fn changes_text(&self) -> bool {
        !matches!(self, Effect::ClearMarked)
    }
}

/// The result of one action.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The session consumed the action; the host must not pass it on.
    pub handled: bool,
    /// Effects to apply in this order.
    pub effects: Vec<Effect>,
    /// The new candidate view, when it changed. `None` hides the candidate window.
    pub snapshot: Option<CandidateSnapshot>,
    /// A candidate action was rejected because its stamp was out of date.
    pub stale: bool,
}

impl Outcome {
    fn unhandled() -> Self {
        Self::default()
    }

    fn rejected() -> Self {
        Self {
            stale: true,
            ..Self::default()
        }
    }

    /// The committed text, if this outcome inserts any.
    pub fn committed(&self) -> Option<&str> {
        self.effects.iter().find_map(|effect| match effect {
            Effect::Insert(text) => Some(text.as_str()),
            _ => None,
        })
    }
}

/// Composition state seen by the interface, plus the product's paging state.
pub struct Session<E: Engine> {
    engine: E,
    id: SessionId,
    config: SessionConfig,
    mode: InputMode,
    page: u32,
    highlighted: usize,
    last_preedit: String,
    last_snapshot: Option<CandidateSnapshot>,
}

impl<E: Engine> Session<E> {
    pub fn new(engine: E, id: SessionId, config: SessionConfig) -> Self {
        Self {
            engine,
            id,
            config: SessionConfig {
                page_size: config.page_size.max(1),
            },
            mode: InputMode::Chinese,
            page: 0,
            highlighted: 0,
            last_preedit: String::new(),
            last_snapshot: None,
        }
    }

    pub fn id(&self) -> SessionId {
        self.id
    }

    pub fn engine(&self) -> &E {
        &self.engine
    }

    pub fn engine_mut(&mut self) -> &mut E {
        &mut self.engine
    }

    pub fn config(&self) -> SessionConfig {
        self.config
    }

    pub fn mode(&self) -> InputMode {
        self.mode
    }

    pub fn punctuation_mode(&self) -> crate::punctuation::PunctuationMode {
        self.engine.punctuation_mode()
    }

    pub fn set_punctuation_mode(&mut self, mode: crate::punctuation::PunctuationMode) {
        self.engine.set_punctuation_mode(mode);
    }

    /// A language switch commits pending spelling as raw text, so changing to
    /// English cannot silently erase what the user has already typed.
    pub fn set_mode(&mut self, mode: InputMode) -> Outcome {
        if self.mode == mode {
            return Outcome::unhandled();
        }
        let command = if self.last_preedit.is_empty() {
            EngineCommand::Cancel
        } else {
            EngineCommand::CommitRaw
        };
        let engine = self.engine.command(command);
        let outcome = self.finish(true, engine);
        self.mode = mode;
        self.reset_page();
        self.last_snapshot = None;
        outcome
    }

    /// Framework/client requests commit the highlighted candidate, unlike
    /// Enter, which explicitly commits the typed spelling.
    pub fn commit(&mut self) -> Outcome {
        if self.mode == InputMode::English || self.last_preedit.is_empty() {
            return Outcome::unhandled();
        }
        self.handle_space()
    }

    /// Change settings. Composition is dropped when the page size changes, so a
    /// later click cannot refer to rows measured under the old layout.
    pub fn set_config(&mut self, config: SessionConfig) -> Outcome {
        let page_size = config.page_size.max(1);
        if page_size == self.config.page_size {
            self.config = SessionConfig { page_size };
            return Outcome::unhandled();
        }
        self.config = SessionConfig { page_size };
        let engine = self.engine.command(EngineCommand::Cancel);
        let mut outcome = self.finish(true, engine);
        self.page = 0;
        self.highlighted = 0;
        outcome.snapshot = self.compose_snapshot();
        outcome
    }

    /// The current candidate view. `None` when there is nothing to show.
    pub fn snapshot(&self) -> Option<CandidateSnapshot> {
        let engine = self.engine.snapshot();
        self.view(&engine)
    }

    /// Apply one input action.
    pub fn handle(&mut self, key: Key) -> Outcome {
        if key == Key::Consume {
            return Outcome {
                handled: true,
                snapshot: self.snapshot(),
                ..Outcome::default()
            };
        }
        if self.mode == InputMode::English && key != Key::ToggleMode {
            return Outcome::unhandled();
        }
        let composing = !self.last_preedit.is_empty();
        let engine = match key {
            Key::Character { ch, modifiers } => {
                if !ch.is_ascii() {
                    return Outcome::unhandled();
                }
                if ch.is_ascii_punctuation() {
                    return self.handle_punctuation(ch);
                }
                self.engine.character(ch, modifiers)
            }
            Key::Punctuation(ch) => return self.handle_punctuation(ch),
            Key::Backspace => {
                if !composing {
                    return Outcome::unhandled();
                }
                self.engine.command(EngineCommand::Backspace)
            }
            Key::Escape => {
                if !composing {
                    return Outcome::unhandled();
                }
                self.engine.command(EngineCommand::Cancel)
            }
            Key::Enter => {
                if !composing {
                    return Outcome::unhandled();
                }
                self.engine.command(EngineCommand::CommitRaw)
            }
            Key::Space => return self.handle_space(),
            Key::Digit(digit) => return self.handle_digit(digit),
            Key::PagePrev => return self.turn_page(false),
            Key::PageNext => return self.turn_page(true),
            Key::CandidatePrev => return self.move_candidate(false),
            Key::CandidateNext => return self.move_candidate(true),
            Key::ToggleMode => return self.set_mode(self.mode.toggled()),
            Key::Consume => unreachable!("handled before language dispatch"),
        };
        if engine.handled && engine.commit.is_none() && !composing && self.last_preedit.is_empty() {
            // An engine that consumes a character without starting composition
            // or committing has nothing for the host to do.
        }
        let handled = engine.handled;
        let previous_preedit = self.last_preedit.clone();
        let mut outcome = self.finish(handled, engine);
        if !handled {
            return Outcome::unhandled();
        }
        if self.last_preedit != previous_preedit {
            self.reset_page();
        }
        self.clamp_page();
        outcome.snapshot = self.compose_snapshot();
        outcome
    }

    fn handle_punctuation(&mut self, ch: char) -> Outcome {
        if !ch.is_ascii_punctuation() {
            return Outcome::unhandled();
        }
        if !self.engine.takes_symbol(ch) && self.snapshot().is_some_and(|view| !view.is_empty()) {
            match ch {
                '-' | '[' => return self.turn_page(false),
                '=' | '+' | ']' => return self.turn_page(true),
                _ => {}
            }
        }
        let candidate = self
            .snapshot()
            .and_then(|view| view.highlighted.map(|row| self.page_offset() + row));
        let engine = self.engine.punctuation(ch, candidate);
        if !engine.handled {
            return Outcome::unhandled();
        }
        let mut outcome = self.finish(true, engine);
        self.clamp_page();
        outcome.snapshot = self.compose_snapshot();
        outcome
    }

    fn handle_space(&mut self) -> Outcome {
        let view = self.snapshot();
        let has_candidates = view.as_ref().is_some_and(|view| !view.is_empty());
        if has_candidates {
            let row = self.highlighted;
            return self.select_page_row(row);
        }
        if self.last_preedit.is_empty() {
            return Outcome::unhandled();
        }
        let engine = self.engine.command(EngineCommand::CommitCandidate);
        let mut outcome = self.finish(true, engine);
        self.reset_page();
        outcome.snapshot = self.compose_snapshot();
        outcome
    }

    fn handle_digit(&mut self, digit: u8) -> Outcome {
        let Some(row) = Key::digit_row(digit) else {
            return Outcome::unhandled();
        };
        let view = self.snapshot();
        let Some(view) = view else {
            return Outcome::unhandled();
        };
        if row >= view.candidates.len() {
            return Outcome::unhandled();
        }
        self.select_page_row(row)
    }

    /// Select a row of the current page and commit it.
    pub fn select_page_row(&mut self, row: usize) -> Outcome {
        let Some(view) = self.snapshot() else {
            return Outcome::unhandled();
        };
        if row >= view.candidates.len() {
            return Outcome::unhandled();
        }
        let index = self.page_offset() + row;
        self.select_index(index)
    }

    /// Select a row a rendered snapshot referred to. Rejected when the stamp no
    /// longer matches, so a click that lost a race cannot commit another row.
    pub fn select_stamped(&mut self, stamp: CandidateStamp, row: usize) -> Outcome {
        if !self.stamp_is_current(stamp) {
            return Outcome::rejected();
        }
        self.select_page_row(row)
    }

    /// Whether a stamp still describes the current view.
    pub fn stamp_is_current(&self, stamp: CandidateStamp) -> bool {
        if stamp.session != self.id || stamp.page != self.page {
            return false;
        }
        if stamp.revision != self.engine.revision() {
            return false;
        }
        self.last_snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.stamp == stamp)
    }

    /// Invalidate the session (focus lost, input source switched). The engine
    /// composition is cancelled so nothing leaks to the next client.
    pub fn invalidate(&mut self) -> Outcome {
        let engine = self.engine.command(EngineCommand::Cancel);
        let mut outcome = self.finish(true, engine);
        self.reset_page();
        self.last_snapshot = None;
        outcome.snapshot = None;
        outcome
    }

    fn select_index(&mut self, index: usize) -> Outcome {
        let engine = self.engine.select(index);
        let handled = engine.handled;
        let mut outcome = self.finish(handled, engine);
        if !handled {
            return outcome;
        }
        self.reset_page();
        outcome.handled = true;
        outcome.snapshot = self.compose_snapshot();
        outcome
    }

    fn turn_page(&mut self, forward: bool) -> Outcome {
        let Some(view) = self.snapshot() else {
            return Outcome::unhandled();
        };
        if view.is_empty() {
            return Outcome::unhandled();
        }
        let last = view.page_count - 1;
        let next = if forward {
            (self.page + 1).min(last)
        } else {
            self.page.saturating_sub(1)
        };
        if next == self.page {
            return Outcome {
                handled: true,
                snapshot: Some(view),
                ..Outcome::default()
            };
        }
        self.page = next;
        self.highlighted = 0;
        let snapshot = self.compose_snapshot();
        Outcome {
            handled: true,
            snapshot,
            ..Outcome::default()
        }
    }

    fn move_candidate(&mut self, forward: bool) -> Outcome {
        let Some(view) = self.snapshot().filter(|view| !view.is_empty()) else {
            return Outcome::unhandled();
        };
        let current = self.page_offset() + self.highlighted;
        let next = if forward {
            current.saturating_add(1).min(view.total - 1)
        } else {
            current.saturating_sub(1)
        };
        self.page = (next / self.config.page_size as usize) as u32;
        self.highlighted = next % self.config.page_size as usize;
        Outcome {
            handled: true,
            snapshot: self.compose_snapshot(),
            ..Outcome::default()
        }
    }

    fn page_offset(&self) -> usize {
        self.page as usize * self.config.page_size as usize
    }

    fn reset_page(&mut self) {
        self.page = 0;
        self.highlighted = 0;
    }

    fn clamp_page(&mut self) {
        let total = self.engine.snapshot().candidates.len();
        let pages = self.page_count(total);
        if self.page >= pages {
            self.page = pages - 1;
        }
        let rows = self.page_rows(total);
        if rows == 0 {
            self.highlighted = 0;
        } else if self.highlighted >= rows {
            self.highlighted = rows - 1;
        }
    }

    fn page_count(&self, total: usize) -> u32 {
        let size = self.config.page_size as usize;
        total.div_ceil(size).max(1) as u32
    }

    fn page_rows(&self, total: usize) -> usize {
        let offset = self.page_offset().min(total);
        (total - offset).min(self.config.page_size as usize)
    }

    /// Build effects from the engine result and remember the new preedit.
    fn finish(&mut self, handled: bool, engine: EngineOutcome) -> Outcome {
        let mut effects = Vec::new();
        let snapshot = self.engine.snapshot();
        if (engine.commit.is_some() || snapshot.preedit.is_empty()) && !self.last_preedit.is_empty()
        {
            effects.push(Effect::ClearMarked);
        }
        if let Some(text) = engine.commit {
            effects.push(Effect::Insert(text));
        } else if snapshot.preedit != self.last_preedit && !snapshot.preedit.is_empty() {
            effects.push(Effect::SetMarked(snapshot.preedit.clone()));
        }
        self.last_preedit = snapshot.preedit;
        self.last_snapshot = None;
        Outcome {
            handled,
            effects,
            snapshot: None,
            stale: false,
        }
    }

    fn view(&self, engine: &EngineSnapshot) -> Option<CandidateSnapshot> {
        if self.mode == InputMode::English {
            return None;
        }
        if engine.preedit.is_empty() && engine.candidates.is_empty() {
            return None;
        }
        let total = engine.candidates.len();
        let page = self.page.min(self.page_count(total) - 1);
        let offset = page as usize * self.config.page_size as usize;
        let rows = self
            .page_rows(total)
            .min(engine.candidates.len().saturating_sub(offset));
        let candidates = engine.candidates[offset..offset + rows].to_vec();
        let highlighted = if candidates.is_empty() {
            None
        } else {
            Some(self.highlighted.min(candidates.len() - 1))
        };
        Some(CandidateSnapshot {
            stamp: CandidateStamp {
                session: self.id,
                revision: self.engine.revision(),
                page,
            },
            preedit: engine.preedit.clone(),
            page,
            page_count: self.page_count(total),
            page_size: self.config.page_size,
            candidates,
            highlighted,
            total,
        })
    }

    fn compose_snapshot(&mut self) -> Option<CandidateSnapshot> {
        let engine = self.engine.snapshot();
        let snapshot = self.view(&engine);
        self.last_snapshot = snapshot.clone();
        snapshot
    }
}
