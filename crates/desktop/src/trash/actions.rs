//! Trash flows (Single Responsibility: restore/delete).

use super::*;

impl TrashView {
    pub(in crate::trash) fn restore_selected(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ids = self.selected_ids();
        if ids.is_empty() {
            return;
        }
        self.selected.clear();
        cx.notify();
        jobs::edit(
            &self.state,
            &self.events,
            window,
            cx,
            move |state| {
                let mut done = 0usize;
                for id in &ids {
                    match state.db.restore_item(*id) {
                        Ok(_) => done += 1,
                        Err(e) => tracing::warn!("Batch restore skipped {}: {:?}", id, e),
                    }
                }
                Ok(done)
            },
            |this, result, window, cx| {
                match result {
                    Ok(done) => toast(format!("{done}개를 복원했습니다."), window, cx),
                    Err(e) => {
                        tracing::error!("Batch restore failed: {:?}", e);
                        toast("복원하지 못했습니다.", window, cx);
                    }
                }
                this.load(window, cx);
            },
        );
    }

    pub(in crate::trash) fn remove_selected(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ids = self.selected_ids();
        if ids.is_empty() {
            return;
        }
        let this = cx.weak_entity();
        let count = ids.len();
        confirm(
            "선택 영구 삭제",
            format!("선택한 {count}개 항목은 되돌릴 수 없습니다."),
            "영구 삭제",
            true,
            move |window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.selected.clear();
                    let batch = ids.clone();
                    jobs::run(
                        &this.state,
                        window,
                        cx,
                        move |state| {
                            for id in &batch {
                                if let Err(e) = state.db.permanent_delete(*id) {
                                    tracing::warn!("Batch delete skipped {}: {:?}", id, e);
                                }
                            }
                            Ok(())
                        },
                        |this, result, window, cx| {
                            if let Err(e) = result {
                                tracing::error!("Batch delete failed: {:?}", e);
                                toast("삭제하지 못했습니다.", window, cx);
                            }
                            this.load(window, cx);
                        },
                    );
                });
            },
            window,
            cx,
        );
    }

    pub(in crate::trash) fn empty_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.items.as_deref().unwrap_or_default().is_empty() {
            return;
        }
        let this = cx.weak_entity();
        confirm(
            "휴지통 비우기",
            "휴지통의 모든 항목을 영구 삭제합니다. 되돌릴 수 없습니다.",
            "모두 비우기",
            true,
            move |window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.selected.clear();
                    jobs::run(
                        &this.state,
                        window,
                        cx,
                        move |state| state.db.empty_trash(),
                        |this, result, window, cx| {
                            match result {
                                Ok(()) => toast("휴지통을 비웠습니다.", window, cx),
                                Err(e) => {
                                    tracing::error!("Empty trash failed: {:?}", e);
                                    toast("휴지통을 비우지 못했습니다.", window, cx);
                                }
                            }
                            this.load(window, cx);
                        },
                    );
                });
            },
            window,
            cx,
        );
    }

    pub(in crate::trash) fn restore(
        &mut self,
        id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        jobs::edit(
            &self.state,
            &self.events,
            window,
            cx,
            move |state| state.db.restore_item(id),
            |this, result, window, cx| {
                if let Err(e) = result {
                    tracing::error!("Restore failed: {:?}", e);
                    toast("복원하지 못했습니다.", window, cx);
                }
                this.load(window, cx);
            },
        );
    }

    pub(in crate::trash) fn remove(
        &mut self,
        id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        confirm(
            "영구 삭제",
            "이 항목은 되돌릴 수 없습니다.",
            "영구 삭제",
            true,
            move |window, cx| {
                let _ = this.update(cx, |this, cx| {
                    jobs::run(
                        &this.state,
                        window,
                        cx,
                        move |state| state.db.permanent_delete(id),
                        |this, result, window, cx| {
                            if let Err(e) = result {
                                tracing::error!("Permanent delete failed: {:?}", e);
                                toast("삭제하지 못했습니다.", window, cx);
                            }
                            this.load(window, cx);
                        },
                    )
                });
            },
            window,
            cx,
        );
    }
}
