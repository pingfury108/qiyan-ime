//! Assemble and validate the exact metadata used by the running IMK host.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use plist::Value;
use qiyan_core::product::{
    connection_name, valid_input_method_identifier, BUNDLE_IDENTIFIER, BUNDLE_NAME,
    CONTROLLER_CLASS, DISPLAY_NAME, EXECUTABLE, INPUT_MODE_IDENTIFIER, INPUT_SOURCE_ICON_FILE,
};

pub const DICT_FILES: [&str; 6] = [
    "msime-pinyin.db",
    "msime-english.db",
    "msime-bigram.bin",
    "msime-trigram.bin",
    "msime-scowl_Copyright.txt",
    crate::emoji::FILE,
];

const ICON_FILES: [&str; 1] = [INPUT_SOURCE_ICON_FILE];
const LOCALIZATIONS: [(&str, &str); 2] = [("zh-Hans", DISPLAY_NAME), ("en", "Qiyan")];

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_owned()
}

pub fn render_plist(template: &str) -> Result<String, String> {
    let rendered = render_template(template, DISPLAY_NAME)?;
    let value =
        plist::from_bytes(rendered.as_bytes()).map_err(|error| format!("Info.plist: {error}"))?;
    validate_metadata(&value)?;
    Ok(rendered)
}

fn render_template(template: &str, display_name: &str) -> Result<String, String> {
    let connection = connection_name();
    let mut rendered = template.to_owned();
    for (token, value) in [
        ("@@EXECUTABLE@@", EXECUTABLE),
        ("@@BUNDLE_IDENTIFIER@@", BUNDLE_IDENTIFIER),
        ("@@INPUT_MODE_IDENTIFIER@@", INPUT_MODE_IDENTIFIER),
        ("@@CONNECTION_NAME@@", connection.as_str()),
        ("@@CONTROLLER_CLASS@@", CONTROLLER_CLASS),
        ("@@DISPLAY_NAME@@", display_name),
        ("@@INPUT_SOURCE_ICON_FILE@@", INPUT_SOURCE_ICON_FILE),
        ("@@VERSION@@", env!("CARGO_PKG_VERSION")),
        ("@@BUILD@@", "12"),
    ] {
        rendered = rendered.replace(token, value);
    }
    if rendered.contains("@@") {
        return Err("bundle metadata contains unresolved placeholders".to_owned());
    }
    Ok(rendered)
}

fn validate_localization(value: &Value, display_name: &str) -> Result<(), String> {
    for key in [
        "CFBundleName",
        "CFBundleDisplayName",
        BUNDLE_IDENTIFIER,
        INPUT_MODE_IDENTIFIER,
    ] {
        expect_string(value, key, display_name)?;
    }
    Ok(())
}

fn render_localization(template: &str, display_name: &str) -> Result<String, String> {
    let rendered = render_template(template, display_name)?;
    let value = plist::from_bytes(rendered.as_bytes())
        .map_err(|error| format!("InfoPlist.strings: {error}"))?;
    validate_localization(&value, display_name)?;
    Ok(rendered)
}

fn validate_localizations(resources: &Path) -> Result<(), String> {
    for (locale, display_name) in LOCALIZATIONS {
        let path = resources.join(format!("{locale}.lproj/InfoPlist.strings"));
        let value =
            Value::from_file(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        validate_localization(&value, display_name)
            .map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}

pub fn validate_metadata(value: &Value) -> Result<(), String> {
    if !valid_input_method_identifier(BUNDLE_IDENTIFIER) {
        return Err("bundle identifier must contain a complete .inputmethod. segment".to_owned());
    }
    let connection = connection_name();
    for (key, expected) in [
        ("CFBundleIdentifier", BUNDLE_IDENTIFIER),
        ("CFBundleName", DISPLAY_NAME),
        ("CFBundleDisplayName", DISPLAY_NAME),
        ("CFBundleDevelopmentRegion", "zh-Hans"),
        ("TISInputSourceID", BUNDLE_IDENTIFIER),
        ("CFBundleExecutable", EXECUTABLE),
        ("InputMethodConnectionName", connection.as_str()),
        ("InputMethodServerControllerClass", CONTROLLER_CLASS),
        ("TISIntendedLanguage", "zh-Hans"),
        ("tsInputMethodIconFileKey", INPUT_SOURCE_ICON_FILE),
    ] {
        expect_string(value, key, expected)?;
    }
    if value
        .as_dictionary()
        .is_some_and(|dict| dict.contains_key("InputMethodServerDelegateClass"))
    {
        return Err(
            "the controller handles events directly; an extra delegate would divert IMK callbacks"
                .to_owned(),
        );
    }
    if !enabled_flag(get(value, "LSBackgroundOnly")?) {
        return Err("the input method must be a background-only app".to_owned());
    }
    let locales = get(value, "CFBundleLocalizations")?
        .as_array()
        .ok_or("bundle localizations must be an array")?;
    if locales.len() != LOCALIZATIONS.len()
        || !LOCALIZATIONS
            .iter()
            .all(|(locale, _)| locales.iter().any(|item| item.as_string() == Some(*locale)))
    {
        return Err("bundle localizations must match the packaged language resources".to_owned());
    }
    expect_hans_repertoire(get(value, "tsInputMethodCharacterRepertoireKey")?)?;
    let modes = get(get(value, "ComponentInputModeDict")?, "tsInputModeListKey")?;
    let mode = get(modes, INPUT_MODE_IDENTIFIER)?;
    expect_string(mode, "TISInputSourceID", INPUT_MODE_IDENTIFIER)?;
    expect_string(mode, "TISIntendedLanguage", "zh-Hans")?;
    expect_string(mode, "tsInputModeScriptKey", "smSimpChinese")?;
    for key in [
        "tsInputModeMenuIconFileKey",
        "tsInputModeAlternateMenuIconFileKey",
        "tsInputModePaletteIconFileKey",
    ] {
        expect_string(mode, key, INPUT_SOURCE_ICON_FILE)?;
    }
    expect_hans_repertoire(get(mode, "tsInputModeCharacterRepertoireKey")?)?;
    if !enabled_flag(get(mode, "tsInputModeIsVisibleKey")?) {
        return Err("the Simplified Chinese mode is not visible".to_owned());
    }
    let order = get(
        get(value, "ComponentInputModeDict")?,
        "tsVisibleInputModeOrderedArrayKey",
    )?
    .as_array()
    .ok_or("input mode order must be an array")?;
    if order.len() != 1 || order[0].as_string() != Some(INPUT_MODE_IDENTIFIER) {
        return Err(
            "input mode order does not match the declared Simplified Chinese mode".to_owned(),
        );
    }
    Ok(())
}

fn enabled_flag(value: &Value) -> bool {
    value
        .as_boolean()
        .unwrap_or_else(|| value.as_signed_integer() == Some(1))
}

fn expect_hans_repertoire(value: &Value) -> Result<(), String> {
    let scripts = value
        .as_array()
        .ok_or("character repertoire must be an array")?;
    if !scripts
        .iter()
        .any(|script| script.as_string() == Some("Hans"))
    {
        return Err("character repertoire must include Hans".to_owned());
    }
    Ok(())
}

fn get<'a>(value: &'a Value, key: &str) -> Result<&'a Value, String> {
    value
        .as_dictionary()
        .and_then(|dictionary| dictionary.get(key))
        .ok_or_else(|| format!("bundle metadata is missing {key}"))
}

fn expect_string(value: &Value, key: &str, expected: &str) -> Result<(), String> {
    let actual = get(value, key)?.as_string();
    if actual != Some(expected) {
        return Err(format!(
            "bundle metadata {key}: expected {expected}, got {actual:?}"
        ));
    }
    Ok(())
}

pub fn read_metadata(app: &Path) -> Result<Value, String> {
    Value::from_file(app.join("Contents/Info.plist"))
        .map_err(|error| format!("{}: {error}", app.display()))
}

pub fn validate_bundle(app: &Path) -> Result<(), String> {
    validate_metadata(&read_metadata(app)?)?;
    let binary = app.join("Contents/MacOS").join(EXECUTABLE);
    let metadata =
        std::fs::metadata(&binary).map_err(|error| format!("{}: {error}", binary.display()))?;
    if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
        return Err("input method binary is not executable".to_owned());
    }
    for path in ICON_FILES
        .iter()
        .map(|file| app.join("Contents/Resources").join(file))
        .chain(
            DICT_FILES
                .iter()
                .map(|file| app.join("Contents/Resources/EngineResources").join(file)),
        )
    {
        if !path.is_file() {
            return Err(format!("bundle resource is missing: {}", path.display()));
        }
    }
    let resources = app.join("Contents/Resources");
    validate_icon_resources(&resources)?;
    validate_localizations(&resources)?;
    crate::emoji::validate(&resources.join("EngineResources").join(crate::emoji::FILE))?;
    validate_emoji_notices(&resources.join("Licenses"))?;
    Ok(())
}

fn validate_emoji_notices(licenses: &Path) -> Result<(), String> {
    for file in crate::emoji::NOTICES {
        let expected = repo_root()
            .join("platforms/macos/resources/Licenses")
            .join(file);
        let actual = licenses.join(file);
        if std::fs::read(&actual).map_err(|error| format!("{}: {error}", actual.display()))?
            != std::fs::read(expected).map_err(|error| error.to_string())?
        {
            return Err(format!("Emoji notice differs: {file}"));
        }
    }
    Ok(())
}

fn validate_icon_resources(resources: &Path) -> Result<(), String> {
    let stem = Path::new(INPUT_SOURCE_ICON_FILE)
        .file_stem()
        .expect("icon stem")
        .to_string_lossy();
    for entry in std::fs::read_dir(resources).map_err(|error| error.to_string())? {
        let path = entry.map_err(|error| error.to_string())?.path();
        if path
            .extension()
            .is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("svg"))
        {
            return Err(format!(
                "SVG design sources must not be packaged as native icon resources: {}",
                path.display()
            ));
        }
        let name = path
            .file_name()
            .expect("resource filename")
            .to_string_lossy();
        if name.starts_with(stem.as_ref()) && name != INPUT_SOURCE_ICON_FILE {
            return Err(format!(
                "ambiguous native icon representation: {}",
                path.display()
            ));
        }
    }
    Ok(())
}

pub fn assemble() -> Result<PathBuf, String> {
    let root = repo_root();
    let dictionaries = root.join("data/msime-dictionary");
    for file in DICT_FILES {
        if !dictionaries.join(file).is_file() {
            return Err(format!(
                "missing {file}; run cargo run -p xtask -- fetch-dict"
            ));
        }
    }
    println!("building the input method");
    let output = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args([
            "build",
            "--locked",
            "--release",
            "-p",
            "qiyan-macos",
            "--bin",
            EXECUTABLE,
            "--message-format=json-render-diagnostics",
        ])
        .current_dir(&root)
        .output()
        .map_err(|error| error.to_string())?;
    check_output("cargo build", &output)?;
    let binary = binary_from_build(&output.stdout)?;
    let app = root.join("dist").join(BUNDLE_NAME);
    if app.exists() {
        std::fs::remove_dir_all(&app).map_err(|error| error.to_string())?;
    }
    let contents = app.join("Contents");
    let resources = contents.join("Resources/EngineResources");
    std::fs::create_dir_all(contents.join("MacOS")).map_err(|error| error.to_string())?;
    std::fs::create_dir_all(&resources).map_err(|error| error.to_string())?;
    std::fs::copy(binary, contents.join("MacOS").join(EXECUTABLE))
        .map_err(|error| error.to_string())?;
    let template = std::fs::read_to_string(root.join("platforms/macos/resources/Info.plist"))
        .map_err(|error| error.to_string())?;
    std::fs::write(contents.join("Info.plist"), render_plist(&template)?)
        .map_err(|error| error.to_string())?;
    for file in DICT_FILES {
        std::fs::copy(dictionaries.join(file), resources.join(file))
            .map_err(|error| error.to_string())?;
    }
    for file in ICON_FILES {
        std::fs::copy(
            root.join("platforms/macos/resources").join(file),
            contents.join("Resources").join(file),
        )
        .map_err(|error| error.to_string())?;
    }
    let strings = std::fs::read_to_string(root.join("platforms/macos/resources/InfoPlist.strings"))
        .map_err(|error| error.to_string())?;
    for (locale, display_name) in LOCALIZATIONS {
        let directory = contents.join("Resources").join(format!("{locale}.lproj"));
        std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
        std::fs::write(
            directory.join("InfoPlist.strings"),
            render_localization(&strings, display_name)?,
        )
        .map_err(|error| error.to_string())?;
    }
    crate::emoji::validate(&resources.join(crate::emoji::FILE))?;
    let licenses = contents.join("Resources/Licenses");
    std::fs::create_dir_all(&licenses).map_err(|error| error.to_string())?;
    for file in crate::emoji::NOTICES {
        std::fs::copy(
            root.join("platforms/macos/resources/Licenses").join(file),
            licenses.join(file),
        )
        .map_err(|error| error.to_string())?;
    }
    std::fs::write(resources.join("README.md"),
        "Data from metasequoiaime/msime-dictionary dict-v2.1.2. Main dictionary: GPL-3.0; n-gram tables: CC-BY-SA-4.0. See upstream per-file licenses and msime-scowl_Copyright.txt. This development bundle is not a complete distribution license package.\n")
        .map_err(|error| error.to_string())?;
    validate_bundle(&app)?;
    crate::icons::check_bundle(&app)?;
    sign(&app)?;
    Ok(app)
}

pub fn binary_from_build(stdout: &[u8]) -> Result<PathBuf, String> {
    for line in String::from_utf8_lossy(stdout).lines() {
        let Ok(message) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if message["reason"] == "compiler-artifact" && message["target"]["name"] == EXECUTABLE {
            if let Some(executable) = message["executable"].as_str() {
                return Ok(PathBuf::from(executable));
            }
        }
    }
    Err(format!("cargo reported no executable for {EXECUTABLE}"))
}

pub fn signing_identity(explicit: Option<&str>) -> Result<&str, String> {
    match explicit {
        None => Ok("-"),
        Some(identity) if !identity.trim().is_empty() => Ok(identity),
        _ => Err("QIYAN_SIGNING_IDENTITY is empty; unset it for ad-hoc signing".to_owned()),
    }
}

fn sign(app: &Path) -> Result<(), String> {
    let explicit = std::env::var("QIYAN_SIGNING_IDENTITY").ok();
    let identity = signing_identity(explicit.as_deref())?;
    println!(
        "signing with {}",
        if identity == "-" { "ad-hoc" } else { identity }
    );
    let output = Command::new("codesign")
        .args(["--force", "--timestamp=none", "--sign", identity])
        .arg(app)
        .output()
        .map_err(|error| error.to_string())?;
    check_output("codesign", &output)?;
    verify_signature(app)
}

pub fn verify_signature(app: &Path) -> Result<(), String> {
    let output = Command::new("codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(app)
        .output()
        .map_err(|error| error.to_string())?;
    check_output("codesign --verify", &output)
}

pub fn check_output(context: &str, output: &Output) -> Result<(), String> {
    if !output.status.success() {
        return Err(format!(
            "{context} failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metadata() -> Value {
        plist::from_bytes(
            render_plist(include_str!("../../platforms/macos/resources/Info.plist"))
                .unwrap()
                .as_bytes(),
        )
        .unwrap()
    }

    #[test]
    fn template_is_fully_rendered_with_shared_identifiers() {
        let value = metadata();
        validate_metadata(&value).unwrap();
        assert_eq!(
            value.as_dictionary().unwrap()["CFBundleIdentifier"].as_string(),
            Some(BUNDLE_IDENTIFIER)
        );
    }

    #[test]
    fn a_svg_source_or_same_basename_image_is_rejected() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(directory.path().join(INPUT_SOURCE_ICON_FILE), b"pdf").unwrap();
        validate_icon_resources(directory.path()).unwrap();
        let svg = directory.path().join("qiyan.svg");
        std::fs::write(&svg, b"svg").unwrap();
        assert!(validate_icon_resources(directory.path()).is_err());
        std::fs::remove_file(svg).unwrap();
        let png = Path::new(INPUT_SOURCE_ICON_FILE).with_extension("png");
        std::fs::write(directory.path().join(png), b"png").unwrap();
        assert!(validate_icon_resources(directory.path()).is_err());
    }

    #[test]
    fn the_direct_controller_cannot_be_paired_with_an_empty_event_delegate() {
        let mut data = metadata();
        assert!(!data
            .as_dictionary()
            .unwrap()
            .contains_key("InputMethodServerDelegateClass"));
        data.as_dictionary_mut().unwrap().insert(
            "InputMethodServerDelegateClass".to_owned(),
            Value::String("QiyanInputServerDelegate".to_owned()),
        );
        assert!(validate_metadata(&data).is_err());
    }

    #[test]
    fn old_menu_icon_names_cannot_pass_metadata_validation() {
        let mut data = metadata();
        data.as_dictionary_mut().unwrap().insert(
            "tsInputMethodIconFileKey".to_owned(),
            Value::String("qiyan.pdf".to_owned()),
        );
        assert!(validate_metadata(&data).is_err());
        let mut data = metadata();
        data.as_dictionary_mut()
            .unwrap()
            .get_mut("ComponentInputModeDict")
            .unwrap()
            .as_dictionary_mut()
            .unwrap()
            .get_mut("tsInputModeListKey")
            .unwrap()
            .as_dictionary_mut()
            .unwrap()
            .get_mut(INPUT_MODE_IDENTIFIER)
            .unwrap()
            .as_dictionary_mut()
            .unwrap()
            .insert(
                "tsInputModeMenuIconFileKey".to_owned(),
                Value::String("qiyan.pdf".to_owned()),
            );
        assert!(validate_metadata(&data).is_err());
    }

    #[test]
    fn both_languages_name_the_parent_and_mode_not_just_the_app() {
        for (_, name) in LOCALIZATIONS {
            let rendered = render_localization(
                include_str!("../../platforms/macos/resources/InfoPlist.strings"),
                name,
            )
            .unwrap();
            assert!(!rendered.contains("@@"));
            let value: Value = plist::from_bytes(rendered.as_bytes()).unwrap();
            validate_localization(&value, name).unwrap();
        }
    }

    #[test]
    fn a_missing_mode_name_cannot_pass_localization_validation() {
        let rendered = render_localization(
            include_str!("../../platforms/macos/resources/InfoPlist.strings"),
            DISPLAY_NAME,
        )
        .unwrap();
        let mut value: Value = plist::from_bytes(rendered.as_bytes()).unwrap();
        value
            .as_dictionary_mut()
            .unwrap()
            .remove(INPUT_MODE_IDENTIFIER);
        assert!(validate_localization(&value, DISPLAY_NAME)
            .unwrap_err()
            .contains(INPUT_MODE_IDENTIFIER));
        value.as_dictionary_mut().unwrap().insert(
            INPUT_MODE_IDENTIFIER.to_owned(),
            Value::String(INPUT_MODE_IDENTIFIER.to_owned()),
        );
        assert!(validate_localization(&value, DISPLAY_NAME).is_err());
    }

    #[test]
    fn missing_localization_resources_are_rejected() {
        let directory = tempfile::tempdir().unwrap();
        assert!(validate_localizations(directory.path()).is_err());
        for (locale, name) in LOCALIZATIONS {
            let path = directory.path().join(format!("{locale}.lproj"));
            std::fs::create_dir_all(&path).unwrap();
            std::fs::write(
                path.join("InfoPlist.strings"),
                render_localization(
                    include_str!("../../platforms/macos/resources/InfoPlist.strings"),
                    name,
                )
                .unwrap(),
            )
            .unwrap();
        }
        validate_localizations(directory.path()).unwrap();
        std::fs::remove_file(directory.path().join("en.lproj/InfoPlist.strings")).unwrap();
        assert!(validate_localizations(directory.path()).is_err());
    }

    #[test]
    fn an_app_name_or_locale_drift_cannot_pass_bundle_validation() {
        for (key, value) in [
            ("CFBundleDisplayName", Value::String("Other".to_owned())),
            ("CFBundleLocalizations", Value::Array(Vec::new())),
        ] {
            let mut data = metadata();
            data.as_dictionary_mut()
                .unwrap()
                .insert(key.to_owned(), value);
            assert!(validate_metadata(&data).is_err());
        }
    }

    #[test]
    fn old_identifiers_and_connection_drift_are_rejected() {
        for (key, old) in [
            ("CFBundleIdentifier", "app.qiyan.inputmethod"),
            ("InputMethodConnectionName", "Other_Connection"),
            ("InputMethodConnectionName", "QiyanIME_Connection"),
        ] {
            let mut value = metadata();
            value
                .as_dictionary_mut()
                .unwrap()
                .insert(key.to_owned(), Value::String(old.to_owned()));
            assert!(validate_metadata(&value).is_err());
        }
    }

    #[test]
    fn traditional_chinese_misclassification_is_rejected() {
        let mut value = metadata();
        value.as_dictionary_mut().unwrap().insert(
            "TISIntendedLanguage".to_owned(),
            Value::String("zh-Hant".to_owned()),
        );
        assert!(validate_metadata(&value).is_err());
    }

    #[test]
    fn background_only_and_hans_repertoire_are_required() {
        let mut value = metadata();
        value
            .as_dictionary_mut()
            .unwrap()
            .remove("LSBackgroundOnly");
        assert!(validate_metadata(&value).is_err());
        let mut value = metadata();
        value.as_dictionary_mut().unwrap().insert(
            "tsInputMethodCharacterRepertoireKey".to_owned(),
            Value::Array(vec![Value::String("Latn".to_owned())]),
        );
        assert!(validate_metadata(&value).is_err());
    }

    #[test]
    fn unresolved_placeholders_are_rejected() {
        assert!(render_plist("@@UNKNOWN@@").is_err());
    }

    #[test]
    fn dependency_executables_are_not_mistaken_for_the_input_method() {
        let output = br#"{"reason":"compiler-artifact","target":{"name":"build-script-build"},"executable":"/tmp/wrong"}
{"reason":"compiler-artifact","target":{"name":"qiyan-inputmethod"},"executable":"/tmp/right"}"#;
        assert_eq!(binary_from_build(output).unwrap(), Path::new("/tmp/right"));
        assert!(binary_from_build(b"not json").is_err());
    }

    #[test]
    fn local_signing_defaults_to_ad_hoc_without_certificate_lookup() {
        assert_eq!(signing_identity(None).unwrap(), "-");
        assert_eq!(
            signing_identity(Some("certificate-hash")).unwrap(),
            "certificate-hash"
        );
        assert!(signing_identity(Some(" ")).is_err());
    }

    #[test]
    fn emoji_notices_must_be_present_and_unaltered() {
        let directory = tempfile::tempdir().unwrap();
        assert!(validate_emoji_notices(directory.path()).is_err());
        for file in crate::emoji::NOTICES {
            std::fs::copy(
                repo_root()
                    .join("platforms/macos/resources/Licenses")
                    .join(file),
                directory.path().join(file),
            )
            .unwrap();
        }
        validate_emoji_notices(directory.path()).unwrap();
        std::fs::write(directory.path().join("Unicode-License-V3.txt"), "altered").unwrap();
        assert!(validate_emoji_notices(directory.path()).is_err());
    }

    #[test]
    fn missing_bundle_resources_are_not_accepted() {
        let directory = tempfile::tempdir().unwrap();
        let app = directory.path().join(BUNDLE_NAME);
        std::fs::create_dir_all(app.join("Contents")).unwrap();
        std::fs::write(
            app.join("Contents/Info.plist"),
            render_plist(include_str!("../../platforms/macos/resources/Info.plist")).unwrap(),
        )
        .unwrap();
        assert!(validate_bundle(&app).is_err());
    }
}
