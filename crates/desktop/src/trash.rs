//! Deleted clips: restore them or remove them for good.

use std::collections::HashSet;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _};
use gpui_kit::{div, prelude::*, px, App, ClickEvent, Context, Window};
use smartclipboard_core::app_state::AppState;
use smartclipboard_core::database::TrashItem;
use smartclipboard_core::events::EventSink;

use crate::format;
use crate::jobs;
use crate::theme::Palette;
use crate::widgets::{confirm, sticker, toast};

struct TrashView {
    state: AppState,
    events: EventSink,
    items: Option<Vec<TrashItem>>,
    selected: HashSet<i64>,
}

pub fn open(state: &AppState, events: &EventSink, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let view = TrashView {
            state: state.clone(),
            events: events.clone(),
            items: None,
            selected: HashSet::new(),
        };
        view.load(window, cx);
        view
    });
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title("휴지통")
            .w(px(560.))
            .on_ok(|_, _, _| false)
            .child(view.clone())
    });
}

impl TrashView {
    fn load(&self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn toggle_select(&mut self, id: i64, cx: &mut Context<Self>) {
        if !self.selected.remove(&id) {
            self.selected.insert(id);
        }
        cx.notify();
    }

    fn select_all(&mut self, cx: &mut Context<Self>) {
        if let Some(items) = &self.items {
            if self.selected.len() == items.len() && !items.is_empty() {
                self.selected.clear();
            } else {
                self.selected = items.iter().map(|item| item.id).collect();
            }
        }
        cx.notify();
    }

    fn selected_ids(&self) -> Vec<i64> {
        let mut ids: Vec<i64> = self.selected.iter().copied().collect();
        ids.sort_unstable();
        ids
    }

    fn restore_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn remove_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn empty_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn restore(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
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

    fn remove(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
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

impl Render for TrashView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        let items = self.items.as_deref().unwrap_or_default();
        let empty = self.items.is_some() && items.is_empty();
        let selected_count = self.selected.len();
        let all_selected = !items.is_empty() && selected_count == items.len();
        let rows: Vec<_> =
            items
                .iter()
                .map(|item| {
                    let id = item.id;
                    let checked = self.selected.contains(&id);
                    let text = format::collapse_whitespace(&item.content, 200);
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(10.))
                        .h(px(40.))
                        .rounded(px(6.))
                        .when(checked, |row| row.bg(palette.panel))
                        .child(
                            div()
                                .id(("select", id as u64))
                                .flex_none()
                                .w(px(16.))
                                .h(px(16.))
                                .rounded(px(4.))
                                .border_1()
                                .border_color(palette.blue)
                                .when(checked, |box_| box_.bg(palette.blue))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.toggle_select(id, cx)
                                })),
                        )
                        .child(sticker(&item.r#type, false, cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(if text.is_empty() {
                                    "(내용 없음)".to_string()
                                } else {
                                    text
                                }),
                        )
                        .children(item.deleted_at.as_deref().map(|time| {
                            div()
                                .flex_none()
                                .text_size(px(12.))
                                .text_color(palette.muted)
                                .child(format::relative_time(time))
                        }))
                        .child(
                            Button::new(("restore", id as u64))
                                .outline()
                                .small()
                                .label("복원")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.restore(id, window, cx)
                                })),
                        )
                        .child(
                            Button::new(("remove", id as u64))
                                .ghost()
                                .small()
                                .text_color(palette.red_text)
                                .label("영구 삭제")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.remove(id, window, cx)
                                })),
                        )
                })
                .collect();
        div()
            .flex()
            .flex_col()
            .text_size(px(13.))
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_color(palette.muted)
                            .child("옮긴 지 7일이 지나면 자동으로 지워집니다."),
                    )
                    .child(
                        Button::new("select-all")
                            .ghost()
                            .small()
                            .label(if all_selected {
                                "선택 해제"
                            } else {
                                "전체 선택"
                            })
                            .disabled(items.is_empty())
                            .on_click(cx.listener(|this, _, _, cx| this.select_all(cx))),
                    )
                    .child(
                        Button::new("restore-selected")
                            .outline()
                            .small()
                            .label(format!("선택 복원 ({selected_count})"))
                            .disabled(selected_count == 0)
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.restore_selected(window, cx)
                                }),
                            ),
                    )
                    .child(
                        Button::new("remove-selected")
                            .ghost()
                            .small()
                            .text_color(palette.red_text)
                            .label(format!("선택 삭제 ({selected_count})"))
                            .disabled(selected_count == 0)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.remove_selected(window, cx)),
                            ),
                    )
                    .child(
                        Button::new("empty-trash")
                            .ghost()
                            .small()
                            .text_color(palette.red_text)
                            .label("모두 비우기")
                            .disabled(items.is_empty())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.empty_all(window, cx)),
                            ),
                    ),
            )
            .when(empty, |view| {
                view.child(div().py(px(20.)).child("휴지통이 비어 있습니다."))
            })
            .when(!empty, |view| {
                view.child(
                    div()
                        .h(px((rows.len() as f32 * 40.).clamp(40., 320.)))
                        .child(
                            div()
                                .size_full()
                                .flex()
                                .flex_col()
                                .pr(px(12.))
                                .children(rows)
                                .overflow_y_scrollbar(),
                        ),
                )
            })
    }
}
