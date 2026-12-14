use msime_engine::{Command, KeyResult, Session as EngineSession};
use qiyan_core::{Candidate, Engine, EngineCommand, EngineOutcome, EngineSnapshot, Modifiers};

/// An MSIME composition driven through `qiyan_core::Engine`.
pub struct MsimeSession {
    session: EngineSession,
}

impl MsimeSession {
    pub fn new(session: EngineSession) -> Self {
        Self { session }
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
