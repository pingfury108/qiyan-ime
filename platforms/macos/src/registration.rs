//! Register through Carbon TIS and verify discovery independently of activation.
//! All native calls must run serially on the main thread. No preferences are
//! rewritten and no input source is selected on the user's behalf.

use std::path::Path;

use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::string::{CFString, CFStringRef};
use core_foundation::url::{CFURLRef, CFURL};
use qiyan_core::product::{BUNDLE_IDENTIFIER, INPUT_MODE_IDENTIFIER};

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn TISRegisterInputSource(location: CFURLRef) -> i32;
    fn TISCopyCurrentKeyboardInputSource() -> CFTypeRef;
    fn TISEnableInputSource(source: CFTypeRef) -> i32;
    fn TISCreateInputSourceList(properties: CFDictionaryRef, include_all: u8) -> CFArrayRef;
    fn TISGetInputSourceProperty(source: CFTypeRef, key: CFStringRef) -> CFTypeRef;
    static kTISPropertyBundleID: CFStringRef;
    static kTISPropertyInputSourceID: CFStringRef;
    static kTISPropertyInputSourceType: CFStringRef;
    static kTISPropertyInputSourceLanguages: CFStringRef;
    static kTISPropertyInputSourceIsEnabled: CFStringRef;
    static kTISPropertyInputSourceIsEnableCapable: CFStringRef;
    static kTISPropertyInputSourceIsSelectCapable: CFStringRef;
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InputSource {
    pub identifier: String,
    pub bundle_identifier: String,
    pub source_type: String,
    pub languages: Vec<String>,
    pub enabled: bool,
    pub selectable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegistrationState {
    Missing,
    Incomplete,
    ParentDisabled,
    RegisteredDisabled,
    Ready,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistrationReport {
    pub sources: Vec<InputSource>,
    pub state: RegistrationState,
}

impl RegistrationReport {
    pub fn new(sources: Vec<InputSource>) -> Self {
        let parent = sources.iter().find(|source| {
            source.bundle_identifier == BUNDLE_IDENTIFIER && source.identifier == BUNDLE_IDENTIFIER
        });
        let mode = sources.iter().find(|source| {
            source.bundle_identifier == BUNDLE_IDENTIFIER
                && source.identifier == INPUT_MODE_IDENTIFIER
                && source.selectable
        });
        let state = match (parent, mode) {
            (None, None) if sources.is_empty() => RegistrationState::Missing,
            (Some(parent), Some(_)) if !parent.enabled => RegistrationState::ParentDisabled,
            (Some(_), Some(mode)) if mode.enabled => RegistrationState::Ready,
            (Some(_), Some(_)) => RegistrationState::RegisteredDisabled,
            _ => RegistrationState::Incomplete,
        };
        Self { sources, state }
    }

    pub fn ensure_registered(&self) -> Result<(), String> {
        match self.state {
            RegistrationState::Ready
            | RegistrationState::RegisteredDisabled
            | RegistrationState::ParentDisabled => Ok(()),
            _ => Err(format!(
                "input source registration is {:?}: expected {BUNDLE_IDENTIFIER} and selectable {INPUT_MODE_IDENTIFIER}; TIS returned {} matching source(s)",
                self.state, self.sources.len()
            )),
        }
    }

    pub fn ensure_parent_enabled(&self) -> Result<(), String> {
        self.ensure_registered()?;
        if self.state == RegistrationState::ParentDisabled {
            return Err(
                "parent input method is still disabled after enabling; registration is not usable"
                    .to_owned(),
            );
        }
        Ok(())
    }

    fn parent_is_disabled(&self) -> bool {
        self.sources.iter().any(|source| {
            source.identifier == BUNDLE_IDENTIFIER
                && source.bundle_identifier == BUNDLE_IDENTIFIER
                && !source.enabled
        })
    }

    pub fn print(&self) {
        println!("registry: {:?}", self.state);
        for source in &self.sources {
            println!(
                "{} enabled={} selectable={} type={} languages={:?}",
                source.identifier,
                source.enabled,
                source.selectable,
                source.source_type,
                source.languages
            );
        }
        match self.state {
            RegistrationState::ParentDisabled => println!("registered, but parent input method is disabled; not yet available for use"),
            RegistrationState::RegisteredDisabled => println!("parent enabled, mode disabled: add 栖言输入法 under 简体中文 in System Settings › Keyboard › Text Input › Input Sources"),
            _ => {}
        }
    }
}

pub trait Registry {
    fn register(&mut self, bundle: &Path) -> Result<(), String>;
    fn sources(&mut self) -> Result<Vec<InputSource>, String>;
    /// Enable only this product's parent, never its modes or the current source.
    fn enable_parent(&mut self) -> Result<(), String>;
}

pub struct NativeRegistry;

/// Read the selected source rather than mistaking enabled sources for selection.
pub fn current_source() -> Result<InputSource, String> {
    // SAFETY: Copy returns an owned TIS reference; no selection is changed.
    unsafe {
        let source = TISCopyCurrentKeyboardInputSource();
        if source.is_null() {
            return Err("no current keyboard input source".to_owned());
        }
        let source = CFType::wrap_under_create_rule(source);
        Ok(describe_source(source.as_CFTypeRef()))
    }
}

unsafe fn describe_source(source: CFTypeRef) -> InputSource {
    InputSource {
        identifier: string_property(source, kTISPropertyInputSourceID),
        bundle_identifier: string_property(source, kTISPropertyBundleID),
        source_type: string_property(source, kTISPropertyInputSourceType),
        languages: language_property(source),
        enabled: bool_property(source, kTISPropertyInputSourceIsEnabled),
        selectable: bool_property(source, kTISPropertyInputSourceIsSelectCapable),
    }
}

impl Registry for NativeRegistry {
    fn register(&mut self, bundle: &Path) -> Result<(), String> {
        let url = CFURL::from_path(bundle, true)
            .ok_or_else(|| format!("cannot make a file URL for {}", bundle.display()))?;
        // SAFETY: CFURL is alive for the synchronous call; callers serialize
        // TIS access on the process main thread.
        let status = unsafe { TISRegisterInputSource(url.as_concrete_TypeRef()) };
        if status != 0 {
            return Err(format!("TISRegisterInputSource returned {status}"));
        }
        Ok(())
    }

    fn sources(&mut self) -> Result<Vec<InputSource>, String> {
        let Some(array) = native_sources() else {
            return Ok(Vec::new());
        };
        let mut result = Vec::new();
        for item in array.iter() {
            let source = item.as_CFTypeRef();
            unsafe {
                result.push(describe_source(source));
            }
        }
        Ok(result)
    }

    fn enable_parent(&mut self) -> Result<(), String> {
        let array = native_sources().ok_or("parent input method is not registered")?;
        for item in array.iter() {
            let source = item.as_CFTypeRef();
            // SAFETY: TIS objects and their properties stay alive through the
            // synchronous enable call; only the exact parent ID is accepted.
            unsafe {
                if string_property(source, kTISPropertyInputSourceID) != BUNDLE_IDENTIFIER
                    || string_property(source, kTISPropertyBundleID) != BUNDLE_IDENTIFIER
                {
                    continue;
                }
                if bool_property(source, kTISPropertyInputSourceIsEnabled) {
                    return Ok(());
                }
                if !bool_property(source, kTISPropertyInputSourceIsEnableCapable) {
                    return Err("parent input method cannot be enabled via TIS".to_owned());
                }
                let status = TISEnableInputSource(source);
                if status != 0 {
                    return Err(format!("TISEnableInputSource(parent) returned {status}"));
                }
                return Ok(());
            }
        }
        Err("no exact parent input method was found to enable".to_owned())
    }
}

fn native_sources() -> Option<CFArray<CFType>> {
    // SAFETY: exported keys are process-lifetime CFStrings; Create returns an
    // owned array. A filtered query with no matches may return nil.
    unsafe {
        let key = CFString::wrap_under_get_rule(kTISPropertyBundleID);
        let properties =
            CFDictionary::from_CFType_pairs(&[(key, CFString::new(BUNDLE_IDENTIFIER))]);
        let array = TISCreateInputSourceList(properties.as_concrete_TypeRef(), 1);
        (!array.is_null()).then(|| CFArray::wrap_under_create_rule(array))
    }
}

unsafe fn string_property(source: CFTypeRef, key: CFStringRef) -> String {
    let value = TISGetInputSourceProperty(source, key);
    if value.is_null() {
        String::new()
    } else {
        CFString::wrap_under_get_rule(value.cast()).to_string()
    }
}

unsafe fn language_property(source: CFTypeRef) -> Vec<String> {
    let value = TISGetInputSourceProperty(source, kTISPropertyInputSourceLanguages);
    if value.is_null() {
        return Vec::new();
    }
    CFArray::<CFString>::wrap_under_get_rule(value.cast())
        .iter()
        .map(|language| language.to_string())
        .collect()
}

unsafe fn bool_property(source: CFTypeRef, key: CFStringRef) -> bool {
    let value = TISGetInputSourceProperty(source, key);
    !value.is_null() && bool::from(CFBoolean::wrap_under_get_rule(value.cast()))
}

/// Register discovery only. A root installer uses this to refresh the system
/// domain; it must not enable sources in root's preferences on behalf of a user.
pub fn register_only(
    registry: &mut impl Registry,
    bundle: &Path,
) -> Result<RegistrationReport, String> {
    registry.register(bundle)?;
    Ok(RegistrationReport::new(registry.sources()?))
}

/// Limited retries accommodate propagation without treating an API success or
/// a disabled source as proof of failure. Tests inject a no-op delay.
pub fn register_and_check(
    registry: &mut impl Registry,
    bundle: &Path,
    attempts: usize,
    mut pause: impl FnMut(),
) -> Result<RegistrationReport, String> {
    for attempt in 0..attempts.max(1) {
        if attempt > 0 {
            pause();
        }
        registry.register(bundle)?;
        let mut report = RegistrationReport::new(registry.sources()?);
        if report.parent_is_disabled() {
            registry.enable_parent()?;
            report = RegistrationReport::new(registry.sources()?);
        }
        if report.ensure_parent_enabled().is_ok() || attempt + 1 >= attempts.max(1) {
            return Ok(report);
        }
    }
    unreachable!()
}

pub fn inspect() -> Result<RegistrationReport, String> {
    Ok(RegistrationReport::new(NativeRegistry.sources()?))
}

/// Check propagation over time without re-registering or changing activation.
pub fn verify_stable(
    mut inspect: impl FnMut() -> Result<RegistrationReport, String>,
    checks: usize,
    mut pause: impl FnMut(),
) -> Result<RegistrationReport, String> {
    let mut report = inspect()?;
    report.ensure_parent_enabled()?;
    for check in 1..checks.max(1) {
        pause();
        report = inspect()?;
        report.ensure_parent_enabled().map_err(|error| {
            format!(
                "registration did not persist at check {}: {error}",
                check + 1
            )
        })?;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    fn source(identifier: &str, enabled: bool, selectable: bool) -> InputSource {
        InputSource {
            identifier: identifier.to_owned(),
            bundle_identifier: BUNDLE_IDENTIFIER.to_owned(),
            source_type: "test".to_owned(),
            languages: vec!["zh-Hans".to_owned()],
            enabled,
            selectable,
        }
    }

    fn registered(enabled: bool) -> Vec<InputSource> {
        vec![
            source(BUNDLE_IDENTIFIER, enabled, false),
            source(INPUT_MODE_IDENTIFIER, enabled, true),
        ]
    }

    #[test]
    fn a_missing_source_fails_verification() {
        let report = RegistrationReport::new(Vec::new());
        assert_eq!(report.state, RegistrationState::Missing);
        assert!(report.ensure_registered().is_err());
    }

    #[test]
    fn a_disabled_parent_is_registered_but_not_usable() {
        let report = RegistrationReport::new(registered(false));
        assert_eq!(report.state, RegistrationState::ParentDisabled);
        assert!(report.ensure_registered().is_ok());
        assert!(report.ensure_parent_enabled().is_err());
    }

    #[test]
    fn both_parent_and_mode_must_be_enabled_for_ready() {
        let mut sources = registered(true);
        assert_eq!(
            RegistrationReport::new(sources.clone()).state,
            RegistrationState::Ready
        );
        sources[0].enabled = false;
        assert_eq!(
            RegistrationReport::new(sources).state,
            RegistrationState::ParentDisabled
        );
    }

    #[test]
    fn the_parent_alone_is_not_a_complete_registration() {
        let report = RegistrationReport::new(vec![source(BUNDLE_IDENTIFIER, true, false)]);
        assert_eq!(report.state, RegistrationState::Incomplete);
        assert!(report.ensure_registered().is_err());
    }

    #[test]
    fn a_mode_without_a_parent_or_selectability_is_incomplete() {
        let mode_only = RegistrationReport::new(vec![source(INPUT_MODE_IDENTIFIER, true, true)]);
        assert!(mode_only.ensure_registered().is_err());
        let mut sources = registered(true);
        sources[1].selectable = false;
        assert!(RegistrationReport::new(sources)
            .ensure_registered()
            .is_err());
    }

    #[test]
    fn an_old_or_other_products_mode_cannot_pass() {
        let mut sources = registered(true);
        sources[1].identifier = "app.qiyan.inputmethod.Quanpin".to_owned();
        assert!(RegistrationReport::new(sources)
            .ensure_registered()
            .is_err());
        let mut sources = registered(true);
        sources[1].bundle_identifier = "com.sogou.inputmethod.sogou".to_owned();
        assert!(RegistrationReport::new(sources)
            .ensure_registered()
            .is_err());
    }

    struct FakeRegistry {
        register_count: usize,
        snapshots: VecDeque<Vec<InputSource>>,
        register_error: bool,
        enable_count: usize,
        enable_error: bool,
        enable_effective: bool,
        last: Vec<InputSource>,
    }

    impl Default for FakeRegistry {
        fn default() -> Self {
            Self {
                register_count: 0,
                snapshots: VecDeque::new(),
                register_error: false,
                enable_count: 0,
                enable_error: false,
                enable_effective: true,
                last: Vec::new(),
            }
        }
    }

    impl Registry for FakeRegistry {
        fn register(&mut self, _: &Path) -> Result<(), String> {
            self.register_count += 1;
            if self.register_error {
                Err("TIS failed".to_owned())
            } else {
                Ok(())
            }
        }
        fn sources(&mut self) -> Result<Vec<InputSource>, String> {
            if let Some(snapshot) = self.snapshots.pop_front() {
                self.last = snapshot;
            }
            Ok(self.last.clone())
        }
        fn enable_parent(&mut self) -> Result<(), String> {
            self.enable_count += 1;
            if self.enable_error {
                return Err("enable failed".to_owned());
            }
            if self.enable_effective {
                for source in &mut self.last {
                    if source.identifier == BUNDLE_IDENTIFIER {
                        source.enabled = true;
                    }
                }
            }
            Ok(())
        }
    }

    #[test]
    fn system_registration_never_enables_user_sources() {
        let mut registry = FakeRegistry {
            snapshots: VecDeque::from([registered(false)]),
            ..FakeRegistry::default()
        };
        let report = register_only(&mut registry, Path::new("/test/Qiyan.app")).unwrap();
        assert!(report.ensure_registered().is_ok());
        assert_eq!(report.state, RegistrationState::ParentDisabled);
        assert_eq!(registry.register_count, 1);
        assert_eq!(registry.enable_count, 0);
    }

    #[test]
    fn register_only_still_reports_missing_discovery() {
        let mut registry = FakeRegistry::default();
        let report = register_only(&mut registry, Path::new("/test/Qiyan.app")).unwrap();
        assert!(report.ensure_registered().is_err());
        assert_eq!(registry.enable_count, 0);
    }

    #[test]
    fn noerr_with_no_sources_is_not_a_success() {
        let mut registry = FakeRegistry::default();
        let report =
            register_and_check(&mut registry, Path::new("/test/Qiyan.app"), 3, || {}).unwrap();
        assert_eq!(registry.register_count, 3);
        assert!(report.ensure_registered().is_err());
    }

    #[test]
    fn propagation_can_succeed_on_a_later_attempt() {
        let mut registry = FakeRegistry {
            snapshots: VecDeque::from([Vec::new(), registered(false)]),
            ..FakeRegistry::default()
        };
        let report =
            register_and_check(&mut registry, Path::new("/test/Qiyan.app"), 3, || {}).unwrap();
        assert_eq!(registry.register_count, 2);
        assert!(report.ensure_registered().is_ok());
    }

    #[test]
    fn a_registration_api_error_is_not_silenced() {
        let mut registry = FakeRegistry {
            register_error: true,
            ..FakeRegistry::default()
        };
        assert!(register_and_check(&mut registry, Path::new("/test/Qiyan.app"), 3, || {}).is_err());
        assert_eq!(registry.register_count, 1);
    }

    #[test]
    fn enables_only_the_parent_and_preserves_a_disabled_mode() {
        let mut registry = FakeRegistry {
            snapshots: VecDeque::from([registered(false)]),
            ..FakeRegistry::default()
        };
        let report =
            register_and_check(&mut registry, Path::new("/test/Qiyan.app"), 3, || {}).unwrap();
        assert_eq!(registry.enable_count, 1);
        assert_eq!(report.state, RegistrationState::RegisteredDisabled);
        assert!(report.sources[0].enabled);
        assert!(!report.sources[1].enabled);
        assert!(report.ensure_parent_enabled().is_ok());
    }

    #[test]
    fn an_enabled_mode_with_disabled_parent_becomes_ready() {
        let mut snapshot = registered(true);
        snapshot[0].enabled = false;
        let mut registry = FakeRegistry {
            snapshots: VecDeque::from([snapshot]),
            ..FakeRegistry::default()
        };
        let report =
            register_and_check(&mut registry, Path::new("/test/Qiyan.app"), 3, || {}).unwrap();
        assert_eq!(report.state, RegistrationState::Ready);
        assert_eq!(registry.enable_count, 1);
    }

    #[test]
    fn an_unrelated_parent_is_never_enabled() {
        let mut snapshot = registered(false);
        snapshot[0].bundle_identifier = "com.example.inputmethod.Other".to_owned();
        let mut registry = FakeRegistry {
            snapshots: VecDeque::from([snapshot]),
            ..FakeRegistry::default()
        };
        let report =
            register_and_check(&mut registry, Path::new("/test/Qiyan.app"), 3, || {}).unwrap();
        assert_eq!(registry.enable_count, 0);
        assert!(report.ensure_parent_enabled().is_err());
    }

    #[test]
    fn already_enabled_parent_is_left_alone() {
        let mut snapshot = registered(false);
        snapshot[0].enabled = true;
        let mut registry = FakeRegistry {
            snapshots: VecDeque::from([snapshot]),
            ..FakeRegistry::default()
        };
        let report =
            register_and_check(&mut registry, Path::new("/test/Qiyan.app"), 3, || {}).unwrap();
        assert_eq!(registry.enable_count, 0);
        assert!(!report.sources[1].enabled);
        assert!(report.ensure_parent_enabled().is_ok());
    }

    #[test]
    fn enable_api_errors_are_propagated() {
        let mut registry = FakeRegistry {
            snapshots: VecDeque::from([registered(false)]),
            enable_error: true,
            ..FakeRegistry::default()
        };
        assert!(register_and_check(&mut registry, Path::new("/test/Qiyan.app"), 3, || {}).is_err());
        assert_eq!(registry.enable_count, 1);
    }

    #[test]
    fn enable_noerr_with_parent_still_disabled_is_not_usable() {
        let mut registry = FakeRegistry {
            snapshots: VecDeque::from([registered(false)]),
            enable_effective: false,
            ..FakeRegistry::default()
        };
        let report =
            register_and_check(&mut registry, Path::new("/test/Qiyan.app"), 3, || {}).unwrap();
        assert_eq!(registry.enable_count, 3);
        assert_eq!(report.state, RegistrationState::ParentDisabled);
        assert!(report.ensure_parent_enabled().is_err());
    }

    #[test]
    fn disappearance_after_initial_success_fails_stability_check() {
        let mut registry = FakeRegistry {
            snapshots: VecDeque::from([registered(true), Vec::new()]),
            ..FakeRegistry::default()
        };
        assert!(verify_stable(
            || Ok(RegistrationReport::new(registry.sources()?)),
            3,
            || {}
        )
        .is_err());
        assert_eq!(registry.register_count, 0);
        assert_eq!(registry.enable_count, 0);
    }

    #[test]
    fn stable_checks_preserve_the_users_mode_choice() {
        let mut snapshot = registered(false);
        snapshot[0].enabled = true;
        let mut registry = FakeRegistry {
            snapshots: VecDeque::from([snapshot]),
            ..FakeRegistry::default()
        };
        let report = verify_stable(
            || Ok(RegistrationReport::new(registry.sources()?)),
            3,
            || {},
        )
        .unwrap();
        assert_eq!(report.state, RegistrationState::RegisteredDisabled);
        assert_eq!(registry.enable_count, 0);
    }
}
