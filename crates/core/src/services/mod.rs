//! Operations shared by every UI: each one combines the database, the
//! clipboard and the shared write guard, so shells never repeat that logic.
//!
//! Split by responsibility (SOLID/SRP): `state` builds startup state,
//! `capture` wires the background listener, `settings` owns capture flags,
//! `palette` runs palette actions, `secrets` owns timed secret clearing,
//! `title` queues page-title fetches, and `internal` owns the guarded
//! clipboard-write helper shared by the rest.

mod capture;
mod internal;
mod palette;
mod secrets;
mod settings;
mod state;
mod title;

pub use capture::start_capture;
pub use palette::run_palette_action;
pub use secrets::{clear_armed_clipboard, copy_secret};
pub use settings::{set_monitoring, set_privacy, PAUSED_SETTING, PRIVACY_SETTING};
pub use state::open_app_state;
pub use title::fetch_title;
