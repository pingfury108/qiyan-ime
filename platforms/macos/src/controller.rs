//! One IMK controller per text client. All input uses handleEvent:client:;
//! composition, paging and language state belong to the shared Rust session.

use std::cell::{Cell, RefCell};

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, Bool, NSObjectProtocol};
use objc2::{define_class, msg_send, ClassType, DefinedClass, MainThreadMarker};
use objc2_app_kit::{NSEvent, NSEventMask, NSMenu};
use objc2_foundation::{NSDictionary, NSString};
use objc2_input_method_kit::{kIMKCommandClientName, IMKServer};

use qiyan_core::{CandidateStamp, InputMode, Key, Outcome, PunctuationMode, Session};
use qiyan_msime::MsimeSession;
use qiyan_ui::{CandidateItem, CandidateView};

use crate::{panel, state};
use qiyan_macos::{diagnostics, input_menu, keys, text_client};

#[derive(Default)]
pub struct Ivars {
    session: RefCell<Option<Session<MsimeSession>>>,
    client: RefCell<Option<Retained<AnyObject>>>,
    mapper: RefCell<keys::EventMapper>,
    failed: Cell<bool>,
    client_failed: Cell<bool>,
    events: Cell<u64>,
    handled: Cell<u64>,
}

impl Ivars {
    fn discard_composition(&self) {
        if let Some(mut session) = self.session.borrow_mut().take() {
            session.invalidate();
        }
        let client = self.client.replace(None);
        self.mapper.borrow_mut().reset();
        drop(client);
    }
}

define_class!(
    // SAFETY: the superclass has no additional requirements.
    #[unsafe(super(objc2_input_method_kit::IMKInputController))]
    #[name = "QiyanInputController"]
    #[ivars = Ivars]
    pub struct QiyanInputController;

    unsafe impl NSObjectProtocol for QiyanInputController {}

    impl QiyanInputController {
        #[unsafe(method_id(initWithServer:delegate:client:))]
        fn init(this: Allocated<Self>, server: Option<&IMKServer>, delegate: Option<&AnyObject>, client: Option<&AnyObject>) -> Option<Retained<Self>> {
            let this = this.set_ivars(Ivars::default());
            // SAFETY: designated superclass initializer, with initialized ivars.
            let this: Option<Retained<Self>> = unsafe {
                msg_send![super(this), initWithServer: server, delegate: delegate, client: client]
            };
            if let Some(this) = &this {
                this.remember_client(client);
                diagnostics::lifecycle("controller_initialized");
            }
            this
        }

        #[unsafe(method(activateServer:))]
        fn activate_server(&self, sender: Option<&AnyObject>) {
            self.remember_client(sender);
            self.ivars().mapper.borrow_mut().reset();
            self.ivars().failed.set(false);
            self.ivars().client_failed.set(false);
            self.claim_active();
            diagnostics::lifecycle("controller_activated");
            if self.mode() == InputMode::Chinese { self.ensure_session(); }
        }

        #[unsafe(method(deactivateServer:))]
        fn deactivate_server(&self, _sender: Option<&AnyObject>) {
            self.finish();
            state::with_host(|host| host.clear_active(self as *const Self));
        }

        #[unsafe(method(inputControllerWillClose))]
        fn will_close(&self) {
            self.finish();
            state::with_host(|host| host.clear_active(self as *const Self));
        }

        #[unsafe(method(recognizedEvents:))]
        fn recognized_events(&self, _sender: Option<&AnyObject>) -> usize {
            (NSEventMask::KeyDown | NSEventMask::FlagsChanged | NSEventMask::LeftMouseDown
                | NSEventMask::RightMouseDown | NSEventMask::OtherMouseDown | NSEventMask::ScrollWheel).bits() as usize
        }

        #[unsafe(method(handleEvent:client:))]
        fn handle_event(&self, event: Option<&NSEvent>, sender: Option<&AnyObject>) -> Bool {
            let Some(event) = event else { return Bool::NO; };
            let count = self.ivars().events.get() + 1;
            self.ivars().events.set(count);
            if count == 1 { diagnostics::lifecycle("first_event_received"); }
            self.remember_client(sender);
            let client = self.ivars().client.borrow().clone();
            let key = self.ivars().mapper.borrow_mut().action(event);
            let handled = if keys::is_mouse_down(event) {
                self.commit_client(client.as_deref());
                false
            } else if key == Some(Key::Consume) {
                true
            } else if key == Some(Key::ToggleMode) {
                self.change_mode(self.mode().toggled(), client.as_deref());
                true
            } else if let (Some(key), Some(client)) = (key, client.as_deref()) {
                self.input(key, client)
            } else {
                false
            };
            if handled { self.ivars().handled.set(self.ivars().handled.get() + 1); }
            Bool::new(handled)
        }

        #[unsafe(method(commitComposition:))]
        fn commit_composition(&self, sender: Option<&AnyObject>) { self.commit_client(sender); }

        #[unsafe(method_id(menu))]
        fn input_menu(&self) -> Option<Retained<NSMenu>> {
            input_menu::for_state(self.mode(), state::with_host(|host| host.punctuation_mode()))
        }

        #[unsafe(method(selectChinese:))]
        fn select_chinese(&self, info: Option<&NSDictionary<NSString, AnyObject>>) {
            let client = self.command_client(info);
            self.change_mode(InputMode::Chinese, client.as_deref());
        }

        #[unsafe(method(selectEnglish:))]
        fn select_english(&self, info: Option<&NSDictionary<NSString, AnyObject>>) {
            let client = self.command_client(info);
            self.change_mode(InputMode::English, client.as_deref());
        }

        #[unsafe(method(selectChinesePunctuation:))]
        fn select_chinese_punctuation(&self, _info: Option<&NSDictionary<NSString, AnyObject>>) {
            self.change_punctuation(PunctuationMode::Chinese);
        }

        #[unsafe(method(selectEnglishPunctuation:))]
        fn select_english_punctuation(&self, _info: Option<&NSDictionary<NSString, AnyObject>>) {
            self.change_punctuation(PunctuationMode::English);
        }
    }
);

impl QiyanInputController {
    fn claim_active(&self) {
        let changed = state::with_host(|host| {
            let changed = !host.is_active(self as *const Self);
            host.set_active(self as *const Self);
            changed
        });
        if changed {
            if let Some(panel) = panel::current() {
                panel.send(&CandidateView::default());
                panel.hide();
            }
        }
    }

    fn mode(&self) -> InputMode {
        state::with_host(|host| host.mode())
    }

    fn commit_client(&self, sender: Option<&AnyObject>) {
        self.remember_client(sender);
        let client = self.ivars().client.borrow().clone();
        let Some(client) = client else {
            return;
        };
        let outcome = self
            .ivars()
            .session
            .borrow_mut()
            .as_mut()
            .map(Session::commit);
        if let Some(outcome) = outcome.filter(|outcome| outcome.handled) {
            self.apply(&client, outcome);
        }
    }

    fn remember_client(&self, client: Option<&AnyObject>) {
        if let Some(client) = client {
            // SAFETY: the callback supplies a live IMK client; retain it for
            // composition effects/candidate clicks until this session ends.
            let client = unsafe { Retained::retain(client as *const AnyObject as *mut AnyObject) };
            // Drop the old proxy outside a RefCell borrow: Objective-C release
            // can synchronously re-enter an IMK lifecycle callback.
            drop(self.ivars().client.replace(client));
        }
    }

    fn command_client(
        &self,
        info: Option<&NSDictionary<NSString, AnyObject>>,
    ) -> Option<Retained<AnyObject>> {
        info.and_then(|info| unsafe { msg_send![info, objectForKey: kIMKCommandClientName] })
            .or_else(|| self.ivars().client.borrow().clone())
    }

    fn ensure_session(&self) -> bool {
        if self.ivars().session.borrow().is_some() {
            return true;
        }
        if self.ivars().failed.get() {
            return false;
        }
        match state::with_host(|host| host.session()) {
            Ok(session) => {
                *self.ivars().session.borrow_mut() = Some(session);
                diagnostics::lifecycle("session_ready");
                true
            }
            Err(error) => {
                self.ivars().failed.set(true);
                diagnostics::lifecycle(&format!("session_failed: {error}"));
                state::with_host(|host| host.failure = Some(error));
                false
            }
        }
    }

    fn change_mode(&self, mode: InputMode, client: Option<&AnyObject>) {
        let outcome = self
            .ivars()
            .session
            .borrow_mut()
            .as_mut()
            .map(|session| session.set_mode(mode));
        state::with_host(|host| host.set_mode(mode));
        self.ivars().failed.set(false);
        self.ivars().client_failed.set(false);
        if let (Some(client), Some(outcome)) = (client, outcome.filter(|outcome| outcome.handled)) {
            self.apply(client, outcome);
        }
        diagnostics::lifecycle(&format!("mode={}", mode.label()));
    }

    fn change_punctuation(&self, mode: PunctuationMode) {
        if let Err(error) = state::with_host(|host| host.set_punctuation_mode(mode)) {
            diagnostics::lifecycle(&format!("settings_save_failed: {error}"));
            return;
        }
        if let Some(session) = self.ivars().session.borrow_mut().as_mut() {
            session.set_punctuation_mode(mode);
        }
        diagnostics::lifecycle(&format!("punctuation={mode:?}"));
    }

    pub fn select_from_panel(&self, row: usize, stamp: qiyan_ui::StampView) {
        let stamp = CandidateStamp {
            session: stamp.session,
            revision: stamp.revision,
            page: stamp.page,
        };
        let outcome = self
            .ivars()
            .session
            .borrow_mut()
            .as_mut()
            .map(|session| session.select_stamped(stamp, row));
        let client = self.ivars().client.borrow().clone();
        if let (Some(outcome), Some(client)) = (
            outcome.filter(|outcome| outcome.handled && !outcome.stale),
            client,
        ) {
            self.apply(&client, outcome);
        }
    }

    fn input(&self, key: Key, client: &AnyObject) -> bool {
        self.claim_active();
        if self.ivars().client_failed.get() {
            return false;
        }
        let mode = self.mode();
        let punctuation = state::with_host(|host| host.punctuation_mode());
        if let Some(session) = self.ivars().session.borrow_mut().as_mut() {
            if session.punctuation_mode() != punctuation {
                session.set_punctuation_mode(punctuation);
            }
        }
        let sync = self
            .ivars()
            .session
            .borrow_mut()
            .as_mut()
            .filter(|session| session.mode() != mode)
            .map(|session| session.set_mode(mode));
        if let Some(outcome) = sync {
            if !self.apply(client, outcome) {
                return false;
            }
        }
        if mode == InputMode::English {
            return false;
        }
        // Activation can be delayed by IMK; the first real key may initialize
        // the session too. A failure is reported once rather than retried per key.
        if !self.ensure_session() {
            return false;
        }
        let outcome = self
            .ivars()
            .session
            .borrow_mut()
            .as_mut()
            .expect("prepared session")
            .handle(key);
        if !outcome.handled {
            return false;
        }
        self.apply(client, outcome)
    }

    fn apply(&self, client: &AnyObject, outcome: Outcome) -> bool {
        if !text_client::apply(client, &outcome.effects) {
            if !self.ivars().client_failed.replace(true) {
                diagnostics::lifecycle("client_does_not_support_text_effects");
            }
            if let Some(session) = self.ivars().session.borrow_mut().as_mut() {
                session.invalidate();
            }
            self.publish(None, client);
            return false;
        }
        // None can mean an unchanged view (e.g. paging at a boundary), not
        // necessarily the end of composition.
        let snapshot = outcome.snapshot.or_else(|| {
            self.ivars()
                .session
                .borrow()
                .as_ref()
                .and_then(Session::snapshot)
        });
        self.publish(snapshot, client);
        true
    }

    fn publish(&self, snapshot: Option<qiyan_core::CandidateSnapshot>, client: &AnyObject) {
        if !state::with_host(|host| host.is_active(self as *const Self)) {
            return;
        }
        let view = candidate_view(snapshot);
        let existing = panel::current();
        if !view.show {
            if let Some(panel) = existing {
                panel.send(&view);
                panel.hide();
            }
            return;
        }
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let caret = text_client::caret_rect(client);
        panel::open(mtm, caret, &view);
    }

    fn finish(&self) {
        // IMK is deactivating/closing this client. Cancel internal state but
        // do not send ClearMarked to an endpoint that may already be gone.
        // Normal commits remain in commitComposition: while the client is live.
        self.ivars().discard_composition();
        if state::with_host(|host| host.is_active(self as *const Self)) {
            if let Some(panel) = panel::current() {
                panel.send(&CandidateView::default());
                panel.hide();
            }
        }
        diagnostics::lifecycle(&format!(
            "session_closed events={} handled={}",
            self.ivars().events.get(),
            self.ivars().handled.get()
        ));
    }
}

fn candidate_view(snapshot: Option<qiyan_core::CandidateSnapshot>) -> CandidateView {
    match snapshot {
        Some(snapshot) if !snapshot.preedit.is_empty() || !snapshot.candidates.is_empty() => {
            CandidateView {
                preedit: snapshot.preedit,
                page: snapshot.page,
                page_count: snapshot.page_count,
                total: snapshot.total,
                show: true,
                items: snapshot
                    .candidates
                    .iter()
                    .enumerate()
                    .map(|(index, candidate)| CandidateItem {
                        index,
                        text: candidate.text.clone(),
                        annotation: candidate.annotation.clone(),
                    })
                    .collect(),
                highlighted: snapshot.highlighted,
                stamp: qiyan_ui::StampView {
                    session: snapshot.stamp.session,
                    revision: snapshot.stamp.revision,
                    page: snapshot.stamp.page,
                },
            }
        }
        _ => CandidateView::default(),
    }
}

pub fn register() {
    let _ = QiyanInputController::class();
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::AllocAnyThread;
    use objc2_foundation::{NSObject, NSRange};

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "QiyanClosingClientProbe"]
        #[ivars = Cell<usize>]
        struct ClosingClient;
        unsafe impl NSObjectProtocol for ClosingClient {}
        impl ClosingClient {
            #[unsafe(method(setMarkedText:selectionRange:replacementRange:))]
            fn mark(&self, _text: &NSString, _selection: NSRange, _replacement: NSRange) { self.ivars().set(self.ivars().get() + 1); }
            #[unsafe(method(insertText:replacementRange:))]
            fn insert(&self, _text: &NSString, _replacement: NSRange) { self.ivars().set(self.ivars().get() + 1); }
        }
    );

    #[test]
    fn closing_a_composing_client_discards_state_without_remote_text_calls() {
        let Some(resources) = std::env::var_os("QIYAN_MSIME_RESOURCES") else {
            return;
        };
        let root = tempfile::tempdir().unwrap();
        let runtime = qiyan_msime::MsimeRuntime::prepare(
            &qiyan_msime::MsimeConfig::new(root.path(), resources).with_learning(false),
        )
        .unwrap();
        let mut session = Session::new(
            runtime.session().unwrap(),
            1,
            qiyan_core::SessionConfig::default(),
        );
        assert!(
            session
                .handle(Key::Character {
                    ch: 'n',
                    modifiers: qiyan_core::Modifiers::default()
                })
                .handled
        );
        let allocated = ClosingClient::alloc().set_ivars(Cell::new(0));
        let probe: Retained<ClosingClient> = unsafe { msg_send![super(allocated), init] };
        let ivars = Ivars::default();
        *ivars.session.borrow_mut() = Some(session);
        *ivars.client.borrow_mut() =
            unsafe { Retained::retain(&*probe as *const ClosingClient as *mut AnyObject) };
        ivars.discard_composition();
        assert!(ivars.session.borrow().is_none());
        assert!(ivars.client.borrow().is_none());
        assert_eq!(probe.ivars().get(), 0);
    }

    #[test]
    fn a_composing_snapshot_without_rows_is_not_hidden() {
        let snapshot = qiyan_core::CandidateSnapshot {
            stamp: CandidateStamp {
                session: 1,
                revision: 1,
                page: 0,
            },
            preedit: "n".to_owned(),
            page: 0,
            page_count: 1,
            page_size: 6,
            candidates: vec![],
            highlighted: None,
            total: 0,
        };
        let view = candidate_view(Some(snapshot));
        assert!(view.show);
        assert_eq!(view.preedit, "n");
        assert!(view.items.is_empty());
        assert!(!candidate_view(None).show);
    }
}
