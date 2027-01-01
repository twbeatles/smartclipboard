//! Manual page-title fetch (Single Responsibility: URL title queueing).

use std::sync::Arc;

use crate::app_state::AppState;
use crate::clipboard::fetch_title::extract_first_url;
use crate::errors::Result;
use crate::events::EventSink;

/// Manually (re)fetches the page title for a row containing a URL. Returns
/// `true` when a fetch was queued; the result arrives as
/// `AppEvent::TitleFetched`.
pub fn fetch_title(state: &AppState, events: &EventSink, id: i64) -> Result<bool> {
    let detail = state.db.get_history_detail(id)?;
    let Some(url) = extract_first_url(&detail.content) else {
        return Ok(false);
    };
    let events = Arc::clone(events);
    state
        .title_fetcher
        .fetch_async(&url, id, move |event| events(event.into()));
    Ok(true)
}
