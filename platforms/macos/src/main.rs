//! The Qiyan input method: an InputMethodKit server whose composition runs the
//! MSIME engine and whose candidate window is an NSH surface in a
//! non-activating panel.
//!
//! Everything here is Rust. The InputMethodKit and AppKit calls go through
//! `objc2`; no Objective-C sources are involved.

mod controller;
mod panel;
mod state;

use objc2::AllocAnyThread;
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use objc2_app_kit::NSApplicationActivationPolicy;
use objc2_foundation::NSString;
use objc2_input_method_kit::IMKServer;

use qiyan_core::product::{connection_name, BUNDLE_IDENTIFIER};
use qiyan_macos::{
    diagnostics,
    registration::{self, NativeRegistry},
};

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    if std::env::args().any(|argument| argument == "--check-text-client") {
        match qiyan_macos::text_client_probe::inspect() {
            Ok(report) => println!(
                "{}",
                serde_json::to_string(&report).expect("Cocoa report serializes")
            ),
            Err(error) => {
                eprintln!("Cocoa text client: {error}");
                std::process::exit(1);
            }
        }
        return;
    }
    if std::env::args().any(|argument| argument == "--check-candidate-sharing") {
        let mtm = MainThreadMarker::new().expect("main thread");
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
        let first = panel::prepare(mtm);
        let second = panel::prepare(mtm);
        println!(
            "{}",
            serde_json::json!({"same_surface": std::rc::Rc::ptr_eq(&first, &second)})
        );
        return;
    }
    if std::env::args().any(|argument| argument == "--check-candidate-appearance") {
        match qiyan_macos::candidate_appearance::inspect() {
            Ok(report) => println!(
                "{}",
                serde_json::to_string(&report).expect("appearance serializes")
            ),
            Err(error) => {
                eprintln!("candidate appearance: {error}");
                std::process::exit(1);
            }
        }
        return;
    }
    if std::env::args().any(|argument| argument == "--check-input-menu") {
        match qiyan_macos::input_menu::inspect() {
            Ok(menus) => println!(
                "{}",
                serde_json::to_string(&menus).expect("menus serialize")
            ),
            Err(error) => {
                eprintln!("input menu: {error}");
                std::process::exit(1);
            }
        }
        return;
    }
    if std::env::args().any(|argument| argument == "--register-input-source") {
        let result = register_this_bundle();
        if let Err(error) = result {
            eprintln!("registration: {error}");
            std::process::exit(1);
        }
        return;
    }
    if std::env::args().any(|argument| argument == "--current-input-source") {
        match registration::current_source() {
            Ok(source) => println!(
                "{}",
                serde_json::to_string(&source).expect("source report serializes")
            ),
            Err(error) => {
                eprintln!("current source: {error}");
                std::process::exit(1);
            }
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

    diagnostics::lifecycle("server_starting");
    let mtm = MainThreadMarker::new().expect("the input method starts on the main thread");
    let app = NSApplication::sharedApplication(mtm);

    // A development aid: show the candidate panel with sample rows without
    // being a system input source, so the NSH surface can be inspected.
    let emoji_preview = std::env::args().any(|argument| argument == "--preview-emoji");
    if emoji_preview || std::env::args().any(|argument| argument == "--preview") {
        app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
        // Mount inside the run loop, where a real activation happens.
        dispatch2::DispatchQueue::main().exec_async(move || {
            let mtm = MainThreadMarker::new().expect("main thread");
            // The panel owns the NSH engine: dropping it stops the app.
            let panel = panel::preview(mtm, emoji_preview);
            println!("candidate-preview-window={}", panel.window_number());
            std::mem::forget(panel);
        });
        app.run();
        return;
    }
    // An input method never comes forward: it must not take activation from
    // the application the user is typing in.
    app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    panel::prepare(mtm);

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
        diagnostics::lifecycle("server_creation_failed");
        log::error!("IMKServer could not be created; is Info.plist complete?");
        std::process::exit(1);
    };
    // Keep the server alive across the run loop; release it on normal shutdown.
    let _server = server;
    diagnostics::lifecycle("server_ready event_strategy=handleEvent");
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
    use qiyan_core::product::CONTROLLER_CLASS;

    #[test]
    fn the_controller_implements_one_event_strategy_and_mode_actions() {
        let methods = super::controller::QiyanInputController::class().instance_methods();
        let names: Vec<_> = methods
            .iter()
            .map(|method| method.name().name().to_string_lossy().into_owned())
            .collect();
        for name in [
            "handleEvent:client:",
            "recognizedEvents:",
            "menu",
            "selectChinese:",
            "selectEnglish:",
            "selectChinesePunctuation:",
            "selectEnglishPunctuation:",
        ] {
            assert!(names.iter().any(|actual| actual == name), "missing {name}");
        }
        for name in ["inputText:client:", "didCommandBySelector:client:"] {
            assert!(
                !names.iter().any(|actual| actual == name),
                "mixed strategy {name}"
            );
        }
    }

    #[test]
    fn runtime_class_names_match_the_shared_bundle_metadata() {
        assert_eq!(
            super::controller::QiyanInputController::NAME,
            CONTROLLER_CLASS
        );
    }
}
