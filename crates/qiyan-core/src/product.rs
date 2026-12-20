//! Product identity shared by bundle assembly, the macOS host and diagnostics.

pub const BUNDLE_IDENTIFIER: &str = "app.qiyan.inputmethod.Qiyan";
pub const INPUT_MODE_IDENTIFIER: &str = "app.qiyan.inputmethod.Qiyan.Hans";
pub fn connection_name() -> String {
    format!("{BUNDLE_IDENTIFIER}_Connection")
}
pub const CONTROLLER_CLASS: &str = "QiyanInputController";
pub const DELEGATE_CLASS: &str = "QiyanInputServerDelegate";
pub const BUNDLE_NAME: &str = "Qiyan.app";
pub const DISPLAY_NAME: &str = "栖言输入法";
pub const INPUT_SOURCE_ICON_FILE: &str = "QiyanInputSourceTemplate.pdf";
pub const INPUT_SOURCE_ICON_SIZE: u32 = 16;
pub const EXECUTABLE: &str = "qiyan-inputmethod";
pub const LEGACY_BUNDLE_IDENTIFIERS: [&str; 2] = ["app.qiyan.ime", "app.qiyan.inputmethod"];

/// The established IMK discovery convention requires a literal .inputmethod.
/// segment with a product name after it, not an identifier ending in inputmethod.
pub fn valid_input_method_identifier(identifier: &str) -> bool {
    let parts: Vec<_> = identifier.split('.').collect();
    !parts.iter().any(|part| part.is_empty())
        && parts.iter().enumerate().any(|(index, part)| {
            *part == "inputmethod" && index > 0 && index <= 2 && index + 1 < parts.len()
        })
}

pub fn is_product_identifier(identifier: &str) -> bool {
    identifier == BUNDLE_IDENTIFIER || LEGACY_BUNDLE_IDENTIFIERS.contains(&identifier)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_identity_matches_the_discovery_convention() {
        assert!(valid_input_method_identifier(BUNDLE_IDENTIFIER));
        assert_eq!(INPUT_MODE_IDENTIFIER, format!("{BUNDLE_IDENTIFIER}.Hans"));
    }

    #[test]
    fn the_native_icon_has_a_dedicated_template_name_and_point_size() {
        assert!(INPUT_SOURCE_ICON_FILE.ends_with("Template.pdf"));
        assert_ne!(INPUT_SOURCE_ICON_FILE, "qiyan.pdf");
        assert_eq!(INPUT_SOURCE_ICON_SIZE, 16);
    }

    #[test]
    fn connection_name_is_derived_from_the_bundle_identifier() {
        assert_eq!(connection_name(), "app.qiyan.inputmethod.Qiyan_Connection");
        assert_ne!(connection_name(), "QiyanIME_Connection");
    }

    #[test]
    fn an_inputmethod_word_at_the_end_is_not_sufficient() {
        for identifier in [
            "app.qiyan.ime",
            "app.qiyan.inputmethod",
            "app.qiyan.Qiyan.inputmethod",
        ] {
            assert!(!valid_input_method_identifier(identifier), "{identifier}");
        }
    }

    #[test]
    fn malformed_and_late_segments_are_rejected() {
        for identifier in [
            "inputmethod.Qiyan",
            "app..inputmethod.Qiyan",
            "app.qiyan.ime.inputmethod.Qiyan",
        ] {
            assert!(!valid_input_method_identifier(identifier), "{identifier}");
        }
        assert!(valid_input_method_identifier("app.inputmethod.Qiyan"));
    }

    #[test]
    fn cleanup_only_matches_our_exact_identifiers() {
        assert!(is_product_identifier(BUNDLE_IDENTIFIER));
        assert!(is_product_identifier("app.qiyan.ime"));
        assert!(!is_product_identifier("app.qiyan.inputmethod.Other"));
        assert!(!is_product_identifier("com.sogou.inputmethod.sogou"));
    }
}
