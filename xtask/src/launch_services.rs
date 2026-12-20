//! Scope LaunchServices cleanup to this product's exact current and legacy IDs.
//! Physical bundle copies and LaunchServices registrations are separate things.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use qiyan_core::product::{is_product_identifier, BUNDLE_IDENTIFIER};

const LSREGISTER: &str = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleRecord {
    pub path: PathBuf,
    pub identifier: String,
}

pub fn parse_records(dump: &str) -> Vec<BundleRecord> {
    let mut path = None;
    let mut result = Vec::new();
    for line in dump.lines() {
        if let Some(value) = line.strip_prefix("path:") {
            let value = value.trim();
            let value = value
                .rsplit_once(" (0x")
                .filter(|(_, suffix)| {
                    suffix.ends_with(')')
                        && suffix[..suffix.len() - 1]
                            .chars()
                            .all(|ch| ch.is_ascii_hexdigit())
                })
                .map_or(value, |(path, _)| path);
            path = Path::new(value).is_absolute().then(|| PathBuf::from(value));
        } else if let Some(identifier) = line.strip_prefix("identifier:") {
            if let Some(path) = path.take() {
                result.push(BundleRecord {
                    path,
                    identifier: identifier.trim().to_owned(),
                });
            }
        }
    }
    result
}

pub fn competing_paths(records: &[BundleRecord], installed: &Path) -> Vec<PathBuf> {
    records
        .iter()
        .filter(|record| is_product_identifier(&record.identifier))
        .filter(|record| record.path != installed || record.identifier != BUNDLE_IDENTIFIER)
        .map(|record| record.path.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub fn records() -> Result<Vec<BundleRecord>, String> {
    let output = Command::new(LSREGISTER)
        .arg("-dump")
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "lsregister -dump failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(parse_records(&String::from_utf8_lossy(&output.stdout)))
}

pub fn refresh_installed(installed: &Path) -> Result<(), String> {
    for path in competing_paths(&records()?, installed) {
        println!(
            "dropping competing LaunchServices registration: {}",
            path.display()
        );
        run("-u", &path)?;
    }
    run("-f", installed)
}

pub fn unregister(path: &Path) -> Result<(), String> {
    run("-u", path)
}

fn run(action: &str, path: &Path) -> Result<(), String> {
    let output = Command::new(LSREGISTER)
        .arg(action)
        .arg(path)
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "lsregister {action} {} failed: {}",
            path.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_paths_with_spaces_and_parentheses_without_an_address() {
        let dump = "path: /Library/Input Methods/Qiyan (dev).app (0xa12)\nname: Qiyan\nidentifier: app.qiyan.inputmethod.Qiyan\npath: /tmp/Qiyan (test).app\nidentifier: app.qiyan.ime\n";
        let records = parse_records(dump);
        assert_eq!(
            records[0].path,
            Path::new("/Library/Input Methods/Qiyan (dev).app")
        );
        assert_eq!(records[1].path, Path::new("/tmp/Qiyan (test).app"));
    }

    #[test]
    fn removes_dist_and_legacy_registrations_but_not_other_products() {
        let dump = "path: /Library/Input Methods/Qiyan.app (0x1)\nidentifier: app.qiyan.inputmethod.Qiyan\npath: /repo/dist/Qiyan.app (0x2)\nidentifier: app.qiyan.inputmethod.Qiyan\npath: /old/Qiyan.app (0x3)\nidentifier: app.qiyan.inputmethod\npath: /Library/Input Methods/Squirrel.app (0x4)\nidentifier: im.rime.inputmethod.Squirrel\npath: /Other.app (0x5)\nidentifier: app.qiyan.inputmethod.Other\n";
        assert_eq!(
            competing_paths(
                &parse_records(dump),
                Path::new("/Library/Input Methods/Qiyan.app")
            ),
            vec![
                PathBuf::from("/old/Qiyan.app"),
                PathBuf::from("/repo/dist/Qiyan.app")
            ]
        );
    }

    #[test]
    fn an_old_identifier_at_the_installed_path_needs_refresh_too() {
        let dump = "path: /Library/Input Methods/Qiyan.app\nidentifier: app.qiyan.inputmethod\n";
        assert_eq!(
            competing_paths(
                &parse_records(dump),
                Path::new("/Library/Input Methods/Qiyan.app")
            ),
            vec![PathBuf::from("/Library/Input Methods/Qiyan.app")]
        );
    }

    #[test]
    fn rejects_relative_paths_and_unpaired_identifiers() {
        assert!(parse_records(
            "identifier: app.qiyan.ime\npath: relative.app\nidentifier: app.qiyan.ime\n"
        )
        .is_empty());
    }

    #[test]
    fn competing_paths_are_deduplicated() {
        let record = BundleRecord {
            path: PathBuf::from("/tmp/Qiyan.app"),
            identifier: BUNDLE_IDENTIFIER.to_owned(),
        };
        assert_eq!(
            competing_paths(
                &[record.clone(), record],
                Path::new("/Library/Input Methods/Qiyan.app")
            )
            .len(),
            1
        );
    }
}
