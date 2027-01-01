//! Palette-action execution (Single Responsibility: action effects).

use crate::action_palette::{action_effect, execute_action};
use crate::app_state::AppState;
use crate::errors::{AppError, Result};

use super::internal::write_internal_text;

/// Runs a palette action on a history item. `replace` actions write the
/// result back to the same row (merge on duplicate) and to the clipboard;
/// `copy` actions (e.g. hashes) only write the clipboard so the source text
/// survives; `view` actions (statistics) only return the result. Never
/// re-triggers the automatic copy-rule pipeline.
pub fn run_palette_action(state: &AppState, item_id: i64, action_id: &str) -> Result<String> {
    let detail = state.db.get_history_detail(item_id)?;
    let output = execute_action(action_id, &detail.content)?;
    let effect = action_effect(action_id);
    if effect == "view" {
        return Ok(output);
    }
    // The clipboard can be held by another app, so write it first: an error
    // then always means that the item is unchanged.
    if !write_internal_text(state, &output) {
        return Err(AppError::Internal(
            "Palette result could not be written to clipboard".into(),
        ));
    }
    if effect == "replace" {
        state
            .db
            .replace_text_item_or_merge(item_id, &output, &detail.r#type)?;
    }
    Ok(output)
}
