//! The InputMethodKit controller: one per text client.
//!
//! It forwards key events to the session, applies the ordered effects to the
//! client, and publishes the candidate snapshot to the NSH surface. It keeps no
//! composition state of its own.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::rc::{Allocated, Retained};
use objc2::runtime::AnyObject;
use objc2::runtime::Bool;
use objc2::runtime::NSObjectProtocol;
use objc2::{define_class, msg_send, ClassType, DefinedClass, MainThreadMarker};
use objc2_app_kit::NSEvent;
use objc2_input_method_kit::IMKServer;

use qiyan_core::{CandidateStamp, Effect, Key, Outcome, Session};
use qiyan_msime::MsimeSession;
use qiyan_ui::{CandidateItem, CandidateView};

use crate::keys;
use crate::panel::CandidatePanel;
use crate::state;
use crate::text_client;

#[derive(Default)]
pub struct Ivars {
    session: RefCell<Option<Session<MsimeSession>>>,
    client: RefCell<Option<Retained<AnyObject>>>,
    panel: RefCell<Option<Rc<CandidatePanel>>>,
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
        fn init(
            this: Allocated<Self>,
            server: Option<&IMKServer>,
            delegate: Option<&AnyObject>,
            client: Option<&AnyObject>,
        ) -> Option<Retained<Self>> {
            let this = this.set_ivars(Ivars::default());
            // SAFETY: the superclass initializer is the designated one, called
            // with the allocated instance whose ivars are initialized.
            let this: Option<Retained<Self>> = unsafe {
                msg_send![
                    super(this),
                    initWithServer: server,
                    delegate: delegate,
                    client: client
                ]
            };
            match this {
                Some(this) => {
                    if let Some(client) = client {
                        // SAFETY: the client outlives the session it belongs
                        // to; the reference is used only while the controller
                        // is activated.
                        let client = unsafe {
                            Retained::retain(client as *const AnyObject as *mut AnyObject)
                        };
                        *this.ivars().client.borrow_mut() = client;
                    }
                    Some(this)
                }
                None => None,
            }
        }

        #[unsafe(method(activateServer:))]
        fn activate_server(&self, sender: Option<&AnyObject>) {
            if let Some(client) = sender {
                // SAFETY: see `init`.
                let client =
                    unsafe { Retained::retain(client as *const AnyObject as *mut AnyObject) };
                *self.ivars().client.borrow_mut() = client;
            }
            let session = state::with_host(|host| host.session());
            match session {
                Ok(session) => {
                    *self.ivars().session.borrow_mut() = Some(session);
                }
                Err(error) => {
                    log::error!("no input session: {error}");
                    *self.ivars().session.borrow_mut() = None;
                    state::with_host(|host| host.failure = Some(error));
                }
            }
            state::with_host(|host| host.set_active(self as *const Self));
        }

        #[unsafe(method(deactivateServer:))]
        fn deactivate_server(&self, _sender: Option<&AnyObject>) {
            self.finish();
            state::with_host(|host| host.clear_active());
        }

        #[unsafe(method(inputControllerWillClose))]
        fn will_close(&self) {
            self.finish();
            state::with_host(|host| host.clear_active());
        }

        #[unsafe(method(handleEvent:client:))]
        fn handle_event(&self, event: Option<&NSEvent>, sender: Option<&AnyObject>) -> Bool {
            let (Some(event), Some(client)) = (event, sender) else {
                return Bool::NO;
            };
            let Some(key) = keys::action(event) else {
                return Bool::NO;
            };
            Bool::new(self.input(key, client))
        }

        #[unsafe(method(inputText:client:))]
        fn input_text(
            &self,
            text: Option<&objc2_foundation::NSString>,
            client: Option<&AnyObject>,
        ) -> Bool {
            let (Some(text), Some(client)) = (text, client) else {
                return Bool::NO;
            };
            let mut handled = false;
            for ch in text.to_string().chars() {
                if ch.is_ascii() {
                    handled |= self.input(
                        Key::Character {
                            ch: ch.to_ascii_lowercase(),
                            modifiers: qiyan_core::Modifiers::default(),
                        },
                        client,
                    );
                }
            }
            Bool::new(handled)
        }

        #[unsafe(method(didCommandBySelector:client:))]
        fn did_command(
            &self,
            _selector: Option<objc2::runtime::Sel>,
            _client: Option<&AnyObject>,
        ) -> Bool {
            Bool::NO
        }

        #[unsafe(method(commitComposition:))]
        fn commit_composition(&self, sender: Option<&AnyObject>) {
            let client = sender
                .and_then(|client| unsafe {
                    Retained::retain(client as *const AnyObject as *mut AnyObject)
                })
                .or_else(|| self.ivars().client.borrow().clone());
            let Some(client) = client else {
                return;
            };
            let outcome = {
                let mut guard = self.ivars().session.borrow_mut();
                guard.as_mut().map(|session| session.handle(Key::Enter))
            };
            if let Some(outcome) = outcome.filter(|outcome| outcome.handled) {
                self.apply(&client, outcome);
            }
        }
    }
);

impl QiyanInputController {
    /// Called from the candidate surface, on the main thread, with the row and
    /// the stamp of the snapshot it was rendered from.
    pub fn select_from_panel(&self, row: usize, stamp: qiyan_ui::StampView) {
        let stamp = CandidateStamp {
            session: stamp.session,
            revision: stamp.revision,
            page: stamp.page,
        };
        let outcome = {
            let mut guard = self.ivars().session.borrow_mut();
            match guard.as_mut() {
                Some(session) => session.select_stamped(stamp, row),
                None => return,
            }
        };
        if outcome.stale {
            log::debug!("ignored a click on a stale snapshot");
            return;
        }
        let client = self.ivars().client.borrow().clone();
        if let Some(client) = client {
            self.apply(&client, outcome);
        }
    }

    fn input(&self, key: Key, client: &AnyObject) -> bool {
        let outcome = {
            let mut guard = self.ivars().session.borrow_mut();
            let Some(session) = guard.as_mut() else {
                return false;
            };
            session.handle(key)
        };
        if !outcome.handled {
            return false;
        }
        self.apply(client, outcome);
        true
    }

    /// Apply the effects in order, then redraw the candidates.
    fn apply(&self, client: &AnyObject, outcome: Outcome) {
        for effect in &outcome.effects {
            match effect {
                Effect::SetMarked(text) => text_client::set_marked_text(client, text),
                Effect::ClearMarked => text_client::clear_marked_text(client),
                Effect::Insert(text) => text_client::insert_text(client, text),
            }
        }
        self.publish(outcome.snapshot, client);
    }

    fn publish(&self, snapshot: Option<qiyan_core::CandidateSnapshot>, client: &AnyObject) {
        let view = match snapshot {
            Some(snapshot) if !snapshot.candidates.is_empty() => CandidateView {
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
            },
            _ => CandidateView::default(),
        };

        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let caret = text_client::caret_rect(client);
        let existing = self.ivars().panel.borrow().clone();
        match existing {
            Some(panel) => {
                panel.send(&view);
                if view.show {
                    panel.show(mtm, caret, &view);
                } else {
                    panel.hide();
                }
            }
            None if view.show => {
                // The first snapshot brings the panel into being at the caret;
                // creating it later would flash a window at the origin.
                let panel = crate::panel::open(mtm, caret, &view);
                panel.send(&view);
                *self.ivars().panel.borrow_mut() = Some(panel);
            }
            None => {}
        }
    }

    /// Drop the composition and hide the panel without touching the session.
    fn finish(&self) {
        let outcome = {
            let mut guard = self.ivars().session.borrow_mut();
            guard.as_mut().map(|session| session.invalidate())
        };
        if let Some(outcome) = outcome {
            let client = self.ivars().client.borrow().clone();
            if let Some(client) = client {
                for effect in &outcome.effects {
                    match effect {
                        Effect::ClearMarked => text_client::clear_marked_text(&client),
                        Effect::SetMarked(text) => text_client::set_marked_text(&client, text),
                        Effect::Insert(text) => text_client::insert_text(&client, text),
                    }
                }
            }
        }
        *self.ivars().session.borrow_mut() = None;
        *self.ivars().client.borrow_mut() = None;
        if let Some(panel) = self.ivars().panel.borrow().clone() {
            panel.hide();
        }
    }
}

// `InputMethodServerDelegateClass`: IMK instantiates this with plain `init`, so
// it carries no state and implements nothing optional.
define_class!(
    // SAFETY: the superclass has no additional requirements.
    #[unsafe(super(objc2::runtime::NSObject))]
    #[name = "QiyanInputServerDelegate"]
    pub struct QiyanInputServerDelegate;

    unsafe impl NSObjectProtocol for QiyanInputServerDelegate {}
);

/// Make the classes exist before `IMKServer` looks them up in `Info.plist`.
pub fn register() {
    let _ = QiyanInputController::class();
    let _ = QiyanInputServerDelegate::class();
}
