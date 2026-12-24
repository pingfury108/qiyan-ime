//! The candidate window: an AppKit panel that never activates, holding the NSH
//! candidate surface.
//!
//! The panel owns window behaviour only (level, no activation, caret
//! following); everything inside it is drawn by `qiyan_ui::Candidates`.
//!
//! One shared surface is prepared hidden before IMK accepts clients. Its
//! snapshot is sent before showing; the UI bridge replays it on mounting.

use std::cell::{Cell, OnceCell};
use std::rc::Rc;

use dispatch2::DispatchQueue;
use nsh_platform_macos::{set_ui_sets, AppView, Root};
use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSColor, NSEvent, NSPanel, NSPopUpMenuWindowLevel, NSScreen, NSWindowCollectionBehavior,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use qiyan_ui::{send_view, CandidateView};

use crate::state;
use qiyan_macos::candidate_appearance;

const PANEL_HEIGHT: f64 = 34.0;
const PANEL_MIN_WIDTH: f64 = 120.0;
const PANEL_MAX_WIDTH: f64 = 680.0;

thread_local! {
    static UI_READY: Cell<bool> = const { Cell::new(false) };
    static SHARED: OnceCell<Rc<CandidatePanel>> = const { OnceCell::new() };
}

pub struct CandidatePanel {
    panel: Retained<NSPanel>,
    /// Kept alive: dropping it stops the NSH engine behind the surface.
    _view: Rc<AppView>,
}

impl CandidatePanel {
    /// A panel at `origin` sized `size`, already showing (empty) and mounted.
    fn create(mtm: MainThreadMarker, origin: NSPoint, size: NSSize) -> Rc<Self> {
        UI_READY.with(|ready| {
            if !ready.get() {
                set_ui_sets(vec![nsh_base::registry()]);
                ready.set(true);
            }
        });

        let frame = NSRect::new(origin, size);
        let panel = candidate_appearance::window(mtm, frame);
        panel.setLevel(NSPopUpMenuWindowLevel);
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(true);
        panel.setMovable(false);
        unsafe { panel.setReleasedWhenClosed(false) };
        // Showing the panel must never take activation or key status from the
        // application the user is typing in.
        panel.setHidesOnDeactivate(false);
        panel.setBecomesKeyOnlyIfNeeded(true);
        panel.setFloatingPanel(true);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::Transient
                | NSWindowCollectionBehavior::IgnoresCycle
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );

        let view = AppView::new(mtm, candidate_appearance::options());
        let content = view.view();
        panel.setContentView(Some(&content));
        candidate_appearance::apply(&content).expect("layer-backed candidate container");
        // Prepare one hidden surface before IMK accepts clients. Its first
        // composition supplies the snapshot before the window is ordered front.
        view.load(Root::of::<qiyan_ui::Candidates>().into());

        // A click arrives on the surface's engine thread; the session belongs
        // to the main thread.
        qiyan_ui::on_click(|click| {
            DispatchQueue::main().exec_async(move || {
                state::with_host(|host| {
                    if let Some(controller) = host.active() {
                        controller.select_from_panel(click.row, click.stamp);
                    }
                });
            });
        });

        Rc::new(Self { panel, _view: view })
    }

    pub fn send(&self, view: &CandidateView) {
        send_view(view.clone());
    }

    /// Show `view` at `caret` (screen coordinates), creating the panel when
    /// this is the first snapshot.
    pub fn show(&self, mtm: MainThreadMarker, caret: Option<NSRect>, view: &CandidateView) {
        let size = size_for(view);
        self.panel.setContentSize(size);
        let origin = placement(mtm, caret, size);
        self.panel.setFrameOrigin(origin);
        self.panel.orderFrontRegardless();
    }

    pub fn window_number(&self) -> isize {
        self.panel.windowNumber()
    }

    pub fn hide(&self) {
        self.panel.orderOut(None);
    }
}

/// One process-wide surface matches qiyan_ui's single message/click bridge.
pub fn prepare(mtm: MainThreadMarker) -> Rc<CandidatePanel> {
    SHARED.with(|slot| {
        slot.get_or_init(|| {
            CandidatePanel::create(
                mtm,
                NSPoint::default(),
                NSSize::new(PANEL_MIN_WIDTH, PANEL_HEIGHT),
            )
        })
        .clone()
    })
}

pub fn current() -> Option<Rc<CandidatePanel>> {
    SHARED.with(|slot| slot.get().cloned())
}

/// The shared panel for `view` at `caret`.
pub fn open(
    mtm: MainThreadMarker,
    caret: Option<NSRect>,
    view: &CandidateView,
) -> Rc<CandidatePanel> {
    let panel = prepare(mtm);
    panel.send(view);
    panel.show(mtm, caret, view);
    panel
}

/// Candidate and page-label widths use native shaped text metrics.
fn size_for(view: &CandidateView) -> NSSize {
    let mut width = 20.0;
    if view.items.is_empty() {
        width += qiyan_macos::text_metrics::width(&view.preedit, 16.0);
    }
    for item in &view.items {
        width += 48.0;
        width += qiyan_macos::text_metrics::width(&item.text, 16.0);
        if !item.annotation.is_empty() {
            width += 6.0 + qiyan_macos::text_metrics::width(&item.annotation, 11.0);
        }
    }
    if qiyan_ui::page_label(view).is_some() {
        width += 8.0
            + qiyan_macos::text_metrics::width(
                &format!("{} / {}", view.page_count, view.page_count),
                11.0,
            );
    }
    let width = width.clamp(PANEL_MIN_WIDTH, PANEL_MAX_WIDTH);
    NSSize::new(width, PANEL_HEIGHT)
}

fn placement(mtm: MainThreadMarker, caret: Option<NSRect>, size: NSSize) -> NSPoint {
    let caret = caret.unwrap_or_else(|| {
        let point = NSEvent::mouseLocation();
        NSRect::new(point, NSSize::new(0.0, 0.0))
    });
    let mut x = caret.origin.x;
    let mut y = caret.origin.y - size.height - 4.0;

    let screen = NSScreen::screens(mtm)
        .iter()
        .find(|screen| {
            let frame = screen.frame();
            caret.origin.x >= frame.origin.x
                && caret.origin.x <= frame.origin.x + frame.size.width
                && caret.origin.y >= frame.origin.y
                && caret.origin.y <= frame.origin.y + frame.size.height
        })
        .or_else(|| NSScreen::mainScreen(mtm));

    if let Some(screen) = screen {
        let visible = screen.visibleFrame();
        // Above the caret when there is no room below, as native candidate
        // windows do.
        if y < visible.origin.y {
            y = caret.origin.y + caret.size.height + 4.0;
        }
        x = x.min(visible.origin.x + visible.size.width - size.width);
        x = x.max(visible.origin.x);
        y = y.clamp(
            visible.origin.y,
            visible.origin.y + visible.size.height - size.height,
        );
    }
    NSPoint::new(x, y)
}

/// Show the surface with sample rows and run the application: a development
/// aid that needs no registered input source.
pub fn preview(mtm: MainThreadMarker, emoji: bool) -> Rc<CandidatePanel> {
    let mut view = CandidateView {
        preedit: "ni'hao".to_owned(),
        page: 0,
        page_count: 2,
        total: 12,
        show: true,
        items: vec![
            qiyan_ui::CandidateItem {
                index: 0,
                text: "你好".to_owned(),
                annotation: String::new(),
            },
            qiyan_ui::CandidateItem {
                index: 1,
                text: "拟好".to_owned(),
                annotation: String::new(),
            },
            qiyan_ui::CandidateItem {
                index: 2,
                text: "你好好".to_owned(),
                annotation: String::new(),
            },
            qiyan_ui::CandidateItem {
                index: 3,
                text: "泥蚶".to_owned(),
                annotation: "ni han".to_owned(),
            },
            qiyan_ui::CandidateItem {
                index: 4,
                text: "你还".to_owned(),
                annotation: String::new(),
            },
        ],
        highlighted: Some(0),
        stamp: qiyan_ui::StampView {
            session: 1,
            revision: 1,
            page: 0,
        },
    };
    if emoji {
        view.preedit = "kai'xin".to_owned();
        view.page_count = 1;
        view.total = 2;
        view.items = ["开心", "😄"]
            .into_iter()
            .enumerate()
            .map(|(index, text)| qiyan_ui::CandidateItem {
                index,
                text: text.to_owned(),
                annotation: String::new(),
            })
            .collect();
    }
    let mouse = NSEvent::mouseLocation();
    let caret = NSRect::new(NSPoint::new(mouse.x, mouse.y + 40.0), NSSize::new(0.0, 0.0));
    let panel = open(mtm, Some(caret), &view);
    panel.send(&view);
    panel
}
