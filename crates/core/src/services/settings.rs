//! Capture-flag settings (Single Responsibility: privacy/paused state).
//! Takes effect at once; the caller persists the setting key.

use std::sync::atomic::Ordering;

use crate::app_state::AppState;
use crate::events::{AppEvent, EventSink};

/// Settings that keep the capture state ("1" or "0") across restarts.
pub const PRIVACY_SETTING: &str = "privacy_mode";
pub const PAUSED_SETTING: &str = "monitoring_paused";

/// Takes effect at once; the caller stores [`PRIVACY_SETTING`].
pub fn set_privacy(state: &AppState, events: &EventSink, enabled: bool) {
    state.privacy_mode.store(enabled, Ordering::SeqCst);
    events(AppEvent::PrivacyChanged(enabled));
}

/// Takes effect at once; the caller stores [`PAUSED_SETTING`].
pub fn set_monitoring(state: &AppState, events: &EventSink, enabled: bool) {
    state.monitoring_paused.store(!enabled, Ordering::SeqCst);
    events(AppEvent::MonitoringChanged(enabled));
}
