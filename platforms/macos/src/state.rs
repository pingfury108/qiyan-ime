//! Process state shared by every controller: the prepared engine runtime, the
//! session epochs, and the controller whose candidate surface is showing.
//!
//! InputMethodKit calls controllers on the main thread; the candidate surface
//! answers on its own engine thread, so a click is carried over with
//! `DispatchQueue::main` and resolved against [`Host::active`].

use std::cell::RefCell;
use std::path::PathBuf;

use qiyan_core::{InputMode, PunctuationMode, Session, SessionConfig};
use qiyan_msime::{MsimeConfig, MsimeRuntime, MsimeSession};

use crate::controller::QiyanInputController;
use qiyan_macos::{
    diagnostics,
    settings::{Settings, SettingsStore},
};

thread_local! {
    static HOST: RefCell<Host> = RefCell::new(Host::new());
}

pub struct Host {
    runtime: Option<MsimeRuntime>,
    epoch: u64,
    mode: InputMode,
    settings: Settings,
    settings_store: SettingsStore,
    root: PathBuf,
    /// The controller the candidate panel belongs to. IMKServer keeps it alive
    /// while it is activated; it is cleared on deactivation.
    active: Option<*const QiyanInputController>,
    /// Why the engine is unavailable, once a preparation failed.
    pub failure: Option<String>,
}

impl Host {
    fn new() -> Self {
        Self::with_root(user_root())
    }

    fn with_root(root: PathBuf) -> Self {
        let settings_store = SettingsStore::new(&root);
        let settings = settings_store.load().unwrap_or_else(|error| {
            diagnostics::lifecycle(&format!("settings_load_failed: {error}"));
            Settings::default()
        });
        Self {
            runtime: None,
            epoch: 0,
            mode: InputMode::Chinese,
            settings,
            settings_store,
            root,
            active: None,
            failure: None,
        }
    }

    /// A fresh composition, or the reason there is none.
    pub fn session(&mut self) -> Result<Session<MsimeSession>, String> {
        if self.runtime.is_none() {
            let resources = resources_dir()
                .ok_or_else(|| "dictionary resources are missing from the bundle".to_owned())?;
            let config = MsimeConfig::new(&self.root, resources);
            let runtime = MsimeRuntime::prepare(&config).map_err(|error| error.to_string())?;
            self.runtime = Some(runtime);
        }
        let runtime = self.runtime.as_ref().expect("prepared above");
        let engine = runtime.session().map_err(|error| error.to_string())?;
        self.epoch += 1;
        let mut session = Session::new(engine, self.epoch, SessionConfig::default());
        session.set_mode(self.mode);
        session.set_punctuation_mode(self.punctuation_mode());
        self.failure = None;
        Ok(session)
    }

    pub fn set_active(&mut self, controller: *const QiyanInputController) {
        self.active = Some(controller);
    }

    pub fn mode(&self) -> InputMode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: InputMode) {
        self.mode = mode;
    }

    pub fn punctuation_mode(&self) -> PunctuationMode {
        self.settings.punctuation_mode()
    }

    pub fn set_punctuation_mode(&mut self, mode: PunctuationMode) -> std::io::Result<()> {
        let settings = self.settings.with_punctuation(mode);
        self.settings_store.save(settings)?;
        self.settings = settings;
        Ok(())
    }

    pub fn is_active(&self, controller: *const QiyanInputController) -> bool {
        self.active == Some(controller)
    }

    pub fn clear_active(&mut self, controller: *const QiyanInputController) {
        if self.active == Some(controller) {
            self.active = None;
        }
    }

    /// The controller that owns the panel, while it is activated.
    pub fn active(&self) -> Option<&'static QiyanInputController> {
        // The pointer is set on `activateServer:` and cleared on
        // `deactivateServer:`, both on the main thread; the server keeps the
        // object alive in between.
        self.active.map(|controller| unsafe { &*controller })
    }
}

pub fn with_host<R>(f: impl FnOnce(&mut Host) -> R) -> R {
    HOST.with(|host| f(&mut host.borrow_mut()))
}

/// Where the packaged dictionaries are.
fn resources_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("QIYAN_MSIME_RESOURCES") {
        let dir = PathBuf::from(dir);
        return dir.is_dir().then_some(dir);
    }
    // Contents/MacOS/<binary> → Contents/Resources/EngineResources
    let executable = std::env::current_exe().ok()?;
    let contents = executable.parent()?.parent()?;
    let dir = contents.join("Resources/EngineResources");
    dir.is_dir().then_some(dir)
}

/// Where learning and personal entries live.
fn user_root() -> PathBuf {
    if let Some(dir) = std::env::var_os("QIYAN_USER_DATA") {
        return PathBuf::from(dir);
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    home.join("Library/Application Support/app.qiyan.ime")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_controller_cannot_clear_another_controllers_focus() {
        let root = tempfile::tempdir().unwrap();
        let mut host = Host::with_root(root.path().to_owned());
        let active: *const QiyanInputController =
            std::ptr::NonNull::<QiyanInputController>::dangling().as_ptr();
        host.set_active(active);
        host.clear_active(std::ptr::null());
        assert_eq!(host.active, Some(active));
        host.clear_active(active);
        assert_eq!(host.active, None);
    }

    #[test]
    fn punctuation_is_shared_by_fresh_sessions_and_survives_a_new_host() {
        let Some(resources) = std::env::var_os("QIYAN_MSIME_RESOURCES") else {
            return;
        };
        let root = tempfile::tempdir().unwrap();
        let mut host = Host::with_root(root.path().to_owned());
        host.runtime = Some(
            MsimeRuntime::prepare(&MsimeConfig::new(root.path(), resources).with_learning(false))
                .unwrap(),
        );
        host.set_punctuation_mode(PunctuationMode::English).unwrap();
        assert_eq!(
            Host::with_root(root.path().to_owned()).punctuation_mode(),
            PunctuationMode::English
        );
        let mut first = host.session().unwrap();
        let second = host.session().unwrap();
        assert_ne!(first.id(), second.id());
        assert_eq!(first.punctuation_mode(), PunctuationMode::English);
        assert_eq!(second.punctuation_mode(), PunctuationMode::English);
        first.handle(qiyan_core::Key::Character {
            ch: 'n',
            modifiers: qiyan_core::Modifiers::default(),
        });
        let before = first.snapshot();
        host.set_mode(InputMode::English);
        host.set_punctuation_mode(PunctuationMode::Chinese).unwrap();
        first.set_punctuation_mode(host.punctuation_mode());
        assert_eq!(first.snapshot(), before);
        assert_eq!(host.session().unwrap().mode(), InputMode::English);
        assert_eq!(
            host.session().unwrap().punctuation_mode(),
            PunctuationMode::Chinese
        );
        let restored = Host::with_root(root.path().to_owned());
        assert_eq!(restored.punctuation_mode(), PunctuationMode::Chinese);
        assert_eq!(
            restored.mode(),
            InputMode::Chinese,
            "language mode still defaults after restart"
        );
    }

    #[test]
    fn persistence_failure_does_not_change_the_live_choice() {
        let root = tempfile::tempdir().unwrap();
        let mut host = Host::with_root(root.path().to_owned());
        host.set_punctuation_mode(PunctuationMode::English).unwrap();
        let temporary = root
            .path()
            .join(format!(".settings-{}.tmp", std::process::id()));
        std::fs::write(temporary, b"conflict").unwrap();
        assert!(host.set_punctuation_mode(PunctuationMode::Chinese).is_err());
        assert_eq!(host.punctuation_mode(), PunctuationMode::English);
        assert_eq!(
            Host::with_root(root.path().to_owned()).punctuation_mode(),
            PunctuationMode::English
        );
    }
}
