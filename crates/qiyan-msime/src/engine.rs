use msime_engine::{Command, KeyResult, Session as EngineSession};
use qiyan_core::{
    Candidate, Engine, EngineCommand, EngineOutcome, EngineSnapshot, Modifiers, PunctuationMode,
};

/// An MSIME composition driven through `qiyan_core::Engine`.
pub struct MsimeSession {
    session: EngineSession,
    punctuation_mode: PunctuationMode,
}

impl MsimeSession {
    pub fn new(session: EngineSession) -> Self {
        Self {
            session,
            punctuation_mode: PunctuationMode::Chinese,
        }
    }

    pub fn inner(&self) -> &EngineSession {
        &self.session
    }

    fn outcome(result: KeyResult) -> EngineOutcome {
        EngineOutcome {
            handled: result.handled,
            commit: result.commit,
        }
    }
}

impl Engine for MsimeSession {
    fn revision(&self) -> u64 {
        self.session.candidate_revision()
    }

    fn character(&mut self, ch: char, modifiers: Modifiers) -> EngineOutcome {
        if !ch.is_ascii() {
            return EngineOutcome::unhandled();
        }
        Self::outcome(self.session.character(ch as u8, modifiers.shift))
    }

    fn punctuation(&mut self, ch: char, candidate: Option<usize>) -> EngineOutcome {
        if !ch.is_ascii_punctuation() {
            return EngineOutcome::unhandled();
        }
        let snapshot = self.session.display_snapshot();
        // Let the engine decide which symbols belong to the current spelling,
        // including URL/local modes, apostrophe boundaries and Microsoft ;.
        if snapshot.spelling_symbols.contains(ch)
            || (!snapshot.preedit.is_empty() && matches!(ch, '\'' | ';'))
        {
            let result = self.session.character(ch as u8, false);
            if result.handled || ch == '\'' {
                return Self::outcome(result);
            }
        }
        // finish(), unlike select(), includes any unconverted remainder.
        let mut text = if snapshot.preedit.is_empty() {
            String::new()
        } else {
            self.session
                .finish(candidate.unwrap_or(0))
                .commit
                .unwrap_or_default()
        };
        let mark = self.session.punctuation(ch as u8);
        if !mark.handled && text.is_empty() {
            return EngineOutcome::unhandled();
        }
        if mark.handled {
            text.push_str(mark.commit.as_deref().unwrap_or_default());
        } else {
            text.push(ch);
        }
        EngineOutcome::committed(text)
    }

    fn takes_symbol(&self, ch: char) -> bool {
        let snapshot = self.session.display_snapshot();
        snapshot.spelling_symbols.contains(ch)
            || snapshot.local_mode != msime_engine::LocalInputMode::None
    }

    fn set_punctuation_mode(&mut self, mode: PunctuationMode) {
        self.session
            .set_chinese_punctuation_enabled(mode == PunctuationMode::Chinese);
        self.punctuation_mode = mode;
    }

    fn punctuation_mode(&self) -> PunctuationMode {
        self.punctuation_mode
    }

    fn command(&mut self, command: EngineCommand) -> EngineOutcome {
        let command = match command {
            EngineCommand::Backspace => Command::Backspace,
            EngineCommand::Cancel => Command::Cancel,
            EngineCommand::CommitRaw => Command::CommitRaw,
            EngineCommand::CommitCandidate => Command::CommitCandidate,
        };
        Self::outcome(self.session.command(command))
    }

    fn select(&mut self, index: usize) -> EngineOutcome {
        Self::outcome(self.session.select(index))
    }

    fn snapshot(&self) -> EngineSnapshot {
        let snapshot = self.session.display_snapshot();
        let candidates = snapshot
            .candidates
            .iter()
            .enumerate()
            .map(|(index, item)| Candidate {
                text: item.word.to_string(),
                annotation: snapshot
                    .candidate_annotations
                    .get(index)
                    .cloned()
                    .unwrap_or_default(),
            })
            .collect();
        EngineSnapshot {
            preedit: snapshot.preedit,
            candidates,
        }
    }
}
