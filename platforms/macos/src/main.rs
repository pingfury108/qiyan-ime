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

use qiyan_core::product::{connection_name, BUNDLE_IDENTIFIER};
use qiyan_macos::registration::{self, NativeRegistry};

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    if std::env::args().any(|argument| argument == "--register-input-source") {
        let result = register_this_bundle();
        if let Err(error) = result {
            eprintln!("registration: {error}");
            std::process::exit(1);
        }
        return;
    }
    if std::env::args().any(|argument| argument == "--input-source-json") {
        match registration::inspect() {
            Ok(report) => println!(
                "{}",
                serde_json::to_string(&report.sources).expect("source report serializes")
            ),
            Err(error) => {
                eprintln!("registry: {error}");
                std::process::exit(1);
            }
        }
        return;
    }
    if std::env::args().any(|argument| argument == "--input-source-registered") {
        match registration::inspect() {
            Ok(report) => {
                report.print();
                if report.ensure_registered().is_err() {
                    std::process::exit(1);
                }
            }
            Err(error) => {
                eprintln!("registry: {error}");
                std::process::exit(1);
            }
        }
        return;
    }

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

    let connection = NSString::from_str(&connection_name());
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

fn register_this_bundle() -> Result<(), String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let bundle = executable
        .parent()
        .and_then(std::path::Path::parent)
        .and_then(std::path::Path::parent)
        .filter(|path| path.extension().is_some_and(|extension| extension == "app"))
        .ok_or("registration must run from an assembled .app bundle")?;
    let report = registration::register_and_check(&mut NativeRegistry, bundle, 3, || {
        std::thread::sleep(std::time::Duration::from_secs(1));
    })?;
    report.print();
    report.ensure_parent_enabled()
}

#[cfg(test)]
mod tests {
    use objc2::ClassType;
    use qiyan_core::product::{CONTROLLER_CLASS, DELEGATE_CLASS};

    #[test]
    fn runtime_class_names_match_the_shared_bundle_metadata() {
        assert_eq!(
            super::controller::QiyanInputController::NAME,
            CONTROLLER_CLASS
        );
        assert_eq!(
            super::controller::QiyanInputServerDelegate::NAME,
            DELEGATE_CLASS
        );
    }
}
