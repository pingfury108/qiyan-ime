//! Strict IMK client boundary, without posting keys or contacting real apps.
//! The compact range model mirrors Chromium's checked 32-bit NSRange bridge.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass};
use objc2_foundation::{NSNotFound, NSObject, NSPoint, NSRange, NSRect, NSSize, NSString};
use qiyan_core::Effect;
use qiyan_macos::text_client;

#[derive(Clone, Copy)]
enum Bounds {
    Cocoa,
    Compact,
}

struct State {
    bounds: Bounds,
    selected: NSRange,
    rect: NSRect,
    failures: Vec<&'static str>,
    selections: Vec<NSRange>,
    replacements: Vec<NSRange>,
    inserted: Vec<String>,
    marked: String,
    rect_calls: usize,
    initial_actual: Option<NSRange>,
    writes_actual: bool,
}

impl State {
    fn new(bounds: Bounds) -> Self {
        Self {
            bounds,
            selected: NSRange::new(3, 0),
            rect: caret(),
            failures: vec![],
            selections: vec![],
            replacements: vec![],
            inserted: vec![],
            marked: String::new(),
            rect_calls: 0,
            initial_actual: None,
            writes_actual: true,
        }
    }
    fn replacement(&mut self, range: NSRange) {
        self.replacements.push(range);
        if range != NSRange::new(NSNotFound as usize, 0) || !accepts(self.bounds, range) {
            self.failures
                .push("invalid current-composition replacement range");
        }
    }
}

fn accepts(bounds: Bounds, range: NSRange) -> bool {
    if range.location == NSNotFound as usize {
        return range.length == 0;
    }
    let Some(end) = range.location.checked_add(range.length) else {
        return false;
    };
    match bounds {
        Bounds::Cocoa => end < NSNotFound as usize,
        Bounds::Compact => u32::try_from(range.location).is_ok() && u32::try_from(end).is_ok(),
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "QiyanStrictTextClientProbe"]
    #[ivars = RefCell<State>]
    struct Probe;
    unsafe impl NSObjectProtocol for Probe {}
    impl Probe {
        #[unsafe(method(setMarkedText:selectionRange:replacementRange:))]
        fn mark(&self, text: &NSString, selection: NSRange, replacement: NSRange) {
            let mut state = self.ivars().borrow_mut();
            state.replacement(replacement);
            if !accepts(state.bounds, selection)
                || selection.location.checked_add(selection.length).is_none_or(|end| end > text.length()) {
                state.failures.push("selection is outside the marked string's UTF-16 bounds");
            }
            state.selections.push(selection);
            state.marked = text.to_string();
        }
        #[unsafe(method(insertText:replacementRange:))]
        fn insert(&self, text: &NSString, replacement: NSRange) {
            let mut state = self.ivars().borrow_mut();
            state.replacement(replacement);
            state.inserted.push(text.to_string());
        }
        #[unsafe(method(selectedRange))]
        fn selection(&self) -> NSRange { self.ivars().borrow().selected }
        #[unsafe(method(firstRectForCharacterRange:actualRange:))]
        fn first_rect(&self, range: NSRange, actual: *mut NSRange) -> NSRect {
            let mut state = self.ivars().borrow_mut();
            state.rect_calls += 1;
            if !accepts(state.bounds, range) { state.failures.push("invalid document-relative caret range"); }
            if let Some(actual) = unsafe { actual.as_mut() } {
                state.initial_actual = Some(*actual);
                if state.writes_actual { *actual = range; }
            }
            state.rect
        }
    }
);

fn client(bounds: Bounds) -> Retained<Probe> {
    let this = Probe::alloc().set_ivars(RefCell::new(State::new(bounds)));
    unsafe { msg_send![super(this), init] }
}
fn caret() -> NSRect {
    NSRect::new(NSPoint::new(100.0, 200.0), NSSize::new(1.0, 18.0))
}

#[test]
fn native_and_compact_clients_accept_all_composition_effects() {
    for bounds in [Bounds::Cocoa, Bounds::Compact] {
        for text in [
            "a",
            "ni'hao",
            "你好",
            "e\u{301}",
            "𠀀",
            "😄",
            "❤️",
            "👍🏽",
            "🇨🇳",
            "👨‍👩‍👧‍👦",
        ] {
            let client = client(bounds);
            assert!(text_client::apply(
                &client,
                &[
                    Effect::SetMarked(text.to_owned()),
                    Effect::ClearMarked,
                    Effect::Insert(text.to_owned())
                ]
            ));
            let state = client.ivars().borrow();
            assert!(state.failures.is_empty(), "{text}: {:?}", state.failures);
            assert_eq!(
                state.selections,
                [
                    NSRange::new(text.encode_utf16().count(), 0),
                    NSRange::new(0, 0)
                ]
            );
            assert_eq!(state.inserted, [text]);
            assert!(state.marked.is_empty());
        }
    }
}

#[test]
fn standalone_commit_and_cancel_keep_the_same_replacement_contract() {
    let client = client(Bounds::Compact);
    assert!(text_client::apply(
        &client,
        &[Effect::Insert("。".to_owned())]
    ));
    assert!(text_client::apply(
        &client,
        &[Effect::SetMarked("ni".to_owned()), Effect::ClearMarked]
    ));
    assert!(client.ivars().borrow().failures.is_empty());
    assert_eq!(
        client.ivars().borrow().replacements,
        vec![NSRange::new(NSNotFound as usize, 0); 3]
    );
}

#[test]
fn the_old_unsigned_max_sentinel_is_not_a_cocoa_or_compact_range() {
    assert_ne!(NSNotFound as usize, usize::MAX);
    for bounds in [Bounds::Cocoa, Bounds::Compact] {
        assert!(accepts(bounds, NSRange::new(NSNotFound as usize, 0)));
        assert!(!accepts(bounds, NSRange::new(usize::MAX, 0)));
    }
}

#[test]
fn unsupported_or_malformed_selections_never_reach_the_rect_selector() {
    for range in [
        NSRange::new(NSNotFound as usize, 0),
        NSRange::new(NSNotFound as usize, NSNotFound as usize),
        NSRange::new(usize::MAX, 0),
        NSRange::new(3, NSNotFound as usize),
        NSRange::new(3, usize::MAX),
        NSRange::new(NSNotFound as usize - 1, 2),
    ] {
        let client = client(Bounds::Compact);
        client.ivars().borrow_mut().selected = range;
        assert!(text_client::caret_rect(&client).is_none(), "{range:?}");
        assert_eq!(client.ivars().borrow().rect_calls, 0, "{range:?}");
    }
}

#[test]
fn valid_selected_text_queries_a_zero_length_document_caret_range() {
    let client = client(Bounds::Compact);
    client.ivars().borrow_mut().selected = NSRange::new(7, 4);
    assert_eq!(text_client::caret_rect(&client), Some(caret()));
    let state = client.ivars().borrow();
    assert_eq!(
        state.initial_actual,
        Some(NSRange::new(NSNotFound as usize, 0))
    );
    assert_eq!(state.rect_calls, 1);
    assert!(state.failures.is_empty());
}

#[test]
fn clients_that_do_not_fill_optional_actual_range_still_provide_a_caret() {
    let client = client(Bounds::Compact);
    client.ivars().borrow_mut().writes_actual = false;
    assert_eq!(text_client::caret_rect(&client), Some(caret()));
    assert_eq!(
        client.ivars().borrow().initial_actual,
        Some(NSRange::new(NSNotFound as usize, 0))
    );
}

#[test]
fn right_to_left_rectangles_are_standardized_not_discarded() {
    let client = client(Bounds::Cocoa);
    client.ivars().borrow_mut().rect =
        NSRect::new(NSPoint::new(100.0, 200.0), NSSize::new(-20.0, 18.0));
    assert_eq!(
        text_client::caret_rect(&client),
        Some(NSRect::new(
            NSPoint::new(80.0, 200.0),
            NSSize::new(20.0, 18.0)
        ))
    );
}

#[test]
fn invalid_and_overflowing_rectangles_are_not_used_for_native_windows() {
    for rect in [
        NSRect::default(),
        NSRect::new(NSPoint::new(f64::NAN, 0.0), NSSize::new(1.0, 18.0)),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(f64::INFINITY, 18.0)),
        NSRect::new(NSPoint::new(f64::MAX, 0.0), NSSize::new(f64::MAX, 18.0)),
    ] {
        let client = client(Bounds::Cocoa);
        client.ivars().borrow_mut().rect = rect;
        assert!(text_client::caret_rect(&client).is_none());
    }
}
