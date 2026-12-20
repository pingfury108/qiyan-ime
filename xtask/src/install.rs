//! System-directory installation with staging, fail-fast replacement and
//! rollback. System discovery runs as root; user activation runs as the login
//! user. Neither path rewrites preferences or directly modifies cache files.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::Duration;

use qiyan_core::product::{is_product_identifier, BUNDLE_NAME, EXECUTABLE};

use crate::{bundle, launch_services};

pub fn system_bundle() -> PathBuf {
    Path::new("/Library/Input Methods").join(BUNDLE_NAME)
}

pub fn user_bundle() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    Ok(PathBuf::from(home)
        .join("Library/Input Methods")
        .join(BUNDLE_NAME))
}

pub fn install_system() -> Result<(), String> {
    let target = system_bundle();
    if user_bundle()?.exists() {
        return Err("a user-directory Qiyan.app also exists; run uninstall-user before installing the system copy".to_owned());
    }
    let had_previous = target.exists();
    if had_previous {
        ensure_owned_bundle(&target)?;
    }
    let source = bundle::assemble()?;
    // Authorize only after the local build passed. Ad-hoc signing does not
    // consult a keychain.
    sudo("-v", &[])?;
    let directory = target.parent().expect("system installation directory");
    let staging = directory.join(format!(".Qiyan-install-{}", std::process::id()));
    let staged = staging.join(BUNDLE_NAME);
    let backup = directory.join(format!(".Qiyan-backup-{}.app", std::process::id()));
    if staging.exists() || backup.exists() {
        return Err("staging or backup path already exists; refusing to overwrite it".to_owned());
    }
    sudo("mkdir", &["-p".as_ref(), &staging])?;
    let replacement = (|| {
        sudo("ditto", &[&source, &staged])?;
        sudo("chown", &["-R".as_ref(), "root:wheel".as_ref(), &staged])?;
        bundle::validate_bundle(&staged)?;
        bundle::verify_signature(&staged)?;
        stop_installed(&target)?;
        swap_with_backup(&staged, &target, &backup, had_previous, |from, to| {
            sudo("mv", &[from, to])
        })
    })();
    let cleanup = sudo("rm", &["-rf".as_ref(), &staging]);
    replacement?;
    cleanup?;
    println!("bundle installed: {}", target.display());
    if let Err(error) = register_installed(&target) {
        if had_previous {
            eprintln!("previous bundle retained at {}", backup.display());
        }
        return Err(format!(
            "bundle installed, but registration failed: {error}"
        ));
    }
    if had_previous {
        sudo("rm", &["-rf".as_ref(), &backup])?;
    }
    if let Err(error) = refresh_settings_cache() {
        eprintln!("registration succeeded; settings cache was not refreshed: {error}");
    }
    Ok(())
}

pub fn register_installed(target: &Path) -> Result<(), String> {
    bundle::validate_bundle(target)?;
    bundle::verify_signature(target)?;
    launch_services::refresh_installed(target)?;
    // Sandboxed clients read the system-domain source cache. Registering only
    // as the login user updates a different cache, which they cannot see.
    let helper = std::env::current_exe().map_err(|error| error.to_string())?;
    let status = Command::new("sudo")
        .arg(helper)
        .arg("register-system-cache")
        .status()
        .map_err(|error| error.to_string())?;
    if !status.success() {
        return Err(format!("system-domain registration failed: {status}"));
    }
    let status = Command::new(target.join("Contents/MacOS").join(EXECUTABLE))
        .arg("--register-input-source")
        .status()
        .map_err(|error| error.to_string())?;
    if !status.success() {
        return Err(format!(
            "installed input method's registration command exited {status}"
        ));
    }
    // Every probe is a new process, so the registering process's local cache
    // cannot hide disappearance or loss of the parent's enabled state.
    let report = qiyan_macos::registration::verify_stable(
        || inspect_installed(target),
        3,
        || sleep(Duration::from_secs(2)),
    )?;
    report.print();
    println!("registration and parent activation verified by 3 independent probes; open 简体中文 in System Settings › Keyboard › Text Input › Input Sources");
    Ok(())
}

/// Refresh system-domain discovery through TIS, not by editing the cache.
/// This command is deliberately separate from user activation and installation.
pub fn register_system_cache() -> Result<(), String> {
    let output = Command::new("/usr/bin/id")
        .arg("-u")
        .output()
        .map_err(|error| error.to_string())?;
    bundle::check_output("id -u", &output)?;
    require_root(&String::from_utf8_lossy(&output.stdout))?;
    let target = system_bundle();
    ensure_owned_bundle(&target)?;
    bundle::validate_bundle(&target)?;
    bundle::verify_signature(&target)?;
    launch_services::refresh_installed(&target)?;
    let report = qiyan_macos::registration::register_only(
        &mut qiyan_macos::registration::NativeRegistry,
        &target,
    )?;
    report.ensure_registered()?;
    println!("system registry: discovered {} source(s); this is root's discovery scope, not the login user's enabled state", report.sources.len());
    println!("system-domain TIS registration completed; no user activation or selection was attempted, and no cache file was edited directly");
    Ok(())
}

fn require_root(uid: &str) -> Result<(), String> {
    if uid.trim() != "0" {
        return Err("system-domain registration requires root; run sudo ./target/debug/xtask register-system-cache".to_owned());
    }
    Ok(())
}

fn inspect_installed(
    target: &Path,
) -> Result<qiyan_macos::registration::RegistrationReport, String> {
    let output = Command::new(target.join("Contents/MacOS").join(EXECUTABLE))
        .arg("--input-source-json")
        .output()
        .map_err(|error| error.to_string())?;
    bundle::check_output("independent registry probe", &output)?;
    let sources = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("invalid registry probe output: {error}"))?;
    Ok(qiyan_macos::registration::RegistrationReport::new(sources))
}

pub fn uninstall(target: &Path, system: bool) -> Result<(), String> {
    if !target.exists() {
        println!("not installed: {}", target.display());
        return Ok(());
    }
    ensure_owned_bundle(target)?;
    stop_installed(target)?;
    launch_services::unregister(target)?;
    if system {
        sudo("rm", &["-rf".as_ref(), target])?;
    } else {
        std::fs::remove_dir_all(target).map_err(|error| error.to_string())?;
    }
    println!(
        "removed {}; personal data and system preferences were not changed",
        target.display()
    );
    println!("remove the input source in System Settings if it is still enabled");
    Ok(())
}

fn ensure_owned_bundle(target: &Path) -> Result<(), String> {
    if std::fs::symlink_metadata(target)
        .map_err(|error| error.to_string())?
        .file_type()
        .is_symlink()
    {
        return Err(format!(
            "refusing to replace a symlink: {}",
            target.display()
        ));
    }
    let metadata = bundle::read_metadata(target)?;
    let identifier = metadata
        .as_dictionary()
        .and_then(|value| value.get("CFBundleIdentifier"))
        .and_then(plist::Value::as_string)
        .ok_or("installed bundle has no identifier")?;
    if !is_product_identifier(identifier) {
        return Err(format!(
            "refusing to change another product's bundle: {identifier}"
        ));
    }
    Ok(())
}

fn sudo(program: &str, args: &[&Path]) -> Result<(), String> {
    let status = Command::new("sudo")
        .arg(program)
        .args(args)
        .status()
        .map_err(|error| error.to_string())?;
    if !status.success() {
        return Err(format!("sudo {program} failed: {status}"));
    }
    Ok(())
}

fn process_pattern(target: &Path) -> String {
    let executable = target.join("Contents/MacOS").join(EXECUTABLE);
    let mut pattern = String::from("^");
    for ch in executable.to_string_lossy().chars() {
        if ".[](){}*+?^$|\\".contains(ch) {
            pattern.push('\\');
        }
        pattern.push(ch);
    }
    pattern.push_str("([[:space:]]|$)");
    pattern
}

fn is_running(pattern: &str) -> Result<bool, String> {
    let output = Command::new("pgrep")
        .args(["-f", pattern])
        .output()
        .map_err(|error| error.to_string())?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err("could not determine whether the installed input method is running".to_owned()),
    }
}

fn stop_installed(target: &Path) -> Result<(), String> {
    let pattern = process_pattern(target);
    if !is_running(&pattern)? {
        return Ok(());
    }
    let status = Command::new("pkill")
        .args(["-f", &pattern])
        .status()
        .map_err(|error| error.to_string())?;
    if !status.success() && status.code() != Some(1) {
        return Err("could not stop the installed input method; no files were replaced".to_owned());
    }
    for _ in 0..50 {
        if !is_running(&pattern)? {
            return Ok(());
        }
        sleep(Duration::from_millis(100));
    }
    Err("input method is still running; no files were replaced".to_owned())
}

fn swap_with_backup(
    staged: &Path,
    target: &Path,
    backup: &Path,
    had_previous: bool,
    mut rename: impl FnMut(&Path, &Path) -> Result<(), String>,
) -> Result<(), String> {
    if had_previous {
        rename(target, backup)?;
    }
    if let Err(error) = rename(staged, target) {
        if had_previous {
            if let Err(rollback) = rename(backup, target) {
                return Err(format!(
                    "replacement failed: {error}; rollback failed: {rollback}; backup: {}",
                    backup.display()
                ));
            }
        }
        return Err(error);
    }
    Ok(())
}

/// Identify the cache the running settings extension actually maps. This is
/// read-only; system-owned cache files are never removed.
pub fn report_settings_cache() -> Result<(), String> {
    let output = Command::new("pgrep")
        .args(["-x", "KeyboardSettings"])
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.code() == Some(1) {
        println!("keyboard settings extension is not running; active cache is unknown");
        return Ok(());
    }
    bundle::check_output("pgrep KeyboardSettings", &output)?;
    for pid in String::from_utf8_lossy(&output.stdout).split_whitespace() {
        let output = Command::new("lsof")
            .args(["-a", "-p", pid, "-Fn"])
            .output()
            .map_err(|error| error.to_string())?;
        bundle::check_output("lsof KeyboardSettings", &output)?;
        let paths = parse_cache_files(&String::from_utf8_lossy(&output.stdout));
        if paths.is_empty() {
            println!("no input-source cache mapping found for KeyboardSettings {pid}");
        }
        for path in paths {
            println!(
                "keyboard settings active cache: {} (read-only inspection)",
                path.display()
            );
        }
    }
    Ok(())
}

fn parse_cache_files(output: &str) -> Vec<PathBuf> {
    output
        .lines()
        .filter_map(|line| line.strip_prefix('n'))
        .map(PathBuf::from)
        .filter(|path| {
            path.is_absolute()
                && path.file_name().is_some_and(|name| {
                    name == "com.apple.IntlDataCache.le.kbdx"
                        || name == "com.apple.IntlDataCache.le"
                })
        })
        .collect()
}

fn clear_user_cache_files(directory: &Path) -> Result<usize, String> {
    let mut removed = 0;
    for name in [
        "com.apple.IntlDataCache.le.kbdx",
        "com.apple.IntlDataCache.le",
    ] {
        match std::fs::remove_file(
            directory
                .join("com.apple.Keyboard-Settings.extension")
                .join(name),
        ) {
            Ok(()) => removed += 1,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(removed)
}

/// Refresh only existing user-cache files after settings exits. An empty or
/// different cache location is not evidence that the add dialog was refreshed.
pub fn refresh_settings_cache() -> Result<(), String> {
    report_settings_cache()?;
    for process in ["System Settings", "KeyboardSettings"] {
        let output = Command::new("pgrep")
            .args(["-x", process])
            .output()
            .map_err(|error| error.to_string())?;
        match output.status.code() {
            Some(0) => return Err("close System Settings completely and reopen it to reload the input-source list; no active cache was changed".to_owned()),
            Some(1) => {},
            _ => return Err("could not check whether keyboard settings is running".to_owned()),
        }
    }
    let output = Command::new("getconf")
        .arg("DARWIN_USER_CACHE_DIR")
        .output()
        .map_err(|error| error.to_string())?;
    bundle::check_output("getconf", &output)?;
    let cache = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    if !cache.is_absolute() {
        return Err("invalid user cache path".to_owned());
    }
    let removed = clear_user_cache_files(&cache)?;
    if removed == 0 {
        return Err("no matching user-cache files existed; no caches were changed. System cache was left untouched; reopen System Settings to reload the list".to_owned());
    }
    println!("removed {removed} user-cache file(s); reopen settings to check the list. System cache was left untouched");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_registration_requires_root_not_the_login_user() {
        assert!(require_root("0\n").is_ok());
        assert!(require_root("501\n").is_err());
        assert!(require_root("").is_err());
    }

    #[test]
    fn failed_replacement_restores_the_previous_bundle() {
        let mut calls = Vec::new();
        let result = swap_with_backup(
            Path::new("staged"),
            Path::new("target"),
            Path::new("backup"),
            true,
            |from, to| {
                calls.push((from.to_owned(), to.to_owned()));
                if from == Path::new("staged") {
                    Err("copy failed".to_owned())
                } else {
                    Ok(())
                }
            },
        );
        assert!(result.is_err());
        assert_eq!(
            calls,
            [
                ("target", "backup"),
                ("staged", "target"),
                ("backup", "target")
            ]
            .map(|(from, to)| (PathBuf::from(from), PathBuf::from(to)))
        );
    }

    #[test]
    fn failed_backup_does_not_attempt_replacement() {
        let mut calls = 0;
        assert!(swap_with_backup(
            Path::new("staged"),
            Path::new("target"),
            Path::new("backup"),
            true,
            |_, _| {
                calls += 1;
                Err("backup failed".to_owned())
            }
        )
        .is_err());
        assert_eq!(calls, 1);
    }

    #[test]
    fn first_install_does_not_try_to_move_a_missing_previous_bundle() {
        let mut calls = 0;
        swap_with_backup(
            Path::new("staged"),
            Path::new("target"),
            Path::new("backup"),
            false,
            |from, to| {
                calls += 1;
                assert_eq!(from, Path::new("staged"));
                assert_eq!(to, Path::new("target"));
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(calls, 1);
    }

    #[test]
    fn reports_the_actual_system_cache_mapping_without_rewriting_it() {
        let output = "p123\nn/System/Library/Caches/com.apple.IntlDataCache.le.kbdx\nn/tmp/other.cache\nnrelative/com.apple.IntlDataCache.le\n";
        assert_eq!(
            parse_cache_files(output),
            vec![PathBuf::from(
                "/System/Library/Caches/com.apple.IntlDataCache.le.kbdx"
            )]
        );
    }

    #[test]
    fn a_missing_user_cache_is_not_reported_as_a_refresh() {
        let directory = tempfile::tempdir().unwrap();
        assert_eq!(clear_user_cache_files(directory.path()).unwrap(), 0);
    }

    #[test]
    fn only_the_two_user_cache_files_are_removed() {
        let directory = tempfile::tempdir().unwrap();
        let extension = directory
            .path()
            .join("com.apple.Keyboard-Settings.extension");
        std::fs::create_dir(&extension).unwrap();
        for name in [
            "com.apple.IntlDataCache.le",
            "com.apple.IntlDataCache.le.kbdx",
            "unrelated.cache",
        ] {
            std::fs::write(extension.join(name), "test").unwrap();
        }
        assert_eq!(clear_user_cache_files(directory.path()).unwrap(), 2);
        assert!(extension.join("unrelated.cache").is_file());
    }

    #[test]
    fn stop_pattern_targets_only_this_installed_executable() {
        assert_eq!(
            process_pattern(Path::new("/Library/Input Methods/Qiyan.app")),
            "^/Library/Input Methods/Qiyan\\.app/Contents/MacOS/qiyan-inputmethod([[:space:]]|$)"
        );
    }
}
