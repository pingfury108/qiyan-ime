//! Synthetic NSEvents and an Objective-C text client exercise the production
//! key mapper, real engine and text-effect calls. No events are posted to apps,
//! no input source is selected, and all learning/cache data stays in a TempDir.

use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
use objc2_foundation::{NSNotFound, NSObject, NSPoint, NSRange, NSRect, NSSize, NSString};
use qiyan_core::{InputMode, Key, Outcome, PunctuationMode, Session, SessionConfig};
use qiyan_macos::{keys::EventMapper, text_client};
use qiyan_msime::{MsimeConfig, MsimeRuntime, MsimeSession};
use std::cell::RefCell;
use std::path::PathBuf;

#[derive(Default)]
struct Record {
    marked: String,
    inserted: Vec<String>,
    selections: Vec<NSRange>,
    replacements: Vec<NSRange>,
    probes: Vec<usize>,
    zero_attributes_rect: bool,
    fallback_probe: Option<NSRange>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "QiyanInputPipelineProbe"]
    #[ivars = RefCell<Record>]
    struct ProbeClient;
    unsafe impl NSObjectProtocol for ProbeClient {}
    impl ProbeClient {
        #[unsafe(method(setMarkedText:selectionRange:replacementRange:))]
        fn mark(&self, text: &NSString, selection: NSRange, replacement: NSRange) {
            let mut record = self.ivars().borrow_mut();
            record.marked = text.to_string(); record.selections.push(selection); record.replacements.push(replacement);
        }
        #[unsafe(method(insertText:replacementRange:))]
        fn insert(&self, text: &NSString, replacement: NSRange) {
            let mut record = self.ivars().borrow_mut();
            record.inserted.push(text.to_string()); record.replacements.push(replacement);
        }
        #[unsafe(method_id(attributesForCharacterIndex:lineHeightRectangle:))]
        fn attributes(&self, index: usize, rect: *mut NSRect) -> Option<Retained<NSObject>> {
            let mut record = self.ivars().borrow_mut(); record.probes.push(index);
            if let Some(rect) = unsafe { rect.as_mut() } {
                *rect = if record.zero_attributes_rect { NSRect::default() } else { caret() };
            }
            None
        }
        #[unsafe(method(selectedRange))]
        fn selection(&self) -> NSRange { NSRange::new(3, 0) }
        #[unsafe(method(firstRectForCharacterRange:actualRange:))]
        fn first_rect(&self, range: NSRange, actual: *mut NSRange) -> NSRect {
            self.ivars().borrow_mut().fallback_probe = Some(range);
            if let Some(actual) = unsafe { actual.as_mut() } { *actual = range; }
            caret()
        }
    }
);
define_class!(
    #[unsafe(super(NSObject))]
    #[name = "QiyanMarkOnlyProbe"]
    #[ivars = std::cell::Cell<usize>]
    struct MarkOnlyClient;
    unsafe impl NSObjectProtocol for MarkOnlyClient {}
    impl MarkOnlyClient {
        #[unsafe(method(setMarkedText:selectionRange:replacementRange:))]
        fn mark(&self, _text: &NSString, _selection: NSRange, _replacement: NSRange) {
            self.ivars().set(self.ivars().get() + 1);
        }
    }
);

fn caret() -> NSRect {
    NSRect::new(NSPoint::new(100.0, 200.0), NSSize::new(1.0, 18.0))
}
fn client() -> Retained<ProbeClient> {
    let this = ProbeClient::alloc().set_ivars(RefCell::new(Record::default()));
    unsafe { msg_send![super(this), init] }
}
fn event(
    kind: NSEventType,
    text: &str,
    code: u16,
    flags: NSEventModifierFlags,
) -> Retained<NSEvent> {
    NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        kind, NSPoint::default(), flags, 0.0, 0, None, &NSString::from_str(text), &NSString::from_str(text), false, code,
    ).expect("synthetic event")
}
fn dispatch(
    session: &mut Session<MsimeSession>,
    mapper: &mut EventMapper,
    client: &ProbeClient,
    event: &NSEvent,
) -> Outcome {
    let Some(key) = mapper.action(event) else {
        return Outcome::default();
    };
    let outcome = session.handle(key);
    if outcome.handled {
        assert!(text_client::apply(client, &outcome.effects));
    }
    outcome
}
fn type_text(
    session: &mut Session<MsimeSession>,
    mapper: &mut EventMapper,
    client: &ProbeClient,
    text: &str,
) {
    for ch in text.chars() {
        assert!(
            dispatch(
                session,
                mapper,
                client,
                &event(
                    NSEventType::KeyDown,
                    &ch.to_string(),
                    0,
                    NSEventModifierFlags::empty()
                )
            )
            .handled
        );
    }
}
fn shift(session: &mut Session<MsimeSession>, mapper: &mut EventMapper, client: &ProbeClient) {
    assert!(
        !dispatch(
            session,
            mapper,
            client,
            &event(
                NSEventType::FlagsChanged,
                "",
                56,
                NSEventModifierFlags::Shift
            )
        )
        .handled
    );
    assert!(
        dispatch(
            session,
            mapper,
            client,
            &event(
                NSEventType::FlagsChanged,
                "",
                56,
                NSEventModifierFlags::empty()
            )
        )
        .handled
    );
}
fn with_session(test: impl FnOnce(&mut Session<MsimeSession>)) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned();
    let resources = std::env::var_os("QIYAN_MSIME_RESOURCES")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("data/msime-dictionary"));
    if !resources.exists() && std::env::var_os("QIYAN_MSIME_RESOURCES").is_none() {
        eprintln!("skipped real-engine pipeline: run fetch-dict or set QIYAN_MSIME_RESOURCES");
        return;
    }
    let resources = if resources.is_absolute() {
        resources
    } else {
        root.join(resources)
    }
    .canonicalize()
    .expect("dictionary directory");
    let directory = tempfile::tempdir().unwrap();
    let runtime = MsimeRuntime::prepare(&MsimeConfig::new(directory.path(), resources)).unwrap();
    let mut session = Session::new(runtime.session().unwrap(), 1, SessionConfig::default());
    test(&mut session);
}

#[test]
fn native_keys_produce_marked_text_candidates_and_a_chinese_commit() {
    with_session(|session| {
        let client = client();
        let mut mapper = EventMapper::default();
        type_text(session, &mut mapper, &client, "nihao");
        assert!(!client.ivars().borrow().marked.is_empty());
        assert!(session
            .snapshot()
            .unwrap()
            .candidates
            .iter()
            .any(|candidate| candidate.text == "你好"));
        assert_eq!(text_client::caret_rect(&client), Some(caret()));
        assert_eq!(client.ivars().borrow().probes, vec![0]);
        let outcome = dispatch(
            session,
            &mut mapper,
            &client,
            &event(NSEventType::KeyDown, " ", 49, NSEventModifierFlags::empty()),
        );
        assert_eq!(outcome.committed(), Some("你好"));
        let record = client.ivars().borrow();
        assert!(record.marked.is_empty());
        assert_eq!(record.inserted, vec!["你好"]);
        assert!(record
            .replacements
            .iter()
            .all(|range| range.location == NSNotFound as usize && range.length == 0));
    });
}
#[test]
fn native_numeric_selection_commits_an_emoji_and_clears_marked_text() {
    with_session(|session| {
        let client = client();
        let mut mapper = EventMapper::default();
        type_text(session, &mut mapper, &client, "kaixin");
        let view = session.snapshot().unwrap();
        assert_eq!(view.candidates[0].text, "开心");
        let row = view
            .candidates
            .iter()
            .position(|candidate| candidate.text == "😄")
            .unwrap();
        let digit = (row + 1).to_string();
        let outcome = dispatch(
            session,
            &mut mapper,
            &client,
            &event(
                NSEventType::KeyDown,
                &digit,
                18,
                NSEventModifierFlags::empty(),
            ),
        );
        assert_eq!(outcome.committed(), Some("😄"));
        let record = client.ivars().borrow();
        assert!(record.marked.is_empty());
        assert_eq!(record.inserted, ["😄"]);
    });
}

#[test]
fn native_text_effects_preserve_complete_emoji_sequences_and_utf16_ranges() {
    for emoji in ["😄", "❤️", "👍🏽", "🇨🇳", "👨‍👩‍👧‍👦"] {
        let client = client();
        assert!(text_client::apply(
            &client,
            &[
                qiyan_core::Effect::SetMarked(emoji.to_owned()),
                qiyan_core::Effect::ClearMarked,
                qiyan_core::Effect::Insert(emoji.to_owned()),
            ]
        ));
        let record = client.ivars().borrow();
        assert_eq!(
            record.selections[0],
            NSRange::new(emoji.encode_utf16().count(), 0)
        );
        assert_eq!(record.inserted, [emoji]);
        assert!(record.marked.is_empty());
    }
}

#[test]
fn shift_commits_pending_spelling_then_english_is_passed_through() {
    with_session(|session| {
        let client = client();
        let mut mapper = EventMapper::default();
        type_text(session, &mut mapper, &client, "ni");
        shift(session, &mut mapper, &client);
        assert_eq!(session.mode(), InputMode::English);
        assert_eq!(client.ivars().borrow().inserted, vec!["ni"]);
        for (text, code, flags) in [
            ("A", 0, NSEventModifierFlags::Shift),
            (" ", 49, NSEventModifierFlags::empty()),
            ("1", 18, NSEventModifierFlags::empty()),
        ] {
            assert!(
                !dispatch(
                    session,
                    &mut mapper,
                    &client,
                    &event(NSEventType::KeyDown, text, code, flags)
                )
                .handled
            );
        }
        shift(session, &mut mapper, &client);
        assert_eq!(session.mode(), InputMode::Chinese);
        type_text(session, &mut mapper, &client, "nihao");
        assert!(
            dispatch(
                session,
                &mut mapper,
                &client,
                &event(NSEventType::KeyDown, "1", 18, NSEventModifierFlags::empty())
            )
            .handled
        );
        assert_eq!(client.ivars().borrow().inserted, vec!["ni", "你好"]);
    });
}
#[test]
fn shortcuts_and_shifted_characters_do_not_toggle_the_language() {
    with_session(|session| {
        let client = client();
        let mut mapper = EventMapper::default();
        let before = session.engine().inner().candidate_revision();
        assert!(
            !dispatch(
                session,
                &mut mapper,
                &client,
                &event(NSEventType::KeyDown, "a", 0, NSEventModifierFlags::Command)
            )
            .handled
        );
        assert_eq!(session.engine().inner().candidate_revision(), before);
        assert!(mapper
            .action(&event(
                NSEventType::FlagsChanged,
                "",
                56,
                NSEventModifierFlags::Shift
            ))
            .is_none());
        mapper.action(&event(
            NSEventType::KeyDown,
            "A",
            0,
            NSEventModifierFlags::Shift,
        ));
        assert!(mapper
            .action(&event(
                NSEventType::FlagsChanged,
                "",
                56,
                NSEventModifierFlags::empty()
            ))
            .is_none());
        assert_eq!(session.mode(), InputMode::Chinese);
    });
}
#[test]
fn backspace_escape_and_focus_loss_do_not_leave_marked_text() {
    with_session(|session| {
        let client = client();
        let mut mapper = EventMapper::default();
        type_text(session, &mut mapper, &client, "niha");
        dispatch(
            session,
            &mut mapper,
            &client,
            &event(NSEventType::KeyDown, "", 51, NSEventModifierFlags::empty()),
        );
        assert_eq!(
            session.engine().inner().display_snapshot().editing_text,
            "nih"
        );
        dispatch(
            session,
            &mut mapper,
            &client,
            &event(NSEventType::KeyDown, "", 53, NSEventModifierFlags::empty()),
        );
        assert!(client.ivars().borrow().marked.is_empty());
        assert!(session.snapshot().is_none());
        type_text(session, &mut mapper, &client, "ni");
        text_client::apply(&client, &session.invalidate().effects);
        assert!(client.ivars().borrow().marked.is_empty());
        assert!(client.ivars().borrow().inserted.is_empty());
    });
}
#[test]
fn caret_fallback_uses_a_valid_selection_and_unsupported_clients_are_safe() {
    let client = client();
    client.ivars().borrow_mut().zero_attributes_rect = true;
    assert_eq!(text_client::caret_rect(&client), Some(caret()));
    assert_eq!(
        client.ivars().borrow().fallback_probe,
        Some(NSRange::new(3, 0))
    );
    let plain = NSObject::new();
    assert!(text_client::caret_rect(&plain).is_none());
    assert!(!text_client::apply(
        &plain,
        &[qiyan_core::Effect::SetMarked("fixed test text".to_owned())]
    ));
}
#[test]
fn unsupported_commit_is_rejected_before_any_partial_mark_update() {
    let this = MarkOnlyClient::alloc().set_ivars(std::cell::Cell::new(0));
    let client: Retained<MarkOnlyClient> = unsafe { msg_send![super(this), init] };
    assert!(!text_client::apply(
        &client,
        &[
            qiyan_core::Effect::SetMarked("fixed test spelling".to_owned()),
            qiyan_core::Effect::Insert("fixed test commit".to_owned()),
        ]
    ));
    assert_eq!(client.ivars().get(), 0);
}

#[test]
fn punctuation_commits_through_the_native_client_with_the_correct_replacement_range() {
    with_session(|session| {
        let client = client();
        let mut mapper = EventMapper::default();
        for (mode, text) in [
            (PunctuationMode::Chinese, "你好，"),
            (PunctuationMode::English, "你好,"),
        ] {
            session.set_punctuation_mode(mode);
            type_text(session, &mut mapper, &client, "nihao");
            let outcome = dispatch(
                session,
                &mut mapper,
                &client,
                &event(NSEventType::KeyDown, ",", 43, NSEventModifierFlags::empty()),
            );
            assert!(outcome.handled);
            assert_eq!(outcome.committed(), Some(text));
            assert!(session.snapshot().is_none());
            assert!(client.ivars().borrow().marked.is_empty());
        }
        let record = client.ivars().borrow();
        assert_eq!(record.inserted, ["你好，", "你好,"]);
        assert!(record
            .replacements
            .iter()
            .all(|range| *range == NSRange::new(NSNotFound as usize, 0)));
    });
}

#[test]
fn native_shifted_symbols_use_effective_characters_and_shortcuts_are_untouched() {
    let mut mapper = EventMapper::default();
    for (text, ignoring, code) in [
        ("!", "1", 18),
        ("?", "/", 44),
        ("(", "9", 25),
        ("{", "[", 33),
        ("\"", "'", 39),
    ] {
        let key = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown, NSPoint::default(), NSEventModifierFlags::Shift, 0.0, 0, None,
            &NSString::from_str(text), &NSString::from_str(ignoring), false, code).unwrap();
        assert_eq!(
            mapper.action(&key),
            Some(Key::Punctuation(text.chars().next().unwrap()))
        );
    }
    for flag in [
        NSEventModifierFlags::Command,
        NSEventModifierFlags::Control,
        NSEventModifierFlags::Option,
    ] {
        assert!(mapper
            .action(&event(NSEventType::KeyDown, ",", 43, flag))
            .is_none());
    }
}

#[test]
fn native_brackets_page_while_composing_and_print_only_when_idle() {
    with_session(|session| {
        let client = client();
        let mut mapper = EventMapper::default();
        for (text, code, expected) in [("[", 33, "【"), ("]", 30, "】")] {
            assert_eq!(
                dispatch(
                    session,
                    &mut mapper,
                    &client,
                    &event(
                        NSEventType::KeyDown,
                        text,
                        code,
                        NSEventModifierFlags::empty()
                    )
                )
                .committed(),
                Some(expected)
            );
        }
        type_text(session, &mut mapper, &client, "nihao");
        assert!(
            dispatch(
                session,
                &mut mapper,
                &client,
                &event(NSEventType::KeyDown, "]", 30, NSEventModifierFlags::empty())
            )
            .handled
        );
        assert_eq!(session.snapshot().unwrap().page, 1);
        assert_eq!(client.ivars().borrow().inserted, ["【", "】"]);
        session.invalidate();
        session.set_punctuation_mode(PunctuationMode::English);
        assert!(
            !dispatch(
                session,
                &mut mapper,
                &client,
                &event(NSEventType::KeyDown, "[", 33, NSEventModifierFlags::empty())
            )
            .handled
        );
    });
}

#[test]
fn native_english_mode_does_not_translate_punctuation_even_with_chinese_marks_selected() {
    with_session(|session| {
        let client = client();
        let mut mapper = EventMapper::default();
        session.set_punctuation_mode(PunctuationMode::Chinese);
        shift(session, &mut mapper, &client);
        for (text, code, flags) in [
            (",", 43, NSEventModifierFlags::empty()),
            ("?", 44, NSEventModifierFlags::Shift),
            ("[", 33, NSEventModifierFlags::empty()),
        ] {
            assert!(
                !dispatch(
                    session,
                    &mut mapper,
                    &client,
                    &event(NSEventType::KeyDown, text, code, flags)
                )
                .handled
            );
        }
        assert!(client.ivars().borrow().inserted.is_empty());
    });
}

#[test]
fn native_navigation_never_inserts_page_keys_and_space_uses_the_highlight() {
    with_session(|session| {
        let client = client();
        let mut mapper = EventMapper::default();
        type_text(session, &mut mapper, &client, "nihao");
        let marked = client.ivars().borrow().marked.clone();
        for (text, code, flags, page) in [
            ("-", 27, NSEventModifierFlags::empty(), 0),
            ("=", 24, NSEventModifierFlags::empty(), 1),
            ("-", 27, NSEventModifierFlags::empty(), 0),
            ("+", 24, NSEventModifierFlags::Shift, 1),
            ("", 116, NSEventModifierFlags::empty(), 0),
            ("", 121, NSEventModifierFlags::empty(), 1),
        ] {
            let outcome = dispatch(
                session,
                &mut mapper,
                &client,
                &event(NSEventType::KeyDown, text, code, flags),
            );
            assert!(outcome.handled);
            assert!(outcome.effects.is_empty());
            assert_eq!(session.snapshot().unwrap().page, page);
            assert!(client.ivars().borrow().inserted.is_empty());
            assert_eq!(client.ivars().borrow().marked, marked);
        }
        dispatch(
            session,
            &mut mapper,
            &client,
            &event(NSEventType::KeyDown, "", 125, NSEventModifierFlags::empty()),
        );
        assert_eq!(session.snapshot().unwrap().highlighted, Some(1));
        let expected = session.snapshot().unwrap().candidates[1].text.clone();
        assert_eq!(
            dispatch(
                session,
                &mut mapper,
                &client,
                &event(NSEventType::KeyDown, " ", 49, NSEventModifierFlags::empty())
            )
            .committed(),
            Some(expected.as_str())
        );
        assert_eq!(client.ivars().borrow().inserted, [expected]);
        assert!(client.ivars().borrow().marked.is_empty());
    });
}

#[test]
fn native_modified_arrows_and_page_keys_are_not_candidate_navigation() {
    let mut mapper = EventMapper::default();
    for code in [116, 121, 123, 124, 125, 126] {
        for flags in [
            NSEventModifierFlags::Shift,
            NSEventModifierFlags::Command,
            NSEventModifierFlags::Option,
            NSEventModifierFlags::Control,
        ] {
            assert!(mapper
                .action(&event(NSEventType::KeyDown, "", code, flags))
                .is_none());
        }
    }
    for (code, expected) in [
        (116, Key::PagePrev),
        (121, Key::PageNext),
        (126, Key::CandidatePrev),
        (125, Key::CandidateNext),
    ] {
        assert_eq!(
            mapper.action(&event(
                NSEventType::KeyDown,
                "",
                code,
                NSEventModifierFlags::empty()
            )),
            Some(expected)
        );
    }
}

#[test]
fn shift_space_switches_both_ways_without_flags_changed_delivery() {
    with_session(|session| {
        let client = client();
        let mut mapper = EventMapper::default();
        for _ in 0..3 {
            assert!(
                dispatch(
                    session,
                    &mut mapper,
                    &client,
                    &event(NSEventType::KeyDown, " ", 49, NSEventModifierFlags::Shift)
                )
                .handled
            );
            assert_eq!(session.mode(), InputMode::English);
            assert!(
                !dispatch(
                    session,
                    &mut mapper,
                    &client,
                    &event(
                        NSEventType::FlagsChanged,
                        "",
                        56,
                        NSEventModifierFlags::empty()
                    )
                )
                .handled
            );
            assert!(
                !dispatch(
                    session,
                    &mut mapper,
                    &client,
                    &event(NSEventType::KeyDown, "n", 45, NSEventModifierFlags::empty())
                )
                .handled
            );
            assert!(
                dispatch(
                    session,
                    &mut mapper,
                    &client,
                    &event(NSEventType::KeyDown, " ", 49, NSEventModifierFlags::Shift)
                )
                .handled
            );
            assert_eq!(session.mode(), InputMode::Chinese);
            assert!(
                !dispatch(
                    session,
                    &mut mapper,
                    &client,
                    &event(
                        NSEventType::FlagsChanged,
                        "",
                        56,
                        NSEventModifierFlags::empty()
                    )
                )
                .handled
            );
            type_text(session, &mut mapper, &client, "nihao");
            assert_eq!(
                dispatch(
                    session,
                    &mut mapper,
                    &client,
                    &event(NSEventType::KeyDown, " ", 49, NSEventModifierFlags::empty())
                )
                .committed(),
                Some("你好")
            );
        }
        assert_eq!(client.ivars().borrow().inserted, ["你好", "你好", "你好"]);
    });
}

#[test]
fn shift_space_commits_pending_spelling_once_and_preserves_the_punctuation_choice() {
    with_session(|session| {
        let client = client();
        let mut mapper = EventMapper::default();
        session.set_punctuation_mode(PunctuationMode::English);
        type_text(session, &mut mapper, &client, "nihao");
        session.handle(Key::PageNext);
        let stamp = session.snapshot().unwrap().stamp;
        mapper.action(&event(
            NSEventType::FlagsChanged,
            "",
            56,
            NSEventModifierFlags::Shift,
        ));
        let outcome = dispatch(
            session,
            &mut mapper,
            &client,
            &event(NSEventType::KeyDown, " ", 49, NSEventModifierFlags::Shift),
        );
        assert_eq!(outcome.committed(), Some("nihao"));
        assert_eq!(session.mode(), InputMode::English);
        assert!(session.snapshot().is_none());
        assert!(session.select_stamped(stamp, 0).stale);
        assert!(
            !dispatch(
                session,
                &mut mapper,
                &client,
                &event(
                    NSEventType::FlagsChanged,
                    "",
                    56,
                    NSEventModifierFlags::empty()
                )
            )
            .handled
        );
        assert_eq!(session.mode(), InputMode::English);
        assert_eq!(session.punctuation_mode(), PunctuationMode::English);
        assert_eq!(client.ivars().borrow().inserted, ["nihao"]);
        assert!(client.ivars().borrow().marked.is_empty());
    });
}

#[test]
fn held_shift_space_is_consumed_without_double_toggling_or_inserting_spaces() {
    with_session(|session| {
        let client = client();
        let mut mapper = EventMapper::default();
        dispatch(
            session,
            &mut mapper,
            &client,
            &event(NSEventType::KeyDown, " ", 49, NSEventModifierFlags::Shift),
        );
        for _ in 0..3 {
            let repeated = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                NSEventType::KeyDown, NSPoint::default(), NSEventModifierFlags::Shift, 0.0, 0, None,
                &NSString::from_str(" "), &NSString::from_str(" "), true, 49).unwrap();
            let outcome = dispatch(session, &mut mapper, &client, &repeated);
            assert!(outcome.handled);
            assert!(outcome.effects.is_empty());
            assert_eq!(session.mode(), InputMode::English);
        }
        assert!(client.ivars().borrow().inserted.is_empty());
        assert!(
            !dispatch(
                session,
                &mut mapper,
                &client,
                &event(
                    NSEventType::FlagsChanged,
                    "",
                    56,
                    NSEventModifierFlags::empty()
                )
            )
            .handled
        );
    });
}

#[test]
fn modifier_shortcuts_and_focus_reset_do_not_trigger_shift_space_again() {
    let mut mapper = EventMapper::default();
    for flags in [
        NSEventModifierFlags::Command,
        NSEventModifierFlags::Control,
        NSEventModifierFlags::Option,
    ] {
        assert!(mapper
            .action(&event(
                NSEventType::KeyDown,
                " ",
                49,
                flags | NSEventModifierFlags::Shift
            ))
            .is_none());
    }
    assert_eq!(
        mapper.action(&event(
            NSEventType::KeyDown,
            " ",
            49,
            NSEventModifierFlags::Shift
        )),
        Some(Key::ToggleMode)
    );
    mapper.reset();
    assert!(mapper
        .action(&event(
            NSEventType::FlagsChanged,
            "",
            56,
            NSEventModifierFlags::empty()
        ))
        .is_none());
}

#[test]
fn shift_mouse_chords_do_not_toggle() {
    let mut mapper = EventMapper::default();
    mapper.action(&event(
        NSEventType::FlagsChanged,
        "",
        56,
        NSEventModifierFlags::Shift,
    ));
    let mouse = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        NSEventType::LeftMouseDown, NSPoint::default(), NSEventModifierFlags::Shift, 0.0, 0, None, 0, 1, 1.0,
    ).unwrap();
    assert!(mapper.action(&mouse).is_none());
    assert!(mapper
        .action(&event(
            NSEventType::FlagsChanged,
            "",
            56,
            NSEventModifierFlags::empty()
        ))
        .is_none());
}
