//! Repository tasks. Installation uses /Library/Input Methods and public TIS
//! registration through the installed Rust executable. No preference rewriting.

mod bundle;
mod emoji;
mod icons;
mod install;
mod launch_services;

use std::process::{Command, ExitCode};

use qiyan_core::product::is_product_identifier;
use qiyan_macos::registration;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(task) = args.next() else {
        eprintln!("usage: cargo run -p xtask -- <fetch-dict|icons|check-icons [bundle]|bundle|install|install-system|register|register-system-cache|sources|doctor|refresh-settings|uninstall|uninstall-user>");
        return ExitCode::FAILURE;
    };
    let icon_bundle = if task == "check-icons" {
        args.next().map(std::path::PathBuf::from)
    } else {
        None
    };
    if args.next().is_some() {
        eprintln!("{task}: unexpected arguments");
        return ExitCode::FAILURE;
    }
    let result = match task.as_str() {
        "fetch-dict" => fetch_dict(),
        "icons" => icons::export(),
        "check-icons" => icons::check_bundle(&icon_bundle.unwrap_or_else(|| {
            bundle::repo_root()
                .join("dist")
                .join(qiyan_core::product::BUNDLE_NAME)
        })),
        "bundle" => bundle::assemble().map(|app| println!("bundle: {}", app.display())),
        "install" | "install-system" => install::install_system(),
        "register" => install::register_installed(&install::system_bundle()),
        "register-system-cache" => install::register_system_cache(),
        "sources" => sources(),
        "doctor" => doctor(),
        "refresh-settings" => install::refresh_settings_cache(),
        "uninstall" => install::uninstall(&install::system_bundle(), true),
        "uninstall-user" => install::user_bundle().and_then(|app| install::uninstall(&app, false)),
        other => Err(format!("unknown task: {other}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{task}: {error}");
            ExitCode::FAILURE
        }
    }
}

fn fetch_dict() -> Result<(), String> {
    const VERSION: &str = "dict-v2.1.2";
    let directory = bundle::repo_root().join("data/msime-dictionary");
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    for file in bundle::DICT_FILES
        .into_iter()
        .filter(|file| *file != emoji::FILE)
    {
        let target = directory.join(file);
        if target.is_file() {
            println!("have {file}");
            continue;
        }
        let partial = directory.join(format!("{file}.partial"));
        let url = format!(
            "https://github.com/metasequoiaime/msime-dictionary/releases/download/{VERSION}/{file}"
        );
        println!("fetch {file}");
        let status = Command::new("curl")
            .args([
                "-fsSL",
                "--retry",
                "5",
                "--retry-all-errors",
                "-C",
                "-",
                "-o",
            ])
            .arg(&partial)
            .arg(&url)
            .status()
            .map_err(|error| error.to_string())?;
        if !status.success() {
            return Err(format!("dictionary download failed for {file}: {status}"));
        }
        std::fs::rename(partial, target).map_err(|error| error.to_string())?;
    }
    emoji::fetch(&directory)?;
    println!("dictionaries in {}", directory.display());
    Ok(())
}

fn sources() -> Result<(), String> {
    let report = registration::inspect()?;
    report.print();
    report.ensure_registered()
}

fn doctor() -> Result<(), String> {
    let target = install::system_bundle();
    let mut installations = 0;
    let mut valid_installation = false;
    for path in [target.clone(), install::user_bundle()?] {
        if !path.exists() {
            println!("{}: not installed", path.display());
            continue;
        }
        installations += 1;
        println!("{}: {}", path.display(), signature_summary(&path));
        match bundle::validate_bundle(&path).and_then(|_| bundle::verify_signature(&path)) {
            Ok(()) => {
                println!("bundle validation: passed");
                valid_installation |= path == target;
            }
            Err(error) => println!("bundle validation: failed: {error}"),
        }
    }
    let records = launch_services::records()?;
    for record in records
        .iter()
        .filter(|record| is_product_identifier(&record.identifier))
    {
        println!(
            "LaunchServices: {} at {}",
            record.identifier,
            record.path.display()
        );
    }
    let competing = launch_services::competing_paths(&records, &target);
    if !competing.is_empty() {
        println!("{} competing/legacy LaunchServices path(s); register refreshes only this product's records", competing.len());
    }
    let report = registration::inspect()?;
    report.print();
    if let Err(error) = install::report_settings_cache() {
        println!("settings cache inspection unavailable: {error}");
    }
    if installations > 1 {
        return Err("multiple Qiyan installations exist; keep only the system copy".to_owned());
    }
    if !valid_installation {
        return Err(
            "no validated system-directory installation of the current bundle exists".to_owned(),
        );
    }
    report.ensure_parent_enabled()
}

fn signature_summary(app: &std::path::Path) -> String {
    let Ok(output) = Command::new("codesign")
        .args(["-dv", "--verbose=2"])
        .arg(app)
        .output()
    else {
        return "signature unreadable".to_owned();
    };
    let text = String::from_utf8_lossy(&output.stderr);
    if text.lines().any(|line| line == "Signature=adhoc") {
        return "ad-hoc".to_owned();
    }
    text.lines()
        .find_map(|line| line.strip_prefix("Authority="))
        .map_or_else(
            || "unsigned or signer unavailable".to_owned(),
            |signer| format!("signed by {signer}"),
        )
}
