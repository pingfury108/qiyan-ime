//! The text side of an InputMethodKit client: marked text, committed text, and
//! where its caret is on screen.
//!
//! `IMKTextInput` is a protocol on the client object rather than a class, and
//! the bindings do not cover it, so the calls go through the runtime directly.

use objc2::msg_send;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSRange, NSRect, NSString};

/// Show `text` as marked text, with the caret at its end.
pub fn set_marked_text(client: &AnyObject, text: &str) {
    let text = NSString::from_str(text);
    let length = text.length();
    let selection = NSRange::new(length, 0);
    let replacement = NSRange::new(usize::MAX, 0);
    unsafe {
        let _: () = msg_send![
            client,
            setMarkedText: &*text,
            selectionRange: selection,
            replacementRange: replacement
        ];
    }
}

/// Remove the marked text.
pub fn clear_marked_text(client: &AnyObject) {
    set_marked_text(client, "");
}

/// Commit `text` at the caret.
pub fn insert_text(client: &AnyObject, text: &str) {
    let text = NSString::from_str(text);
    let replacement = NSRange::new(usize::MAX, 0);
    unsafe {
        let _: () = msg_send![client, insertText: &*text, replacementRange: replacement];
    }
}

/// The caret rectangle in screen coordinates, when the client reports one.
pub fn caret_rect(client: &AnyObject) -> Option<NSRect> {
    let mut actual = NSRange::new(usize::MAX, 0);
    let probe = NSRange::new(usize::MAX, 0);
    let rect: NSRect = unsafe {
        msg_send![
            client,
            firstRectForCharacterRange: probe,
            actualRange: &mut actual
        ]
    };
    let usable = rect.size.width.is_finite()
        && rect.size.height.is_finite()
        && rect.origin.x.is_finite()
        && rect.origin.y.is_finite()
        && (rect.size.width > 0.0 || rect.size.height > 0.0 || rect.origin.x != 0.0);
    usable.then_some(rect)
}
