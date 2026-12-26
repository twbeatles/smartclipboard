//! Notifications the core sends to whichever UI is running.

use std::sync::Arc;

use crate::clipboard::fetch_title::TitleEvent;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppEvent {
    HistoryChanged {
        id: i64,
        item_type: String,
        updated: bool,
    },
    /// Privacy mode is now on (`true`) or off.
    PrivacyChanged(bool),
    /// Clipboard capture is now running (`true`) or paused.
    MonitoringChanged(bool),
    TitleFetched {
        item_ids: Vec<i64>,
        url: String,
        title: Option<String>,
        message: String,
    },
    /// A capture was skipped for a reason the user should know
    /// (e.g. oversized clipboard content). No list reload is needed.
    CaptureSkipped { reason: String },
}

impl AppEvent {
    /// The user edited the history, not necessarily one item.
    pub fn history_edited() -> Self {
        AppEvent::HistoryChanged {
            id: 0,
            item_type: String::new(),
            updated: true,
        }
    }
}

/// Called from background threads: implementations must hop to the UI thread.
pub type EventSink = Arc<dyn Fn(AppEvent) + Send + Sync>;

impl From<TitleEvent> for AppEvent {
    fn from(event: TitleEvent) -> Self {
        AppEvent::TitleFetched {
            item_ids: event.item_ids,
            url: event.url,
            title: event.title,
            message: event.message,
        }
    }
}
