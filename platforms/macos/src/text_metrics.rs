//! Measure shaped text, including Emoji sequences, using the system font.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSFont, NSFontAttributeName, NSStringDrawing};
use objc2_foundation::{NSDictionary, NSString};

pub fn width(text: &str, size: f64) -> f64 {
    let font = NSFont::systemFontOfSize(size);
    // SAFETY: the exported key is a font attribute and its value is an NSFont.
    let attributes: Retained<NSDictionary<NSString, AnyObject>> =
        unsafe { NSDictionary::from_slices(&[NSFontAttributeName], &[&*font]) };
    unsafe {
        NSString::from_str(text)
            .sizeWithAttributes(Some(&attributes))
            .width
            .ceil()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_sequences_are_measured_as_shaped_glyphs_not_scalar_counts() {
        let single = width("😀", 16.0);
        assert!(single > 0.0);
        for sequence in ["❤️", "👍🏽", "🇨🇳", "👨‍👩‍👧‍👦"] {
            let measured = width(sequence, 16.0);
            assert!(
                measured > 0.0 && measured <= single * 1.5,
                "{sequence}: {measured}, single: {single}"
            );
        }
    }

    #[test]
    fn ordinary_text_and_empty_annotations_are_measured() {
        assert_eq!(width("", 11.0), 0.0);
        assert!(width("你好", 16.0) > width("你", 16.0));
        assert!(width("ni han", 11.0) > 0.0);
    }
}
