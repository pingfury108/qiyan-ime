use std::process::Command;

#[test]
fn native_candidate_container_clips_children_to_real_transparent_corners() {
    let output = Command::new(env!("CARGO_BIN_EXE_qiyan-inputmethod"))
        .arg("--check-candidate-appearance")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["radius"], 10.0);
    assert_eq!(report["masks_to_bounds"], true);
    assert_eq!(report["transparent"], true);
    assert_eq!(report["can_become_key"], false);
    assert_eq!(report["can_become_main"], false);
    assert_eq!(
        report["center_alpha"], 1.0,
        "test must actually render opaque content"
    );
    for alpha in report["corner_alpha"].as_array().unwrap() {
        assert_eq!(alpha, 0.0, "corner must be transparent, not painted white");
    }
}

#[test]
fn every_controller_uses_the_same_candidate_surface() {
    let output = Command::new(env!("CARGO_BIN_EXE_qiyan-inputmethod"))
        .arg("--check-candidate-sharing")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["same_surface"], true);
}
