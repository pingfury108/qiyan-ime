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
    assert_eq!(menus.as_array().unwrap().len(), 4);
    for (index, checked, punctuation) in [(0, 0, 3), (1, 0, 4), (2, 1, 3), (3, 1, 4)] {
        let items = menus[index].as_array().unwrap();
        assert_eq!(items.len(), 7);
        assert_eq!(
            items.iter().filter(|item| item["checked"] == true).count(),
            2
        );
        assert_eq!(items[checked]["checked"], true);
        assert_eq!(items[0]["action"], "selectChinese:");
        assert_eq!(items[1]["action"], "selectEnglish:");
        assert_eq!(items[0]["enabled"], true);
        assert_eq!(items[1]["enabled"], true);
        assert_eq!(items[punctuation]["checked"], true);
        assert_eq!(items[3]["title"], "中文输入时使用中文标点");
        assert_eq!(items[4]["title"], "中文输入时使用英文标点");
        assert_eq!(items[3]["action"], "selectChinesePunctuation:");
        assert_eq!(items[4]["action"], "selectEnglishPunctuation:");
        assert_eq!(items[3]["enabled"], true);
        assert_eq!(items[4]["enabled"], true);
        for index in [2, 5, 6] {
            assert!(items[index]["action"].is_null());
        }
        assert_eq!(items[6]["enabled"], false);
        assert_eq!(items[6]["title"], "Shift / Shift+Space 切换中英文");
    }
}
