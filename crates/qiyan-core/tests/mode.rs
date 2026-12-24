use qiyan_core::{
    Candidate, Engine, EngineCommand, EngineOutcome, EngineSnapshot, InputMode, Key, Modifiers,
    Session, SessionConfig,
};

#[derive(Default)]
struct EngineStub {
    text: String,
    calls: usize,
    revision: u64,
}
impl Engine for EngineStub {
    fn revision(&self) -> u64 {
        self.revision
    }
    fn character(&mut self, ch: char, _: Modifiers) -> EngineOutcome {
        self.calls += 1;
        self.text.push(ch);
        self.revision += 1;
        EngineOutcome::handled()
    }
    fn command(&mut self, command: EngineCommand) -> EngineOutcome {
        self.revision += 1;
        match command {
            EngineCommand::CommitRaw => EngineOutcome::committed(std::mem::take(&mut self.text)),
            EngineCommand::CommitCandidate => self.select(0),
            _ => {
                self.text.clear();
                EngineOutcome::handled()
            }
        }
    }
    fn select(&mut self, _: usize) -> EngineOutcome {
        self.text.clear();
        self.revision += 1;
        EngineOutcome::committed("你好")
    }
    fn snapshot(&self) -> EngineSnapshot {
        EngineSnapshot {
            preedit: self.text.clone(),
            candidates: if self.text.is_empty() {
                vec![]
            } else {
                vec![Candidate::new("你好")]
            },
        }
    }
}
fn session() -> Session<EngineStub> {
    Session::new(EngineStub::default(), 1, SessionConfig::default())
}
fn character(ch: char) -> Key {
    Key::Character {
        ch,
        modifiers: Modifiers::default(),
    }
}

#[test]
fn chinese_is_the_default_and_consumes_spelling() {
    let mut session = session();
    assert_eq!(session.mode(), InputMode::Chinese);
    assert!(session.handle(character('n')).handled);
    assert!(session.snapshot().is_some());
}
#[test]
fn english_passes_every_typing_key_without_calling_the_engine() {
    let mut session = session();
    session.handle(Key::ToggleMode);
    for key in [
        character('A'),
        Key::Digit(1),
        Key::Space,
        Key::Enter,
        Key::Backspace,
        Key::Escape,
        Key::PageNext,
    ] {
        assert!(!session.handle(key).handled);
    }
    assert_eq!(session.engine().calls, 0);
    assert!(session.snapshot().is_none());
}
#[test]
fn switching_commits_raw_spelling_and_rejects_old_candidate_clicks() {
    let mut session = session();
    for ch in "nihao".chars() {
        session.handle(character(ch));
    }
    let stamp = session.snapshot().unwrap().stamp;
    let outcome = session.handle(Key::ToggleMode);
    assert!(outcome.handled);
    assert_eq!(outcome.committed(), Some("nihao"));
    assert_eq!(session.mode(), InputMode::English);
    assert!(session.snapshot().is_none());
    assert!(session.select_stamped(stamp, 0).stale);
    session.handle(Key::ToggleMode);
    assert_eq!(session.mode(), InputMode::Chinese);
    assert!(session.handle(character('n')).handled);
}
#[test]
fn focus_invalidation_preserves_language_but_clears_composition() {
    let mut session = session();
    session.set_mode(InputMode::English);
    session.invalidate();
    assert_eq!(session.mode(), InputMode::English);
    assert!(!session.handle(character('n')).handled);
}
#[test]
fn repeated_shortcuts_are_consumed_without_mode_or_composition_changes() {
    let mut session = session();
    session.handle(character('n'));
    let before = session.snapshot();
    let revision = session.engine().revision;
    let calls = session.engine().calls;
    let outcome = session.handle(Key::Consume);
    assert!(outcome.handled);
    assert!(outcome.effects.is_empty());
    assert_eq!(session.snapshot(), before);
    assert_eq!(session.engine().revision, revision);
    assert_eq!(session.engine().calls, calls);
    session.set_mode(InputMode::English);
    let revision = session.engine().revision;
    assert!(session.handle(Key::Consume).handled);
    assert_eq!(session.mode(), InputMode::English);
    assert_eq!(session.engine().revision, revision);
}

#[test]
fn framework_commit_uses_the_candidate_and_same_mode_is_a_noop() {
    let mut session = session();
    session.handle(character('n'));
    assert!(!session.set_mode(InputMode::Chinese).handled);
    assert_eq!(session.commit().committed(), Some("你好"));
    assert!(!session.commit().handled);
}
