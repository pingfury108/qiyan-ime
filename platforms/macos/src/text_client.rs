//! IMKTextInput calls shared by the real host and the native pipeline checks.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, Sel};
use objc2::{msg_send, sel};
use objc2_foundation::{NSRange, NSRect, NSString};
use qiyan_core::Effect;

fn supports(client: &AnyObject, selector: Sel) -> bool {
    // SAFETY: NSObject's selector query is valid for every IMK client proxy.
    let supported: Bool = unsafe { msg_send![client, respondsToSelector: selector] };
    supported.as_bool()
}

/// Check the whole batch before changing the client, rather than applying half
/// a commit and then finding an unsupported selector.
pub fn apply(client: &AnyObject, effects: &[Effect]) -> bool {
    let marks = effects
        .iter()
        .any(|effect| matches!(effect, Effect::SetMarked(_) | Effect::ClearMarked));
    let inserts = effects
        .iter()
        .any(|effect| matches!(effect, Effect::Insert(_)));
    if (marks && !supports(client, sel!(setMarkedText:selectionRange:replacementRange:)))
        || (inserts && !supports(client, sel!(insertText:replacementRange:)))
    {
        return false;
    }
    for effect in effects {
        match effect {
            Effect::SetMarked(text) => set_marked_text(client, text),
            Effect::ClearMarked => set_marked_text(client, ""),
            Effect::Insert(text) => insert_text(client, text),
        }
    }
    true
}

fn set_marked_text(client: &AnyObject, text: &str) {
    let text = NSString::from_str(text);
    let selection = NSRange::new(text.length(), 0);
    let replacement = NSRange::new(usize::MAX, 0);
    // SAFETY: apply verified the selector; NSString uses UTF-16 for the range.
    unsafe {
        let _: () = msg_send![client, setMarkedText: &*text, selectionRange: selection, replacementRange: replacement];
    }
}

fn insert_text(client: &AnyObject, text: &str) {
    let text = NSString::from_str(text);
    let replacement = NSRange::new(usize::MAX, 0);
    // SAFETY: apply verified the selector and the standard replacement range.
    unsafe {
        let _: () = msg_send![client, insertText: &*text, replacementRange: replacement];
    }
}

/// IMK's documented index 0 means the current inline session/selection. Do not
/// use NSNotFound as a character index or send optional selectors blindly.
pub fn caret_rect(client: &AnyObject) -> Option<NSRect> {
    if supports(
        client,
        sel!(attributesForCharacterIndex:lineHeightRectangle:),
    ) {
        let mut rect = NSRect::default();
        unsafe {
            let _: Option<Retained<AnyObject>> = msg_send![client, attributesForCharacterIndex: 0usize, lineHeightRectangle: &mut rect];
        }
        if usable(rect) {
            return Some(rect);
        }
    }
    if supports(client, sel!(selectedRange))
        && supports(client, sel!(firstRectForCharacterRange:actualRange:))
    {
        let selection: NSRange = unsafe { msg_send![client, selectedRange] };
        if selection.location != usize::MAX {
            let mut actual = NSRange::new(usize::MAX, 0);
            let rect: NSRect = unsafe {
                msg_send![client, firstRectForCharacterRange: NSRange::new(selection.location, 0), actualRange: &mut actual]
            };
            if usable(rect) {
                return Some(rect);
            }
        }
    }
    None
}

fn usable(rect: NSRect) -> bool {
    rect.origin.x.is_finite()
        && rect.origin.y.is_finite()
        && rect.size.width.is_finite()
        && rect.size.height.is_finite()
        && (rect.size.width > 0.0 || rect.size.height > 0.0)
}
