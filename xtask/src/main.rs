//! Repository tasks: `cargo xtask <task>`.
//!
//! - `fetch-dict`: download the engine's dictionary package into `data/`.
//! - `bundle`: build the input method and assemble `dist/Qiyan.app`.
//! - `install`: bundle, copy into `~/Library/Input Methods`, register the
//!   input source.
//! - `uninstall`: remove the installed bundle and its registration.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const DICT_VERSION: &str = "dict-v2.1.2";
const DICT_FILES: [&str; 5] = [
    "msime-pinyin.db",
    "msime-english.db",
    "msime-bigram.bin",
    "msime-trigram.bin",
    "msime-scowl_Copyright.txt",
];

const BUNDLE_NAME: &str = "Qiyan.app";
const EXECUTABLE: &str = "qiyan-inputmethod";

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn TISRegisterInputSource(url: *const c_void) -> i32;
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(task) = args.next() else {
        eprintln!("usage: cargo xtask <fetch-dict|bundle|install|install-system|uninstall|sources|doctor>");
        return ExitCode::FAILURE;
    };
    let result = match task.as_str() {
        "fetch-dict" => fetch_dict(),
        "bundle" => bundle().map(|path| {
            println!("bundle: {}", path.display());
        }),
        "install" => install(),
        "install-system" => install_system(),
        "uninstall" => uninstall(),
        "sources" => sources(),
        "doctor" => doctor(),
        other => Err(format!("unknown task: {other}").into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{task}: {error}");
            ExitCode::FAILURE
        }
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits in the workspace")
        .to_path_buf()
}

fn cargo() -> String {
    std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned())
}

fn dictionary_dir() -> PathBuf {
    repo_root().join("data/msime-dictionary")
}

fn fetch_dict() -> Result<(), Box<dyn std::error::Error>> {
    let dir = dictionary_dir();
    std::fs::create_dir_all(&dir)?;
    for file in DICT_FILES {
        let target = dir.join(file);
        if target.is_file() {
            println!("have {file}");
            continue;
        }
        let url = format!(
            "https://github.com/metasequoiaime/msime-dictionary/releases/download/{DICT_VERSION}/{file}"
        );
        println!("fetch {file}");
        // Resume partial transfers: the release host drops long connections.
        let mut attempt = 0;
        loop {
            attempt += 1;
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
                .arg(&target)
                .arg(&url)
                .status()?;
            if status.success() {
                break;
            }
            if attempt >= 5 {
                return Err(format!("curl failed for {url}: {status}").into());
            }
            println!("  retry {attempt} for {file}");
        }
    }
    println!("dictionaries in {}", dir.display());
    Ok(())
}

/// Build the binary and lay out the bundle.
fn bundle() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let root = repo_root();
    let dictionaries = dictionary_dir();
    if !dictionaries.join("msime-pinyin.db").is_file() {
        return Err("dictionaries are missing; run `cargo xtask fetch-dict` first".into());
    }

    println!("building the input method");
    let output = Command::new(cargo())
        .args([
            "build",
            "--release",
            "-p",
            "qiyan-macos",
            "--message-format=json-render-diagnostics",
        ])
        .current_dir(&root)
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "cargo build failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let binary = binary_from_build(&output.stdout)?;

    let app = root.join("dist").join(BUNDLE_NAME);
    if app.exists() {
        std::fs::remove_dir_all(&app)?;
    }
    let contents = app.join("Contents");
    let macos = contents.join("MacOS");
    let resources = contents.join("Resources").join("EngineResources");
    std::fs::create_dir_all(&macos)?;
    std::fs::create_dir_all(&resources)?;

    std::fs::copy(&binary, macos.join(EXECUTABLE))?;
    let template = root.join("platforms/macos/resources/Info.plist");
    let plist = std::fs::read_to_string(&template)?
        .replace("@@EXECUTABLE@@", EXECUTABLE)
        .replace("@@VERSION@@", env!("CARGO_PKG_VERSION"))
        .replace("@@BUILD@@", "1");
    std::fs::write(contents.join("Info.plist"), plist)?;

    for file in DICT_FILES {
        std::fs::copy(dictionaries.join(file), resources.join(file))?;
    }
    // Input source icons live beside the bundle's other resources.
    std::fs::copy(
        root.join("platforms/macos/resources/qiyan.pdf"),
        contents.join("Resources/qiyan.pdf"),
    )?;
    let readme = resources.join("README.md");
    std::fs::write(
        &readme,
        "Dictionary files from metasequoiaime/msime-dictionary.\n\
         Their licences are the data's own: the main dictionary is GPL-3.0, the\n\
         n-gram tables are CC-BY-SA-4.0. See msime-scowl_Copyright.txt and the\n\
         upstream repository for the per-file terms.\n",
    )?;

    sign(&app)?;
    Ok(app)
}

fn binary_from_build(stdout: &[u8]) -> Result<PathBuf, Box<dyn std::error::Error>> {
    for line in String::from_utf8_lossy(stdout).lines() {
        let Ok(message) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if message.get("reason").and_then(|reason| reason.as_str()) == Some("compiler-artifact") {
            if let Some(executable) = message.get("executable").and_then(|path| path.as_str()) {
                return Ok(PathBuf::from(executable));
            }
        }
    }
    Err("cargo reported no executable for the input method".into())
}

/// Sign the bundle. `QIYAN_SIGNING_IDENTITY` names a certificate (a SHA-1, or
/// a name that matches exactly one); without it the bundle is signed ad-hoc,
/// which macOS does not accept as an input source.
fn sign(app: &Path) -> Result<(), Box<dyn std::error::Error>> {
    // Ad-hoc by default: a local build registers without any certificate.
    // Set QIYAN_SIGNING_IDENTITY (a SHA-1) for a Developer ID build.
    let identity = std::env::var("QIYAN_SIGNING_IDENTITY").ok();
    let mut command = Command::new("codesign");
    command.args(["--force", "--deep", "--timestamp=none", "--sign"]);
    match &identity {
        Some(identity) => {
            command.arg(identity);
            println!("signing with {identity}");
        }
        None => {
            command.arg("-");
            println!(
                "signing ad-hoc (fine for local use; set QIYAN_SIGNING_IDENTITY \
                 to a Developer ID before distributing)."
            );
        }
    }
    let status = command.arg(app).status()?;
    if !status.success() {
        return Err(format!("codesign failed: {status}").into());
    }
    verify_signature(app, identity.is_some())?;
    Ok(())
}

/// The development certificate named here, when `QIYAN_SIGNING_IDENTITY` is
/// set to a name rather than a SHA-1: resolving it keeps the flag usable.
#[allow(dead_code)]
fn local_identity() -> Option<String> {
    let output = Command::new("security")
        .args(["find-identity", "-v", "-p", "codesigning"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines().find_map(|line| {
        // `  1) HASH "Qiyan Local Signing"`
        let (_, rest) = line.split_once(')')?;
        let (hash, name) = rest.trim().split_once(' ')?;
        name.contains("Qiyan Local Signing")
            .then(|| hash.trim_matches('"').to_owned())
    })
}

/// Reject a bundle the system will refuse before it reaches the registry.
fn verify_signature(app: &Path, _developer_id: bool) -> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new("codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(app)
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "codesign --verify failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }

    Ok(())
}

fn install() -> Result<(), Box<dyn std::error::Error>> {
    let app = bundle()?;
    let target_dir = user_input_methods()?;
    std::fs::create_dir_all(&target_dir)?;
    let target = target_dir.join(BUNDLE_NAME);
    // Stop the running instance before replacing its bundle.
    let _ = Command::new("pkill").arg("-f").arg(EXECUTABLE).status();
    if target.exists() {
        std::fs::remove_dir_all(&target)?;
    }
    let status = Command::new("ditto").arg(&app).arg(&target).status()?;
    if !status.success() {
        return Err(format!("ditto failed: {status}").into());
    }
    register_input_source(&target)?;

    println!("installed: {}", target.display());
    println!(
        "warning: macOS does not scan ~/Library/Input Methods for input sources; \
         run `cargo xtask install-system` to put it where the system looks."
    );
    Ok(())
}

/// Install into `/Library/Input Methods`, the only directory macOS scans for
/// third-party input methods. Needs an administrator: run it from a terminal.
fn install_system() -> Result<(), Box<dyn std::error::Error>> {
    let app = bundle()?;
    let target = Path::new("/Library/Input Methods").join(BUNDLE_NAME);
    let _ = Command::new("pkill").arg("-f").arg(EXECUTABLE).status();
    let target_str = target.to_str().unwrap_or_default();
    let app_str = app.to_str().unwrap_or_default();
    let mut failed = false;
    for command in [
        vec!["rm", "-rf", target_str],
        vec!["ditto", app_str, target_str],
        vec!["chown", "-R", "root:wheel", target_str],
    ] {
        let status = Command::new("sudo").args(&command).status()?;
        failed |= !status.success();
    }
    if failed {
        return Err("installing into /Library/Input Methods failed".into());
    }
    register_input_source(&target)?;
    // What an installer does that a plain process cannot: write the third-party
    // whitelist as the owner of the file. Without it a source that no earlier
    // login has seen stays out of the list until the next login.
    whitelist_as_root()?;
    refresh_menu_agent();

    forget_settings_cache();
    println!("installed: {}", target.display());
    println!("registry:");
    registered_sources()?;
    Ok(())
}

/// The input source "add" dialog reads a cache the keyboard settings extension
/// loaded when it started; a source registered after that is invisible until
/// the cache is dropped (msime #11992).
fn forget_settings_cache() {
    if let Ok(cache) = Command::new("getconf")
        .arg("DARWIN_USER_CACHE_DIR")
        .output()
    {
        let dir = String::from_utf8_lossy(&cache.stdout).trim().to_owned();
        if !dir.is_empty() {
            let _ = std::fs::remove_dir_all(format!("{dir}com.apple.Keyboard-Settings.extension"));
        }
    }
    let _ = Command::new("killall").arg("KeyboardSettings").status();
}

/// Append this input method to `AppleEnabledThirdPartyInputSources` in the
/// user's preferences, keeping every entry already there.
fn whitelist_as_root() -> Result<(), Box<dyn std::error::Error>> {
    use plist::{Dictionary, Value};

    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    let prefs = PathBuf::from(home).join("Library/Preferences/com.apple.inputsources.plist");
    let mut domain: Dictionary = std::fs::read(&prefs)
        .ok()
        .and_then(|bytes| plist::from_bytes(&bytes).ok())
        .unwrap_or_default();

    let mut list = domain
        .get("AppleEnabledThirdPartyInputSources")
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap_or_default();

    let entry = |kind: &str, mode: Option<&str>| {
        let mut item = Dictionary::new();
        item.insert(
            "Bundle ID".to_owned(),
            Value::String("app.qiyan.inputmethod".to_owned()),
        );
        if let Some(mode) = mode {
            item.insert("Input Mode".to_owned(), Value::String(mode.to_owned()));
        }
        item.insert("InputSourceKind".to_owned(), Value::String(kind.to_owned()));
        Value::Dictionary(item)
    };
    // Compare by identity, not by dictionary equality: two entries with the
    // same keys in another order are the same input source.
    let identity = |value: &Value| {
        let item = value.as_dictionary()?;
        Some((
            item.get("Bundle ID")?.as_string()?.to_owned(),
            item.get("Input Mode")
                .and_then(|mode| mode.as_string())
                .unwrap_or_default()
                .to_owned(),
            item.get("InputSourceKind")?.as_string()?.to_owned(),
        ))
    };
    // Drop entries our earlier identifiers left behind, and repeats.
    list.retain(|value| {
        !identity(value).is_some_and(|(bundle, _, _)| bundle == "app.qiyan.inputmethod")
    });
    for value in [
        entry("Input Mode", Some("app.qiyan.inputmethod.Quanpin")),
        entry("Keyboard Input Method", None),
    ] {
        let wanted = identity(&value);
        if !list.iter().any(|existing| identity(existing) == wanted) {
            list.push(value);
        }
    }
    domain.insert(
        "AppleEnabledThirdPartyInputSources".to_owned(),
        Value::Array(list),
    );

    let staged = std::env::temp_dir().join("qiyan-inputsources.plist");
    let mut bytes = Vec::new();
    plist::to_writer_xml(&mut bytes, &Value::Dictionary(domain))?;
    std::fs::write(&staged, bytes)?;

    let owner = std::env::var("USER").unwrap_or_else(|_| "root".to_owned());
    // Written as root, then handed back: cfprefsd rejects the write from an
    // ordinary process, which is why the TIS call alone is not enough.
    let status = Command::new("sudo")
        .args(["cp"])
        .arg(&staged)
        .arg(&prefs)
        .status()?;
    if !status.success() {
        return Err("writing the input source whitelist failed".into());
    }
    let _ = Command::new("sudo")
        .args(["chown", &format!("{owner}:staff")])
        .arg(&prefs)
        .status();
    let _ = Command::new("killall").arg("cfprefsd").status();
    Ok(())
}

fn uninstall() -> Result<(), Box<dyn std::error::Error>> {
    let target = user_input_methods()?.join(BUNDLE_NAME);
    let _ = Command::new("pkill").arg("-f").arg(EXECUTABLE).status();
    if target.exists() {
        std::fs::remove_dir_all(&target)?;
        println!("removed {}", target.display());
    } else {
        println!("not installed");
    }
    println!("remove it from the input source list if it is still shown there.");
    Ok(())
}

fn user_input_methods() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    Ok(PathBuf::from(home).join("Library/Input Methods"))
}

fn url_of(path: &Path) -> Result<core_foundation::url::CFURL, Box<dyn std::error::Error>> {
    core_foundation::url::CFURL::from_path(path, true)
        .ok_or_else(|| format!("cannot make a file URL for {}", path.display()).into())
}

fn register_input_source(app: &Path) -> Result<(), Box<dyn std::error::Error>> {
    use core_foundation::base::TCFType;
    let url = url_of(app)?;
    let status = unsafe { TISRegisterInputSource(url.as_concrete_TypeRef().cast()) };
    if status != 0 {
        return Err(format!("TISRegisterInputSource returned {status}").into());
    }
    // macOS 12+ keeps third-party sources in a whitelist; the TIS call alone
    // reports success and leaves the source out of the list.
    whitelist_third_party("app.qiyan.inputmethod", "app.qiyan.inputmethod.Quanpin")?;
    refresh_menu_agent();
    Ok(())
}

/// Write the source into `com.apple.inputsources`, keeping existing entries.
fn whitelist_third_party(bundle_id: &str, mode_id: &str) -> Result<(), Box<dyn std::error::Error>> {
    use plist::{Dictionary, Value};

    let existing = Command::new("defaults")
        .args(["export", "com.apple.inputsources", "-"])
        .output()?;
    let mut domain: Dictionary = if existing.status.success() && !existing.stdout.is_empty() {
        plist::from_bytes(&existing.stdout).unwrap_or_default()
    } else {
        Dictionary::new()
    };

    let mut list = domain
        .get("AppleEnabledThirdPartyInputSources")
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap_or_default();

    let entry = |kind: &str, mode: Option<&str>| {
        let mut item = Dictionary::new();
        item.insert("Bundle ID".to_owned(), Value::String(bundle_id.to_owned()));
        if let Some(mode) = mode {
            item.insert("Input Mode".to_owned(), Value::String(mode.to_owned()));
        }
        item.insert("InputSourceKind".to_owned(), Value::String(kind.to_owned()));
        Value::Dictionary(item)
    };

    let wanted = [
        entry("Input Mode", Some(mode_id)),
        entry("Keyboard Input Method", None),
    ];
    for value in wanted {
        if !list.contains(&value) {
            list.push(value);
        }
    }
    domain.insert(
        "AppleEnabledThirdPartyInputSources".to_owned(),
        Value::Array(list),
    );

    let mut bytes = Vec::new();
    plist::to_writer_xml(&mut bytes, &Value::Dictionary(domain))?;
    let mut child = Command::new("defaults")
        .args(["import", "com.apple.inputsources", "-"])
        .stdin(std::process::Stdio::piped())
        .spawn()?;
    use std::io::Write;
    child
        .stdin
        .as_mut()
        .ok_or("defaults import: no stdin")?
        .write_all(&bytes)?;
    let status = child.wait()?;
    if !status.success() {
        return Err(format!("defaults import failed: {status}").into());
    }
    Ok(())
}

/// Make the Text Input menu and the source list read the whitelist again.
fn refresh_menu_agent() {
    for process in ["TextInputMenuAgent", "imklaunchagent"] {
        let _ = Command::new("killall").arg(process).status();
    }
}

// --- Diagnostics ----------------------------------------------------------

/// Where the input method is installed, what signed it, and whether the
/// registry lists it.
fn doctor() -> Result<(), Box<dyn std::error::Error>> {
    let mut seen = Vec::new();
    let locations = [
        user_input_methods()?,
        PathBuf::from("/Library/Input Methods"),
    ];
    for dir in &locations {
        let app = dir.join(BUNDLE_NAME);
        if !app.exists() {
            println!("{}: not installed", dir.display());
            continue;
        }
        seen.push(app.clone());
        let signing = signature_summary(&app);
        println!("{}: {}", app.display(), signing);
    }
    if seen.len() > 1 {
        println!(
            "warning: {} copies share app.qiyan.inputmethod; keep one, or macOS may list neither.",
            seen.len()
        );
    }
    println!("registry:");
    registered_sources()?;
    Ok(())
}

/// The signer of `app`, as `codesign` reports it.
fn signature_summary(app: &Path) -> String {
    let Ok(output) = Command::new("codesign")
        .args(["-dv", "--verbose=2"])
        .arg(app)
        .output()
    else {
        return "unreadable".to_owned();
    };
    let text = String::from_utf8_lossy(&output.stderr);
    let authority = text
        .lines()
        .find_map(|line| line.strip_prefix("Authority="))
        .map(str::to_owned);
    let ad_hoc = text.lines().any(|line| line.trim() == "Signature=adhoc");
    match (ad_hoc, authority) {
        (true, _) => "ad-hoc".to_owned(),
        (false, Some(authority)) => format!("signed by {authority}"),
        (false, None) => "unsigned".to_owned(),
    }
}

// --- Input source inspection ---------------------------------------------

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn TISCreateInputSourceList(properties: *const c_void, include_all: bool) -> *mut c_void;
    fn TISGetInputSourceProperty(source: *const c_void, key: *const c_void) -> *const c_void;
    static kTISPropertyInputSourceID: *const c_void;
    static kTISPropertyInputSourceIsEnabled: *const c_void;
}

/// Every registered input source whose identifier contains `app.qiyan.ime`.
///
/// This is the check that matters after installing: it reads the registry, not
/// the exit status of the registration call.
fn sources() -> Result<(), Box<dyn std::error::Error>> {
    registered_sources()
}

fn registered_sources() -> Result<(), Box<dyn std::error::Error>> {
    use core_foundation::array::CFArray;
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::boolean::CFBoolean;
    use core_foundation::string::CFString;

    let array_ref = unsafe { TISCreateInputSourceList(std::ptr::null(), true) };
    if array_ref.is_null() {
        return Err("TISCreateInputSourceList returned nothing".into());
    }
    let array = unsafe { CFArray::<CFType>::wrap_under_create_rule(array_ref.cast()) };
    let mut found = 0;
    let mut total = 0;
    let verbose = std::env::var_os("QIYAN_TIS_ALL").is_some();
    for item in array.iter() {
        let source = item.as_CFTypeRef();
        let id_ref = unsafe { TISGetInputSourceProperty(source, kTISPropertyInputSourceID) };
        if id_ref.is_null() {
            continue;
        }
        total += 1;
        let id = unsafe { CFString::wrap_under_get_rule(id_ref.cast()) }.to_string();
        if verbose {
            println!("  {id}");
        }
        if !id.contains("qiyan") {
            continue;
        }
        found += 1;
        let enabled_ref =
            unsafe { TISGetInputSourceProperty(source, kTISPropertyInputSourceIsEnabled) };
        let enabled = if enabled_ref.is_null() {
            false
        } else {
            let value = unsafe { CFBoolean::wrap_under_get_rule(enabled_ref.cast()) };
            bool::from(value)
        };
        println!("{id} enabled={enabled}");
    }
    if verbose {
        println!("{total} input sources");
    }
    if found == 0 {
        println!("no qiyan input source is registered");
    }
    Ok(())
}
