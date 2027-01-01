//! Trash dialog state (Single Responsibility: view model + loading).

use std::collections::HashSet;

use super::*;

pub(in crate::trash) struct TrashView {
    pub(in crate::trash) state: AppState,
    pub(in crate::trash) events: EventSink,
    pub(in crate::trash) items: Option<Vec<TrashItem>>,
    pub(in crate::trash) selected: HashSet<i64>,
}

impl TrashView {
    pub(in crate::trash) fn load(&self, window: &mut Window, cx: &mut Context<Self>) {
        jobs::run(
            &self.state,
            window,
            cx,
            |state| state.db.get_trash(),
            |this, result, window, cx| {
                this.items = Some(result.unwrap_or_else(|e| {
                    tracing::error!("Failed to load the trash: {:?}", e);
                    toast("휴지통을 불러오지 못했습니다.", window, cx);
                    Vec::new()
                }));
                // Drop selections for rows that no longer exist.
                if let Some(items) = &this.items {
                    let live: HashSet<i64> = items.iter().map(|item| item.id).collect();
                    this.selected.retain(|id| live.contains(id));
                }
                cx.notify();
            },
        );
    }

    pub(in crate::trash) fn toggle_select(&mut self, id: i64, cx: &mut Context<Self>) {
        if !self.selected.remove(&id) {
            self.selected.insert(id);
        }
        cx.notify();
    }

    pub(in crate::trash) fn select_all(&mut self, cx: &mut Context<Self>) {
        if let Some(items) = &self.items {
            if self.selected.len() == items.len() && !items.is_empty() {
                self.selected.clear();
            } else {
                self.selected = items.iter().map(|item| item.id).collect();
            }
        }
        cx.notify();
    }

    pub(in crate::trash) fn selected_ids(&self) -> Vec<i64> {
        let mut ids: Vec<i64> = self.selected.iter().copied().collect();
        ids.sort_unstable();
        ids
    }
}
