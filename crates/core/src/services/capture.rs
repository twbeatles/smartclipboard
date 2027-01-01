//! Background capture startup (Single Responsibility: listener wiring).

use std::sync::Arc;

use crate::app_state::AppState;
use crate::clipboard::ClipboardPipeline;
use crate::events::EventSink;

/// Starts background clipboard capture for the rest of the process lifetime.
/// The pipeline shares `AppState`'s guard with every internal write.
pub fn start_capture(state: &AppState, events: EventSink) {
    let pipeline =
        ClipboardPipeline::new(Arc::new(state.clone()), state.write_guard.clone(), events);
    let listener =
        crate::clipboard::win32::start_clipboard_listener(move || pipeline.process_event());
    std::mem::forget(listener);
}
