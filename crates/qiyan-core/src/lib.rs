//! Platform-independent input session: key actions, candidate paging and the
//! snapshots a user interface renders.
//!
//! The engine owns composition. This crate only decides what an action means,
//! which page and row are current, and which snapshot a click belongs to, so a
//! host neither keeps a second composition state machine nor commits a stale
//! candidate.

pub mod engine;
pub mod key;
pub mod mode;
pub mod product;
pub mod punctuation;
pub mod session;
pub mod snapshot;

pub use engine::{Engine, EngineCommand, EngineOutcome, EngineSnapshot};
pub use key::{Key, Modifiers};
pub use mode::InputMode;
pub use punctuation::PunctuationMode;
pub use session::{Effect, Outcome, Session, SessionConfig};
pub use snapshot::{Candidate, CandidateSnapshot, CandidateStamp, SessionId};
