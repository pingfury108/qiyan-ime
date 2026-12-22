//! A hidden, local NSTextView validates the production IMK transport against
//! an actual Cocoa text widget. No source selection or synthetic app keys.

use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSTextInputClient, NSTextView};
use objc2_foundation::{NSObject, NSPoint, NSRange, NSRect, NSSize, NSString};
use serde::Serialize;

use crate::text_client;
use qiyan_core::Effect;

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "QiyanCocoaTextClientProbe"]
    #[ivars = Retained<NSTextView>]
    struct CocoaClient;
    unsafe impl NSObjectProtocol for CocoaClient {}
    impl CocoaClient {
        #[unsafe(method(setMarkedText:selectionRange:replacementRange:))]
        fn mark(&self, text: &NSString, selection: NSRange, replacement: NSRange) {
            // SAFETY: the retained view implements the NSTextInputClient selector.
            unsafe { let _: () = msg_send![&**self.ivars(), setMarkedText: text,
                selectedRange: selection, replacementRange: replacement]; }
        }
        #[unsafe(method(insertText:replacementRange:))]
        fn insert(&self, text: &NSString, replacement: NSRange) {
            unsafe { let _: () = msg_send![&**self.ivars(), insertText: text, replacementRange: replacement]; }
        }
    }
);

#[derive(Serialize)]
pub struct CocoaReport {
    pub committed: String,
    pub document: String,
    pub selection: usize,
    pub marked_cleared: bool,
    pub replaced_selection: bool,
}

pub fn inspect() -> Result<Vec<CocoaReport>, String> {
    let mtm = MainThreadMarker::new().ok_or("Cocoa probe requires the main thread")?;
    NSApplication::sharedApplication(mtm)
        .setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    let mut reports = Vec::new();
    for (committed, replaced_selection) in [
        ("你好", false),
        ("❤️", false),
        ("👨‍👩‍👧‍👦", false),
        ("你好", true),
        ("你好，", false),
        ("你好,", false),
    ] {
        let view = NSTextView::initWithFrame(
            NSTextView::alloc(mtm),
            NSRect::new(NSPoint::default(), NSSize::new(300.0, 80.0)),
        );
        view.setString(&NSString::from_str(if replaced_selection {
            "前选后"
        } else {
            "前后"
        }));
        view.setSelectedRange(NSRange::new(1, usize::from(replaced_selection)));
        let allocated = CocoaClient::alloc(mtm).set_ivars(view.clone());
        let client: Retained<CocoaClient> = unsafe { msg_send![super(allocated), init] };
        if !text_client::apply(&client, &[Effect::SetMarked("ni'hao".to_owned())])
            || view.string().to_string() != "前ni'hao后"
        {
            return Err("Cocoa preedit did not replace the current selection".to_owned());
        }
        if !text_client::apply(
            &client,
            &[Effect::ClearMarked, Effect::Insert(committed.to_owned())],
        ) {
            return Err("Cocoa commit selectors unavailable".to_owned());
        }
        let document = view.string().to_string();
        let selection = view.selectedRange().location;
        let marked_cleared = !view.hasMarkedText();
        if document != format!("前{committed}后")
            || selection != 1 + committed.encode_utf16().count()
            || !marked_cleared
        {
            return Err(
                "Cocoa commit damaged surrounding text or UTF-16 caret placement".to_owned(),
            );
        }
        reports.push(CocoaReport {
            committed: committed.to_owned(),
            document,
            selection,
            marked_cleared,
            replaced_selection,
        });
    }
    Ok(reports)
}
