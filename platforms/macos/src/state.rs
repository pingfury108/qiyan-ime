//! Process state shared by every controller: the prepared engine runtime, the
//! session epochs, and the controller whose candidate surface is showing.
//!
//! InputMethodKit calls controllers on the main thread; the candidate surface
//! answers on its own engine thread, so a click is carried over with
//! `DispatchQueue::main` and resolved against [`Host::active`].

use std::cell::RefCell;
use std::path::PathBuf;

use qiyan_core::{Session, SessionConfig};
use qiyan_msime::{MsimeConfig, MsimeRuntime, MsimeSession};

use crate::controller::QiyanInputController;

thread_local! {
    static HOST: RefCell<Host> = RefCell::new(Host::new());
}

pub struct Host {
    runtime: Option<MsimeRuntime>,
    epoch: u64,
    /// The controller the candidate panel belongs to. IMKServer keeps it alive
    /// while it is activated; it is cleared on deactivation.
    active: Option<*const QiyanInputController>,
    /// Why the engine is unavailable, once a preparation failed.
    pub failure: Option<String>,
}

impl Host {
    fn new() -> Self {
        Self {
            runtime: None,
            epoch: 0,
            active: None,
            failure: None,
        }
    }

    /// A fresh composition, or the reason there is none.
    pub fn session(&mut self) -> Result<Session<MsimeSession>, String> {
        if self.runtime.is_none() {
            let resources = resources_dir()
                .ok_or_else(|| "dictionary resources are missing from the bundle".to_owned())?;
            let config = MsimeConfig::new(user_root(), resources);
            let runtime = MsimeRuntime::prepare(&config).map_err(|error| error.to_string())?;
            self.runtime = Some(runtime);
        }
        let runtime = self.runtime.as_ref().expect("prepared above");
        let engine = runtime.session().map_err(|error| error.to_string())?;
        self.epoch += 1;
        Ok(Session::new(engine, self.epoch, SessionConfig::default()))
    }

    pub fn set_active(&mut self, controller: *const QiyanInputController) {
        self.active = Some(controller);
    }

    pub fn clear_active(&mut self) {
        self.active = None;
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
