//! The Qiyan input method: an InputMethodKit server whose composition runs the
//! MSIME engine and whose candidate window is an NSH surface in a
//! non-activating panel.
//!
//! Everything here is Rust. The InputMethodKit and AppKit calls go through
//! `objc2`; no Objective-C sources are involved.

mod controller;
mod keys;
mod panel;
mod state;
mod text_client;

use objc2::AllocAnyThread;
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use objc2_app_kit::NSApplicationActivationPolicy;
use objc2_foundation::NSString;
use objc2_input_method_kit::IMKServer;

/// `InputMethodConnectionName` in `Info.plist`.
const CONNECTION_NAME: &str = "QiyanIME_Connection";
/// `CFBundleIdentifier` in `Info.plist`.
const BUNDLE_IDENTIFIER: &str = "app.qiyan.inputmethod";

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let mtm = MainThreadMarker::new().expect("the input method starts on the main thread");
    let app = NSApplication::sharedApplication(mtm);

    // A development aid: show the candidate panel with sample rows without
    // being a system input source, so the NSH surface can be inspected.
    if std::env::args().any(|argument| argument == "--preview") {
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        // Mount inside the run loop, where a real activation happens.
        dispatch2::DispatchQueue::main().exec_async(move || {
            let mtm = MainThreadMarker::new().expect("main thread");
            // The panel owns the NSH engine: dropping it stops the app.
            std::mem::forget(panel::preview(mtm));
        });
        app.run();
        return;
    }
    // An input method never comes forward: it must not take activation from
    // the application the user is typing in.
    app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);

    // IMKServer resolves the controller class by name from Info.plist, so the
    // class has to exist before the server is created.
    controller::register();

    let connection = NSString::from_str(CONNECTION_NAME);
    let identifier = NSString::from_str(BUNDLE_IDENTIFIER);
    let server = unsafe {
        IMKServer::initWithName_bundleIdentifier(
            IMKServer::alloc(),
            Some(&connection),
            Some(&identifier),
        )
    };
    let Some(server) = server else {
        log::error!("IMKServer could not be created; is Info.plist complete?");
        std::process::exit(1);
    };
    // The server lives as long as the process; there is nothing to close it.
    std::mem::forget(server);

    log::info!("qiyan input method ready");
    app.run();
}
