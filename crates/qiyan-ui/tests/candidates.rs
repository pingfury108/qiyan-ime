//! The candidate surface renders a snapshot and reports a click against the
//! stamp it was drawn from, without any engine behind it.

use std::sync::{Arc, Mutex};

use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;
use qiyan_ui::{send_view, CandidateItem, CandidateView, StampView};

static SURFACE_TEST: Mutex<()> = Mutex::new(());

fn view() -> CandidateView {
    CandidateView {
        preedit: "nihao".to_owned(),
        page: 0,
        page_count: 2,
        total: 9,
        show: true,
        items: vec![
            CandidateItem {
                index: 0,
                text: "你好".to_owned(),
                annotation: String::new(),
            },
            CandidateItem {
                index: 1,
                text: "拟好".to_owned(),
                annotation: String::new(),
            },
        ],
        highlighted: Some(0),
        stamp: StampView {
            session: 3,
            revision: 42,
            page: 0,
        },
    }
}

#[test]
fn renders_a_snapshot_and_reports_a_click() {
    let _serial = SURFACE_TEST.lock().unwrap();
    let _ = env_logger::builder().is_test(true).try_init();
    let mut app =
        Headless::start(EngineConfig::new(Root::of::<qiyan_ui::Candidates>())).expect("engine");

    let clicked = Arc::new(Mutex::new(None));
    let sink = Arc::clone(&clicked);
    qiyan_ui::on_click(move |click| {
        *sink.lock().expect("lock") = Some(click);
    });

    send_view(view());
    app.wait_for("你好").expect("the first candidate shows");
    app.wait_for("拟好").expect("the second candidate shows");

    app.press("id:candidate-row >> nth=1")
        .expect("press the second candidate");

    let click = clicked.lock().expect("lock").expect("a click");
    assert_eq!(click.row, 1);
    assert_eq!(click.stamp.session, 3);
    assert_eq!(click.stamp.revision, 42);
}

#[test]
fn mixed_emoji_rows_render_and_report_a_stamped_click() {
    let _serial = SURFACE_TEST.lock().unwrap();
    let mut app = Headless::start(EngineConfig::new(Root::of::<qiyan_ui::Candidates>())).unwrap();
    let clicked = Arc::new(Mutex::new(None));
    let sink = clicked.clone();
    qiyan_ui::on_click(move |click| *sink.lock().unwrap() = Some(click));
    let mut snapshot = view();
    snapshot.items[0].text = "开心".to_owned();
    snapshot.items[1].text = "😄".to_owned();
    send_view(snapshot);
    app.wait_for("开心").unwrap();
    app.wait_for("😄").unwrap();
    app.press("id:candidate-row >> nth=1").unwrap();
    let click = clicked.lock().unwrap().unwrap();
    assert_eq!(click.row, 1);
    assert_eq!(
        click.stamp,
        StampView {
            session: 3,
            revision: 42,
            page: 0
        }
    );
}

#[test]
fn preedit_is_visible_while_candidate_rows_are_not_ready() {
    let _serial = SURFACE_TEST.lock().unwrap();
    let mut app = Headless::start(EngineConfig::new(Root::of::<qiyan_ui::Candidates>())).unwrap();
    send_view(CandidateView {
        show: true,
        preedit: "ni\'hao".to_owned(),
        ..CandidateView::default()
    });
    app.wait_for("ni\'hao").unwrap();
    assert!(!app.screen().matches("id:candidate-row").unwrap());
    send_view(view());
    app.wait_for("你好").unwrap();
    assert!(app.screen().matches("id:candidate-row").unwrap());
}
