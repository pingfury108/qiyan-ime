//! Runs against the real engine and a real dictionary package.
//!
//! Fetch the package with `cargo run -p xtask -- fetch-dict`, then:
//!
//! ```sh
//! QIYAN_MSIME_RESOURCES=data/msime-dictionary cargo test -p qiyan-msime
//! ```
//!
//! Without the variable these tests report that they were skipped, so a machine
//! without the licensed data still builds and runs the rest.

use std::path::PathBuf;

use qiyan_core::{Engine, Key, Modifiers, Session, SessionConfig};
use qiyan_msime::{MsimeConfig, MsimeRuntime};

fn resources() -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os("QIYAN_MSIME_RESOURCES")?);
    let path = if path.is_absolute() {
        path
    } else {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join(path)
    };
    let path = path
        .canonicalize()
        .expect("configured dictionary directory must exist");
    assert!(path.is_dir(), "configured resources must be a directory");
    Some(path)
}

macro_rules! skip_without_data {
    () => {
        match resources() {
            Some(path) => path,
            None => {
                eprintln!("skipped: set QIYAN_MSIME_RESOURCES to the dictionary package");
                return;
            }
        }
    };
}

fn session(resources: PathBuf, root: &std::path::Path) -> Session<qiyan_msime::MsimeSession> {
    let runtime = MsimeRuntime::prepare(&MsimeConfig::new(root, resources)).expect("runtime");
    let engine = runtime.session().expect("session");
    // The runtime owns the dictionary lease; keep it for the test's lifetime.
    std::mem::forget(runtime);
    Session::new(engine, 1, SessionConfig { page_size: 9 })
}

fn type_text(session: &mut Session<qiyan_msime::MsimeSession>, text: &str) {
    for ch in text.chars() {
        let outcome = session.handle(Key::Character {
            ch,
            modifiers: Modifiers::default(),
        });
        assert!(outcome.handled, "engine must consume {ch}");
    }
}

#[test]
fn quanpin_produces_nihao_and_commits_it() {
    let resources = skip_without_data!();
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(resources, dir.path());

    type_text(&mut session, "nihao");

    let snapshot = session.snapshot().expect("candidates");
    assert!(
        snapshot
            .candidates
            .iter()
            .any(|candidate| candidate.text == "你好"),
        "你好 must be among {:?}",
        snapshot.candidates
    );

    let outcome = session.handle(Key::Digit(1));
    assert_eq!(outcome.committed(), Some("你好"));
}

#[test]
fn backspace_and_cancel_leave_no_composition() {
    let resources = skip_without_data!();
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(resources, dir.path());

    type_text(&mut session, "niha");
    let outcome = session.handle(Key::Backspace);
    assert!(outcome.handled);
    // Display preedit has syllable separators (ni'h); the edited source is nih.
    assert_eq!(
        session.engine().inner().display_snapshot().editing_text,
        "nih"
    );

    let outcome = session.handle(Key::Escape);
    assert!(outcome.handled);
    assert!(session.snapshot().is_none());
}

#[test]
fn shuangpin_is_selectable() {
    let resources = skip_without_data!();
    let dir = tempfile::tempdir().unwrap();
    let runtime = MsimeRuntime::prepare(&MsimeConfig::new(dir.path(), resources).with_scheme(
        qiyan_msime::Scheme::Shuangpin {
            profile: msime_engine::ShuangpinProfileKind::Xiaohe,
        },
    ))
    .expect("runtime");
    let engine = runtime.session().expect("session");
    let mut session = Session::new(engine, 1, SessionConfig { page_size: 9 });

    type_text(&mut session, "nihk");

    let snapshot = session.snapshot().expect("candidates");
    assert!(!snapshot.candidates.is_empty());
}

#[test]
fn the_engine_revision_moves_with_the_composition() {
    let resources = skip_without_data!();
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(resources, dir.path());

    let before = session.snapshot().map(|snapshot| snapshot.stamp.revision);
    type_text(&mut session, "ni");
    let after = session.snapshot().expect("candidates").stamp.revision;

    assert!(before.is_none());
    assert!(after > 0);
    assert!(Engine::revision(session.engine()) >= after);
}

#[test]
fn emoji_rows_follow_chinese_words_and_commit_with_their_stamp() {
    let resources = skip_without_data!();
    for (query, word, emoji) in [
        ("kaixin", "开心", "😄"),
        ("zan", "赞", "👍"),
        ("xiexie", "谢谢", "🙏"),
    ] {
        let root = tempfile::tempdir().unwrap();
        let runtime = MsimeRuntime::prepare(&MsimeConfig::new(root.path(), &resources)).unwrap();
        let mut session = Session::new(runtime.session().unwrap(), 1, SessionConfig::default());
        type_text(&mut session, query);
        let view = session.snapshot().unwrap();
        assert_eq!(view.candidates[0].text, word);
        let row = view
            .candidates
            .iter()
            .position(|candidate| candidate.text == emoji)
            .expect("Emoji on first page");
        assert!(row > 0);
        let outcome = session.select_stamped(view.stamp, row);
        assert_eq!(outcome.committed(), Some(emoji));
        assert!(session.snapshot().is_none());
    }
}

#[test]
fn emoji_can_be_disabled_without_changing_the_chinese_first_candidate() {
    let resources = skip_without_data!();
    let root = tempfile::tempdir().unwrap();
    let runtime = MsimeRuntime::prepare(
        &MsimeConfig::new(root.path(), resources).with_emoji_candidates(false),
    )
    .unwrap();
    let mut session = Session::new(runtime.session().unwrap(), 1, SessionConfig::default());
    type_text(&mut session, "kaixin");
    assert_eq!(session.snapshot().unwrap().candidates[0].text, "开心");
    assert!(!session
        .engine()
        .snapshot()
        .candidates
        .iter()
        .any(|candidate| candidate.text == "😄"));
}

#[test]
fn emoji_paging_and_stale_clicks_use_the_existing_session_rules() {
    let resources = skip_without_data!();
    let root = tempfile::tempdir().unwrap();
    let runtime = MsimeRuntime::prepare(&MsimeConfig::new(root.path(), resources)).unwrap();
    let mut session = Session::new(
        runtime.session().unwrap(),
        1,
        SessionConfig { page_size: 1 },
    );
    type_text(&mut session, "kaixin");
    assert_eq!(session.snapshot().unwrap().candidates[0].text, "开心");
    assert!(session.handle(Key::PageNext).handled);
    let view = session.snapshot().unwrap();
    assert_eq!(view.candidates[0].text, "😄");
    assert_eq!(session.handle(Key::Space).committed(), Some("😄"));
    type_text(&mut session, "kaixin");
    session.handle(Key::PageNext);
    let old = session.snapshot().unwrap();
    type_text(&mut session, "n");
    let rejected = session.select_stamped(old.stamp, 0);
    assert!(rejected.stale);
    assert!(rejected.committed().is_none());
}
