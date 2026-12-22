//! Actual NSTextView checks execute on the subprocess main thread, not a test worker.
use std::process::Command;

#[test]
fn native_cocoa_text_widget_preserves_surroundings_selection_and_emoji() {
    let output = Command::new(env!("CARGO_BIN_EXE_qiyan-inputmethod"))
        .arg("--check-text-client")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let cases = report.as_array().unwrap();
    assert_eq!(cases.len(), 6);
    for case in cases {
        let committed = case["committed"].as_str().unwrap();
        assert_eq!(case["document"], format!("前{committed}后"));
        assert_eq!(case["selection"], 1 + committed.encode_utf16().count());
        assert_eq!(case["marked_cleared"], true);
    }
    assert!(cases.iter().any(|case| case["replaced_selection"] == true));
}
