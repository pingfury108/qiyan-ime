//! Product punctuation policy against the real MSIME engine in temporary storage.
use std::path::PathBuf;

use qiyan_core::{
    Effect, Engine, InputMode, Key, Modifiers, PunctuationMode, Session, SessionConfig,
};
use qiyan_msime::{MsimeConfig, MsimeRuntime, MsimeSession, Scheme};

fn with_runtime(
    configure: impl FnOnce(MsimeConfig) -> MsimeConfig,
    test: impl FnOnce(&MsimeRuntime),
) {
    let Some(resources) = std::env::var_os("QIYAN_MSIME_RESOURCES") else {
        eprintln!("skipped: set QIYAN_MSIME_RESOURCES for real punctuation tests");
        return;
    };
    let resources = PathBuf::from(resources).canonicalize().unwrap();
    let root = tempfile::tempdir().unwrap();
    let runtime = MsimeRuntime::prepare(&configure(
        MsimeConfig::new(root.path(), resources).with_learning(false),
    ))
    .unwrap();
    test(&runtime);
}
fn session(runtime: &MsimeRuntime) -> Session<MsimeSession> {
    Session::new(runtime.session().unwrap(), 1, SessionConfig::default())
}
fn type_text(session: &mut Session<MsimeSession>, text: &str) {
    for ch in text.chars() {
        assert!(
            session
                .handle(Key::Character {
                    ch,
                    modifiers: Modifiers::default()
                })
                .handled,
            "{ch}"
        );
    }
}

#[test]
fn idle_chinese_marks_quotes_and_brackets_use_the_engine_map() {
    with_runtime(
        |config| config,
        |runtime| {
            let mut session = session(runtime);
            for (key, mark) in [
                (',', "，"),
                ('.', "。"),
                ('?', "？"),
                ('!', "！"),
                (';', "；"),
                (':', "："),
                ('(', "（"),
                (')', "）"),
                ('\\', "、"),
                ('^', "……"),
                ('_', "——"),
                ('<', "《"),
                ('>', "》"),
                ('{', "「"),
                ('}', "」"),
                ('"', "“"),
                ('"', "”"),
                ('\'', "‘"),
                ('\'', "’"),
            ] {
                let outcome = session.handle(Key::Punctuation(key));
                assert_eq!(outcome.effects, [Effect::Insert(mark.to_owned())], "{key}");
                assert!(outcome.handled);
                assert!(session.snapshot().is_none());
            }
            assert_eq!(
                session.handle(Key::Punctuation('[')).committed(),
                Some("【")
            );
            assert_eq!(
                session.handle(Key::Punctuation(']')).committed(),
                Some("】")
            );
            for key in ['-', '+', '=', '%'] {
                assert!(!session.handle(Key::Punctuation(key)).handled);
            }
        },
    );
}

#[test]
fn english_punctuation_preference_and_english_input_keep_idle_keys_unhandled() {
    with_runtime(
        |config| config.with_punctuation(PunctuationMode::English),
        |runtime| {
            let mut session = session(runtime);
            assert_eq!(session.punctuation_mode(), PunctuationMode::English);
            for mode in [InputMode::Chinese, InputMode::English] {
                session.set_mode(mode);
                for ch in ",.?!:;()\"'\\^_<>".chars() {
                    let outcome = session.handle(Key::Punctuation(ch));
                    assert!(!outcome.handled, "{mode:?} {ch}");
                    assert!(outcome.effects.is_empty());
                }
                assert!(!session.handle(Key::PagePrev).handled);
                assert!(!session.handle(Key::PageNext).handled);
            }
            session.set_punctuation_mode(PunctuationMode::Chinese);
            let revision = session.engine().revision();
            assert!(!session.handle(Key::Punctuation('.')).handled);
            assert_eq!(
                session.engine().revision(),
                revision,
                "English input never calls the engine"
            );
        },
    );
}

#[test]
fn composition_commits_before_either_mark_and_rejects_the_old_click() {
    with_runtime(
        |config| config,
        |runtime| {
            for (mode, expected) in [
                (PunctuationMode::Chinese, "你好，"),
                (PunctuationMode::English, "你好,"),
            ] {
                let mut session = session(runtime);
                session.set_punctuation_mode(mode);
                type_text(&mut session, "nihao");
                let stamp = session.snapshot().unwrap().stamp;
                let outcome = session.handle(Key::Punctuation(','));
                assert_eq!(
                    outcome.effects,
                    [Effect::ClearMarked, Effect::Insert(expected.to_owned())]
                );
                assert!(outcome.handled);
                assert!(session.snapshot().is_none());
                assert!(session.select_stamped(stamp, 0).stale);
            }
            let mut session = session(runtime);
            type_text(&mut session, "nihao");
            assert_eq!(
                session.handle(Key::Punctuation('|')).committed(),
                Some("你好|")
            );
        },
    );
}

#[test]
fn punctuation_uses_the_visible_page_and_finishes_the_unconverted_remainder() {
    with_runtime(
        |config| config,
        |runtime| {
            for spelling in ["nihao", "nihaoshijie"] {
                let mut session = session(runtime);
                type_text(&mut session, spelling);
                assert!(session.handle(Key::PageNext).handled);
                let view = session.snapshot().unwrap();
                assert_eq!(view.page, 1);
                let chosen = view.candidates[view.highlighted.unwrap()].text.clone();
                let index =
                    view.page as usize * view.page_size as usize + view.highlighted.unwrap();
                let mut options = msime_engine::SessionOptions::new(runtime.paths().clone());
                options.learning = false;
                options.expressive.emoji_candidates = true;
                let mut reference = msime_engine::Session::new(options).unwrap();
                for ch in spelling.bytes() {
                    assert!(reference.character(ch, false).handled);
                }
                let full = reference.finish(index).commit.unwrap();
                assert!(full.starts_with(&chosen), "{chosen}: {full}");
                let outcome = session.handle(Key::Punctuation(','));
                assert_eq!(outcome.committed(), Some(format!("{full}，").as_str()));
                assert!(session.snapshot().is_none());
            }
        },
    );
}

#[test]
fn live_preference_changes_preserve_composition_page_and_click_stamp() {
    with_runtime(
        |config| config,
        |runtime| {
            let mut session = session(runtime);
            type_text(&mut session, "nihao");
            session.handle(Key::PageNext);
            let before = session.snapshot().unwrap();
            session.set_punctuation_mode(PunctuationMode::English);
            assert_eq!(session.snapshot().unwrap(), before);
            assert!(session.select_stamped(before.stamp, 0).handled);
            session.set_mode(InputMode::English);
            session.invalidate();
            assert_eq!(session.punctuation_mode(), PunctuationMode::English);
            session.set_mode(InputMode::Chinese);
            assert!(!session.handle(Key::Punctuation(',')).handled);
        },
    );
}

#[test]
fn punctuation_does_not_steal_pinyin_boundaries_or_url_symbols() {
    with_runtime(
        |config| config,
        |runtime| {
            let mut session = session(runtime);
            type_text(&mut session, "xi");
            let separator = session.handle(Key::Punctuation('\''));
            assert!(separator.handled);
            assert!(separator.committed().is_none());
            type_text(&mut session, "an");
            assert_eq!(
                session.engine().inner().display_snapshot().editing_text,
                "xi'an"
            );
            assert!(session.handle(Key::Space).committed().is_some());
            type_text(&mut session, "www");
            let dot = session.handle(Key::Punctuation('.'));
            assert!(dot.handled);
            assert!(dot.committed().is_none());
            assert_eq!(
                session.engine().inner().display_snapshot().editing_text,
                "www."
            );
        },
    );
}

#[test]
fn microsoft_shuangpin_semicolon_is_a_spelling_key_not_a_chinese_mark() {
    with_runtime(
        |config| {
            config.with_scheme(Scheme::Shuangpin {
                profile: msime_engine::ShuangpinProfileKind::Microsoft,
            })
        },
        |runtime| {
            let mut session = session(runtime);
            type_text(&mut session, "q");
            let outcome = session.handle(Key::Punctuation(';'));
            assert!(outcome.handled);
            assert!(outcome.committed().is_none());
            assert_eq!(
                session.engine().inner().display_snapshot().editing_text,
                "q;"
            );
        },
    );
}

#[test]
fn punctuation_can_commit_the_visible_emoji_candidate_without_forcing_chinese_words() {
    with_runtime(
        |config| config,
        |runtime| {
            let mut session = Session::new(
                runtime.session().unwrap(),
                1,
                SessionConfig { page_size: 1 },
            );
            type_text(&mut session, "kaixin");
            let pages = session.snapshot().unwrap().page_count;
            for _ in 0..pages {
                if session.snapshot().unwrap().candidates[0].text == "😄" {
                    assert_eq!(
                        session.handle(Key::Punctuation(',')).committed(),
                        Some("😄，")
                    );
                    assert!(session.snapshot().is_none());
                    return;
                }
                session.handle(Key::PageNext);
            }
            panic!("expected emoji candidate");
        },
    );
}

#[test]
fn ordinary_navigation_pages_but_url_and_expression_operators_remain_input() {
    with_runtime(
        |config| config,
        |runtime| {
            let mut session = session(runtime);
            type_text(&mut session, "nihao");
            let before = session.engine().inner().display_snapshot().editing_text;
            assert!(session.handle(Key::Punctuation('+')).handled);
            assert_eq!(session.snapshot().unwrap().page, 1);
            assert_eq!(
                session.engine().inner().display_snapshot().editing_text,
                before
            );
            session.invalidate();
            type_text(&mut session, "www");
            assert!(session.handle(Key::Punctuation('.')).handled);
            for ch in ['-', '+', '='] {
                let outcome = session.handle(Key::Punctuation(ch));
                assert!(outcome.handled);
                assert!(outcome.committed().is_none());
                assert_eq!(session.snapshot().unwrap().page, 0);
            }
            assert_eq!(
                session.engine().inner().display_snapshot().editing_text,
                "www.-+="
            );
            let mut options = msime_engine::SessionOptions::new(runtime.paths().clone());
            options.learning = false;
            options.local_modes.expression = true;
            let mut session = Session::new(
                MsimeSession::new(msime_engine::Session::new(options).unwrap()),
                2,
                SessionConfig::default(),
            );
            assert!(
                session
                    .handle(Key::Character {
                        ch: 'V',
                        modifiers: Modifiers { shift: true }
                    })
                    .handled
            );
            assert!(
                session
                    .handle(Key::Character {
                        ch: '1',
                        modifiers: Modifiers::default()
                    })
                    .handled
            );
            for ch in ['+', '-'] {
                let before = session.engine().inner().display_snapshot().editing_text;
                let outcome = session.handle(Key::Punctuation(ch));
                assert!(outcome.handled);
                assert!(outcome.committed().is_none());
                assert_ne!(
                    session.engine().inner().display_snapshot().editing_text,
                    before
                );
            }
        },
    );
}

#[test]
fn quote_alternation_is_not_reset_by_a_punctuation_preference_change() {
    with_runtime(
        |config| config,
        |runtime| {
            let mut session = session(runtime);
            assert_eq!(session.handle(Key::Punctuation('"')).committed(), Some("“"));
            session.set_punctuation_mode(PunctuationMode::English);
            assert!(!session.handle(Key::Punctuation('"')).handled);
            session.set_punctuation_mode(PunctuationMode::Chinese);
            assert_eq!(session.handle(Key::Punctuation('"')).committed(), Some("”"));
        },
    );
}
