//! Native macOS input source registration shared by the IMK executable and
//! installation diagnostics. UI and input sessions live in the executable.

pub mod candidate_appearance;
pub mod diagnostics;
pub mod icons;
pub mod input_menu;
pub mod keys;
pub mod registration;
pub mod settings;
pub mod text_client;
pub mod text_client_probe;
pub mod text_metrics;
