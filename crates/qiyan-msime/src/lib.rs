//! MSIME behind the Qiyan session boundary.
//!
//! Nothing above this crate names an engine type: the host creates a
//! [`MsimeRuntime`] once, asks it for sessions, and drives those sessions
//! through `qiyan_core`.

mod config;
mod engine;
mod runtime;

pub use config::{MsimeConfig, Scheme};
pub use engine::MsimeSession;
pub use runtime::{MsimeError, MsimeRuntime};
