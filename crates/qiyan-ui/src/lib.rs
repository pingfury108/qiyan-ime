//! The candidate surface: one small event bridge between the input method and
//! the NSH view that draws its candidates.
//!
//! The input method runs on the main thread and the view on NSH's engine
//! thread. Snapshots travel one way through a channel the component awaits; a
//! click travels back through a handler the host installs. Neither side polls,
//! and neither needs a host-capability grant.

use std::sync::{Mutex, OnceLock};

use nsh_base::theme;
use nsh_core::prelude::*;
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

pub const PANEL_CORNER_RADIUS: f32 = 10.0;
pub const ROW_CORNER_RADIUS: f32 = 6.0;

/// Stamp of the snapshot a click refers to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StampView {
    pub session: u64,
    pub revision: u64,
    pub page: u32,
}

/// One rendered row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CandidateItem {
    /// Row within the page.
    pub index: usize,
    pub text: String,
    pub annotation: String,
}

/// Everything the candidate surface draws.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CandidateView {
    pub preedit: String,
    pub page: u32,
    pub page_count: u32,
    pub total: usize,
    /// Whether the surface shows at all.
    pub show: bool,
    pub items: Vec<CandidateItem>,
    /// Index into `items`.
    pub highlighted: Option<usize>,
    pub stamp: StampView,
}

pub fn page_label(view: &CandidateView) -> Option<String> {
    (view.show && !view.items.is_empty() && view.page_count > 0).then(|| {
        format!(
            "{} / {}",
            view.page.min(view.page_count - 1) + 1,
            view.page_count
        )
    })
}

/// A click on a row, with the snapshot it was drawn from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Click {
    pub row: usize,
    pub stamp: StampView,
}

type ClickHandler = Box<dyn Fn(Click) + Send + Sync>;

static VIEWS: OnceLock<Mutex<Option<UnboundedSender<CandidateView>>>> = OnceLock::new();
/// The snapshot sent last, replayed when a surface mounts after the host
/// already published: the panel is built lazily, the composition is not.
static LAST: OnceLock<Mutex<Option<CandidateView>>> = OnceLock::new();
static CLICK_HANDLER: OnceLock<Mutex<Option<ClickHandler>>> = OnceLock::new();

fn views() -> &'static Mutex<Option<UnboundedSender<CandidateView>>> {
    VIEWS.get_or_init(|| Mutex::new(None))
}

fn last() -> &'static Mutex<Option<CandidateView>> {
    LAST.get_or_init(|| Mutex::new(None))
}

fn click_handler() -> &'static Mutex<Option<ClickHandler>> {
    CLICK_HANDLER.get_or_init(|| Mutex::new(None))
}

/// Send a snapshot to the mounted surface. Safe from any thread; dropped when
/// no surface is mounted.
pub fn send_view(view: CandidateView) {
    *last().lock().expect("last view") = Some(view.clone());
    if let Some(sender) = views().lock().expect("views").as_ref() {
        let _ = sender.send(view);
    }
}

/// Handle row clicks, on the thread the handler dispatches to.
pub fn on_click(handler: impl Fn(Click) + Send + Sync + 'static) {
    *click_handler().lock().expect("click handler") = Some(Box::new(handler));
}

fn emit_click(click: Click) {
    let guard = click_handler().lock().expect("click handler");
    if let Some(handler) = guard.as_ref() {
        handler(click);
    }
}

/// The candidate surface. Mount it as the root of an embedded `AppView`.
#[component]
pub fn Candidates() -> impl IntoElement {
    let state = signal(CandidateView::default());
    let (sender, mut receiver) = unbounded_channel();
    // A surface outlives whatever the previous one was: replacing the sender
    // makes the newest view the one that gets snapshots.
    *views().lock().expect("views") = Some(sender);
    if let Some(view) = last().lock().expect("last view").take() {
        state.set(view);
    }
    spawn(async move {
        while let Some(view) = receiver.recv().await {
            state.set(view);
        }
    });

    view()
        .flex_row()
        .items_center()
        .gap_1()
        .px_2()
        .py_1()
        .rounded(px(PANEL_CORNER_RADIUS))
        .overflow_hidden()
        .test_id("candidate-panel")
        .bg(move || theme().popover)
        .text_color(move || theme().popover_foreground)
        .border_1()
        .border_color(move || theme().border)
        .child(when(
            move || {
                let view = state.get();
                view.show && view.items.is_empty() && !view.preedit.is_empty()
            },
            move || {
                text(move || state.get().preedit)
                    .text_size(px(16.0))
                    .text_color(move || theme().muted_foreground)
            },
        ))
        .child(each(
            move || state.get().items,
            |item| item.index as u64,
            move |item, _| row(state, item),
        ))
        .child(when(
            move || page_label(&state.get()).is_some(),
            move || {
                text(move || page_label(&state.get()).unwrap_or_default())
                    .text_size(px(11.0))
                    .text_color(move || theme().muted_foreground)
                    .test_id("candidate-page")
            },
        ))
}

fn row(state: Signal<CandidateView>, item: ReadSignal<CandidateItem>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .px_2()
        .py_1()
        .rounded(px(ROW_CORNER_RADIUS))
        .test_id("candidate-row")
        .bg(move || {
            if state.get().highlighted == Some(item.get().index) {
                theme().accent
            } else {
                theme().popover
            }
        })
        .on_press(move || {
            let current = state.get();
            emit_click(Click {
                row: item.get().index,
                stamp: current.stamp,
            });
        })
        .child(
            text(move || (item.get().index + 1).to_string())
                .text_size(px(11.0))
                .text_color(move || theme().muted_foreground),
        )
        .child(text(move || item.get().text).text_size(px(16.0)))
        .child(when(
            move || !item.get().annotation.is_empty(),
            move || {
                text(move || item.get().annotation)
                    .text_size(px(11.0))
                    .text_color(move || theme().muted_foreground)
            },
        ))
}
