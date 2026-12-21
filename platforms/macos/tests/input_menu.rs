use std::process::Command;

#[test]
fn native_menu_has_one_checked_mode_and_live_actions() {
    // The subprocess executes AppKit on its main thread without an IMK server.
    let output = Command::new(env!("CARGO_BIN_EXE_qiyan-inputmethod"))
        .arg("--check-input-menu")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let menus: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    for (index, checked) in [(0, 0), (1, 1)] {
        let items = menus[index].as_array().unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(
            items.iter().filter(|item| item["checked"] == true).count(),
            1
        );
        assert_eq!(items[checked]["checked"], true);
        assert_eq!(items[0]["action"], "selectChinese:");
        assert_eq!(items[1]["action"], "selectEnglish:");
        assert_eq!(items[0]["enabled"], true);
        assert_eq!(items[1]["enabled"], true);
        assert_eq!(items[2]["enabled"], false);
        assert!(items[2]["action"].is_null());
    }
}
