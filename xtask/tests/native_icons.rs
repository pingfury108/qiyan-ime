//! Run AppKit on each child process's main thread, never the test worker thread.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use qiyan_core::product::INPUT_SOURCE_ICON_FILE;
use qiyan_macos::icons::IconReport;

fn fixture() -> (tempfile::TempDir, PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let app = directory.path().join("IconProbe.bundle");
    let resources = app.join("Contents/Resources");
    std::fs::create_dir_all(&resources).unwrap();
    let mut metadata = plist::Dictionary::new();
    for (key, value) in [
        ("CFBundleIdentifier", "app.qiyan.tests.icons"),
        ("CFBundleName", "Icon Probe"),
        ("CFBundlePackageType", "BNDL"),
    ] {
        metadata.insert(key.to_owned(), plist::Value::String(value.to_owned()));
    }
    plist::Value::Dictionary(metadata)
        .to_file_xml(app.join("Contents/Info.plist"))
        .unwrap();
    std::fs::write(
        resources.join(INPUT_SOURCE_ICON_FILE),
        include_bytes!("../../platforms/macos/resources/QiyanInputSourceTemplate.pdf"),
    )
    .unwrap();
    (directory, app)
}

fn check(app: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg("check-icons")
        .arg(app)
        .output()
        .unwrap()
}

fn report(output: &Output) -> IconReport {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "invalid report: {error}; stderr={}",
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

#[test]
fn dedicated_pdf_loads_as_one_16_point_template_representation() {
    let (_directory, app) = fixture();
    let output = check(&app);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = report(&output);
    report.ensure_valid().unwrap();
    assert_eq!(report.named.width, 16.0);
    assert_eq!(report.named.height, 16.0);
    assert!(report.named.is_template);
    assert_eq!(report.named.representation_count, 1);
    assert!(report.named.menu_height < 48.0);
    assert_eq!(report.explicit.width, 16.0);
    assert_eq!(report.explicit.representation_count, 1);
}

#[test]
fn same_basename_svg_reproduces_the_oversized_native_menu_and_fails() {
    let (_directory, app) = fixture();
    let baseline = check(&app);
    assert!(baseline.status.success());
    let baseline = report(&baseline);
    let svg = Path::new(INPUT_SOURCE_ICON_FILE).with_extension("svg");
    std::fs::write(app.join("Contents/Resources").join(svg),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><circle cx="32" cy="32" r="24" fill="#000000"/></svg>"##).unwrap();
    let output = check(&app);
    assert!(!output.status.success());
    let report = report(&output);
    assert_eq!(report.named.width, 64.0);
    assert_eq!(report.named.height, 64.0);
    assert_eq!(report.named.representation_count, 2);
    assert!(report.named.menu_height > baseline.named.menu_height + 16.0);
    assert!(String::from_utf8_lossy(&output.stderr).contains("expected 16 × 16 pt"));
}

#[test]
fn a_missing_native_image_fails_instead_of_becoming_a_blank_success() {
    let (_directory, app) = fixture();
    std::fs::remove_file(app.join("Contents/Resources").join(INPUT_SOURCE_ICON_FILE)).unwrap();
    let output = check(&app);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("native image resource is missing"));
}

#[test]
fn extra_arguments_are_rejected_before_inspecting_the_bundle() {
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["check-icons", "/missing.bundle", "unexpected"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unexpected arguments"));
}
