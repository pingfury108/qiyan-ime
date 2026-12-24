use qiyan_core::{
    Candidate, Effect, Engine, EngineCommand, EngineOutcome, EngineSnapshot, Key, Modifiers,
    Outcome, PunctuationMode, Session, SessionConfig,
};

/// A stand-in engine: letters compose, and every composition offers twelve rows
/// so paging, digit selection and stale stamps can be exercised without the real
/// engine.
#[derive(Default)]
struct FakeEngine {
    preedit: String,
    revision: u64,
    punctuation: PunctuationMode,
}

impl FakeEngine {
    fn candidates(&self) -> Vec<Candidate> {
        if self.preedit.is_empty() {
            return Vec::new();
        }
        (0..12)
            .map(|index| Candidate::new(format!("{}:{}", self.preedit, index)))
            .collect()
    }
}

impl Engine for FakeEngine {
    fn revision(&self) -> u64 {
        self.revision
    }

    fn character(&mut self, ch: char, _modifiers: Modifiers) -> EngineOutcome {
        self.preedit.push(ch);
        self.revision += 1;
        EngineOutcome::handled()
    }

    fn punctuation(&mut self, ch: char, candidate: Option<usize>) -> EngineOutcome {
        if ch == '\'' && !self.preedit.is_empty() {
            return self.character(ch, Modifiers::default());
        }
        if self.preedit.is_empty() && self.punctuation == PunctuationMode::English {
            return EngineOutcome::unhandled();
        }
        let mark = if self.punctuation == PunctuationMode::Chinese {
            match ch {
                ',' => "，".to_owned(),
                '[' => "【".to_owned(),
                ']' => "】".to_owned(),
                _ => ch.to_string(),
            }
        } else {
            ch.to_string()
        };
        let mut text = if self.preedit.is_empty() {
            String::new()
        } else {
            self.select(candidate.unwrap_or(0)).commit.unwrap()
        };
        text.push_str(&mark);
        EngineOutcome::committed(text)
    }
    fn set_punctuation_mode(&mut self, mode: PunctuationMode) {
        self.punctuation = mode;
    }
    fn punctuation_mode(&self) -> PunctuationMode {
        self.punctuation
    }

    fn command(&mut self, command: EngineCommand) -> EngineOutcome {
        match command {
            EngineCommand::Backspace => {
                if self.preedit.pop().is_some() {
                    self.revision += 1;
                }
                EngineOutcome::handled()
            }
            EngineCommand::Cancel => {
                if self.preedit.is_empty() {
                    return EngineOutcome::unhandled();
                }
                self.preedit.clear();
                self.revision += 1;
                EngineOutcome::handled()
            }
            EngineCommand::CommitRaw | EngineCommand::CommitCandidate => {
                let candidates = self.candidates();
                let text = match command {
                    EngineCommand::CommitRaw => std::mem::take(&mut self.preedit),
                    _ => {
                        self.preedit.clear();
                        candidates
                            .first()
                            .map(|candidate| candidate.text.clone())
                            .unwrap_or_default()
                    }
                };
                self.revision += 1;
                EngineOutcome::committed(text)
            }
        }
    }

    fn select(&mut self, index: usize) -> EngineOutcome {
        let candidates = self.candidates();
        let Some(candidate) = candidates.get(index) else {
            return EngineOutcome::unhandled();
        };
        let text = candidate.text.clone();
        self.preedit.clear();
        self.revision += 1;
        EngineOutcome::committed(text)
    }

    fn snapshot(&self) -> EngineSnapshot {
        EngineSnapshot {
            preedit: self.preedit.clone(),
            candidates: self.candidates(),
        }
    }
}

fn session() -> Session<FakeEngine> {
    Session::new(FakeEngine::default(), 7, SessionConfig { page_size: 6 })
}

fn type_letters(session: &mut Session<FakeEngine>, text: &str) -> Outcome {
    let mut last = Outcome::default();
    for ch in text.chars() {
        last = session.handle(Key::Character {
            ch,
            modifiers: Modifiers::default(),
        });
    }
    last
}

#[test]
fn typing_starts_composition_and_shows_the_first_page() {
    let mut session = session();
    let outcome = type_letters(&mut session, "nihao");

    assert!(outcome.handled);
    assert_eq!(outcome.effects, vec![Effect::SetMarked("nihao".to_owned())]);
    let snapshot = outcome.snapshot.expect("candidates shown");
    assert_eq!(snapshot.preedit, "nihao");
    assert_eq!(snapshot.total, 12);
    assert_eq!(snapshot.page_count, 2);
    assert_eq!(snapshot.candidates.len(), 6);
    assert_eq!(snapshot.highlighted, Some(0));
    assert_eq!(snapshot.stamp.session, 7);
}

#[test]
fn a_digit_selects_its_row_of_the_current_page() {
    let mut session = session();
    type_letters(&mut session, "ni");

    let outcome = session.handle(Key::Digit(3));

    assert!(outcome.handled);
    assert_eq!(outcome.committed(), Some("ni:2"));
    assert_eq!(
        outcome.effects,
        vec![Effect::ClearMarked, Effect::Insert("ni:2".to_owned())]
    );
    assert!(outcome.snapshot.is_none(), "composition ended");
}

#[test]
fn space_takes_the_highlighted_row() {
    let mut session = session();
    type_letters(&mut session, "ni");

    let outcome = session.handle(Key::Space);

    assert!(outcome.handled);
    assert_eq!(outcome.committed(), Some("ni:0"));
}

#[test]
fn digits_past_the_last_row_are_left_to_the_application() {
    let mut session = session();
    type_letters(&mut session, "ni");
    session.handle(Key::PageNext); // page 1 has rows 6..12, so row 6..10 exist

    assert!(!session.handle(Key::Digit(8)).handled);
}

#[test]
fn paging_remaps_digits_to_the_global_row() {
    let mut session = session();
    type_letters(&mut session, "ni");

    let outcome = session.handle(Key::PageNext);
    let snapshot = outcome.snapshot.expect("second page");
    assert_eq!(snapshot.page, 1);
    assert_eq!(snapshot.stamp.page, 1);
    assert_eq!(snapshot.candidates.len(), 6);
    assert_eq!(snapshot.candidates[0].text, "ni:6");

    let outcome = session.handle(Key::Digit(1));
    assert_eq!(outcome.committed(), Some("ni:6"));
}

#[test]
fn the_first_page_cannot_turn_back() {
    let mut session = session();
    type_letters(&mut session, "ni");

    let outcome = session.handle(Key::PagePrev);
    assert!(outcome.handled);
    assert_eq!(outcome.snapshot.unwrap().page, 0, "the view stays visible");
}

#[test]
fn a_click_only_applies_while_its_snapshot_is_current() {
    let mut session = session();
    let outcome = type_letters(&mut session, "ni");
    let stamp = outcome.snapshot.unwrap().stamp;

    let after = session.handle(Key::Character {
        ch: 'h',
        modifiers: Modifiers::default(),
    });
    assert!(after.snapshot.is_some());

    let rejected = session.select_stamped(stamp, 0);
    assert!(rejected.stale);
    assert!(!rejected.handled);
    assert!(rejected.committed().is_none());
}

#[test]
fn a_click_on_a_current_snapshot_commits_that_row() {
    let mut session = session();
    let outcome = type_letters(&mut session, "ni");
    let stamp = outcome.snapshot.unwrap().stamp;

    let selected = session.select_stamped(stamp, 1);
    assert!(!selected.stale);
    assert_eq!(selected.committed(), Some("ni:1"));
}

#[test]
fn a_click_after_paging_with_the_old_page_is_rejected() {
    let mut session = session();
    let outcome = type_letters(&mut session, "ni");
    let stamp = outcome.snapshot.unwrap().stamp;

    session.handle(Key::PageNext);
    let rejected = session.select_stamped(stamp, 0);
    assert!(rejected.stale);
}

#[test]
fn escape_drops_the_composition() {
    let mut session = session();
    type_letters(&mut session, "ni");

    let outcome = session.handle(Key::Escape);

    assert!(outcome.handled);
    assert_eq!(outcome.effects, vec![Effect::ClearMarked]);
    assert!(outcome.snapshot.is_none());
}

#[test]
fn backspace_edits_the_composition() {
    let mut session = session();
    type_letters(&mut session, "nih");

    let outcome = session.handle(Key::Backspace);

    assert!(outcome.handled);
    assert_eq!(outcome.effects, vec![Effect::SetMarked("ni".to_owned())]);
    assert_eq!(outcome.snapshot.unwrap().preedit, "ni");
}

#[test]
fn enter_commits_the_typed_text() {
    let mut session = session();
    type_letters(&mut session, "nihao");

    let outcome = session.handle(Key::Enter);

    assert_eq!(outcome.committed(), Some("nihao"));
    assert_eq!(
        outcome.effects,
        vec![Effect::ClearMarked, Effect::Insert("nihao".to_owned())]
    );
}

#[test]
fn keys_outside_a_composition_reach_the_application() {
    let mut session = session();

    for key in [
        Key::Backspace,
        Key::Escape,
        Key::Enter,
        Key::Space,
        Key::Digit(1),
    ] {
        let outcome = session.handle(key);
        assert!(!outcome.handled, "{key:?} must pass through");
        assert!(outcome.effects.is_empty());
    }
}

#[test]
fn non_ascii_characters_are_never_sent_to_the_engine() {
    let mut session = session();

    let outcome = session.handle(Key::Character {
        ch: '中',
        modifiers: Modifiers::default(),
    });

    assert!(!outcome.handled);
    assert!(session.engine().preedit.is_empty());
}

#[test]
fn invalidation_cancels_and_hides() {
    let mut session = session();
    type_letters(&mut session, "ni");

    let outcome = session.invalidate();

    assert_eq!(outcome.effects, vec![Effect::ClearMarked]);
    assert!(outcome.snapshot.is_none());
    assert!(session.snapshot().is_none());
}

#[test]
fn changing_the_page_size_drops_the_composition() {
    let mut session = session();
    type_letters(&mut session, "ni");

    let outcome = session.set_config(SessionConfig { page_size: 4 });

    assert!(outcome.snapshot.is_none());
    assert!(session.engine().preedit.is_empty());
    assert!(outcome.effects.contains(&Effect::ClearMarked));
}

#[test]
fn shrinking_candidates_keeps_the_page_in_range() {
    let mut session = session();
    type_letters(&mut session, "ni");
    session.handle(Key::PageNext);

    // Backspace leaves one letter, which still offers twelve rows; the page
    // therefore stays valid and rows still map to the right candidates.
    let outcome = session.handle(Key::Backspace);
    let snapshot = outcome.snapshot.expect("still composing");
    assert!(snapshot.page < snapshot.page_count);
}

#[test]
fn punctuation_uses_the_current_page_and_invalidates_the_old_candidate_stamp() {
    let mut session = session();
    type_letters(&mut session, "ni");
    session.handle(Key::PageNext);
    let stamp = session.snapshot().unwrap().stamp;
    let outcome = session.handle(Key::Punctuation(','));
    assert_eq!(
        outcome.effects,
        [Effect::ClearMarked, Effect::Insert("ni:6，".to_owned())]
    );
    assert!(outcome.snapshot.is_none());
    assert!(session.select_stamped(stamp, 0).stale);
}

#[test]
fn idle_brackets_use_punctuation_but_composing_brackets_keep_paging() {
    let mut session = session();
    assert_eq!(
        session.handle(Key::Punctuation('[')).committed(),
        Some("【")
    );
    assert_eq!(
        session.handle(Key::Punctuation(']')).committed(),
        Some("】")
    );
    type_letters(&mut session, "ni");
    assert!(session.handle(Key::PageNext).committed().is_none());
    assert_eq!(session.snapshot().unwrap().page, 1);
    assert!(session.handle(Key::PagePrev).committed().is_none());
    assert_eq!(session.snapshot().unwrap().page, 0);
}

#[test]
fn punctuation_preference_is_live_without_erasing_composition_or_mode() {
    let mut session = session();
    type_letters(&mut session, "ni");
    let view = session.snapshot().unwrap();
    session.set_punctuation_mode(PunctuationMode::English);
    assert_eq!(session.snapshot().unwrap(), view);
    assert!(session.stamp_is_current(view.stamp));
    assert_eq!(
        session.handle(Key::Punctuation(',')).committed(),
        Some("ni:0,")
    );
    session.handle(Key::ToggleMode);
    session.invalidate();
    assert_eq!(session.punctuation_mode(), PunctuationMode::English);
    assert!(!session.handle(Key::Punctuation(',')).handled);
}

#[test]
fn plus_equals_minus_and_legacy_brackets_page_without_text_effects() {
    for forward in ['=', '+', ']'] {
        let mut session = session();
        type_letters(&mut session, "ni");
        let revision = session.engine().revision;
        let outcome = session.handle(Key::Punctuation(forward));
        assert!(outcome.handled);
        assert!(outcome.effects.is_empty());
        assert_eq!(outcome.snapshot.unwrap().page, 1);
        assert_eq!(session.engine().revision, revision);
        for backward in ['-', '['] {
            let outcome = session.handle(Key::Punctuation(backward));
            assert!(outcome.handled);
            assert!(outcome.effects.is_empty());
            assert_eq!(outcome.snapshot.unwrap().page, 0);
        }
    }
}

#[test]
fn single_page_and_first_last_boundaries_are_consumed_without_hiding_or_wrapping() {
    let mut session = session();
    session.set_config(SessionConfig { page_size: 20 });
    type_letters(&mut session, "ni");
    for key in [
        Key::PagePrev,
        Key::PageNext,
        Key::Punctuation('-'),
        Key::Punctuation('+'),
    ] {
        let outcome = session.handle(key);
        assert!(outcome.handled);
        assert!(outcome.effects.is_empty());
        assert_eq!(outcome.snapshot.unwrap().page, 0);
    }
    session.set_config(SessionConfig { page_size: 5 });
    type_letters(&mut session, "ni");
    for _ in 0..5 {
        session.handle(Key::PageNext);
    }
    let outcome = session.handle(Key::PageNext);
    let view = outcome.snapshot.unwrap();
    assert_eq!(view.page, 2);
    assert_eq!(view.candidates.len(), 2);
    assert_eq!(view.highlighted, Some(0));
}

#[test]
fn arrows_walk_candidates_across_pages_and_space_commits_the_highlight() {
    let mut session = session();
    type_letters(&mut session, "ni");
    let revision = session.engine().revision;
    for _ in 0..6 {
        let outcome = session.handle(Key::CandidateNext);
        assert!(outcome.handled);
        assert!(outcome.effects.is_empty());
    }
    assert_eq!(session.snapshot().unwrap().page, 1);
    assert_eq!(session.snapshot().unwrap().highlighted, Some(0));
    session.handle(Key::CandidatePrev);
    assert_eq!(session.snapshot().unwrap().page, 0);
    assert_eq!(session.snapshot().unwrap().highlighted, Some(5));
    assert_eq!(session.engine().revision, revision);
    assert_eq!(session.handle(Key::Space).committed(), Some("ni:5"));
}

#[test]
fn candidate_edges_stop_and_page_turns_reset_highlight() {
    let mut session = session();
    type_letters(&mut session, "ni");
    assert!(session.handle(Key::CandidatePrev).handled);
    assert_eq!(session.snapshot().unwrap().highlighted, Some(0));
    for _ in 0..20 {
        session.handle(Key::CandidateNext);
    }
    assert_eq!(session.snapshot().unwrap().page, 1);
    assert_eq!(session.snapshot().unwrap().highlighted, Some(5));
    session.handle(Key::PagePrev);
    assert_eq!(session.snapshot().unwrap().highlighted, Some(0));
}

#[test]
fn editing_after_navigation_returns_to_the_first_candidate() {
    let mut session = session();
    type_letters(&mut session, "ni");
    session.handle(Key::PageNext);
    session.handle(Key::CandidateNext);
    type_letters(&mut session, "h");
    assert_eq!(session.snapshot().unwrap().page, 0);
    assert_eq!(session.snapshot().unwrap().highlighted, Some(0));
    session.handle(Key::PageNext);
    session.handle(Key::Backspace);
    assert_eq!(session.snapshot().unwrap().page, 0);
}

#[test]
fn idle_and_english_navigation_reaches_the_application() {
    let mut session = session();
    for mode in [
        qiyan_core::InputMode::Chinese,
        qiyan_core::InputMode::English,
    ] {
        session.set_mode(mode);
        for key in [
            Key::PagePrev,
            Key::PageNext,
            Key::CandidatePrev,
            Key::CandidateNext,
        ] {
            assert!(!session.handle(key).handled);
        }
        if mode == qiyan_core::InputMode::English {
            for ch in "-=+".chars() {
                assert!(!session.handle(Key::Punctuation(ch)).handled);
            }
        }
    }
}

#[test]
fn candidate_navigation_still_uses_page_local_numbers_and_rejects_old_page_clicks() {
    let mut session = session();
    type_letters(&mut session, "ni");
    let stamp = session.snapshot().unwrap().stamp;
    session.handle(Key::Punctuation('+'));
    session.handle(Key::CandidateNext);
    assert!(session.select_stamped(stamp, 0).stale);
    assert_eq!(session.handle(Key::Digit(1)).committed(), Some("ni:6"));
}

#[test]
fn direct_character_callers_share_the_punctuation_boundary() {
    let mut session = session();
    assert_eq!(
        session
            .handle(Key::Character {
                ch: ',',
                modifiers: Modifiers::default()
            })
            .committed(),
        Some("，")
    );
    assert!(!session.handle(Key::Punctuation('。')).handled);
    assert!(!session.handle(Key::Punctuation('a')).handled);
}
