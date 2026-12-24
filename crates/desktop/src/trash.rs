//! Deleted clips: restore them or remove them for good.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Sizable as _, WindowExt as _};
use gpui_kit::{div, prelude::*, px, App, Context, Window};
use smartclipboard_core::app_state::AppState;
use smartclipboard_core::database::TrashItem;

use crate::format;
use crate::jobs::{self, Callback};
use crate::theme::Palette;
use crate::widgets::{confirm, sticker, toast};

struct TrashView {
    state: AppState,
    changed: Callback,
    items: Option<Vec<TrashItem>>,
}

pub fn open(state: &AppState, changed: Callback, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let view = TrashView {
            state: state.clone(),
            changed,
            items: None,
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
                cx.notify();
            },
        );
    }

    fn restore(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        jobs::run(
            &self.state,
            window,
            cx,
            move |state| state.db.restore_item(id),
            |this, result, window, cx| {
                match result {
                    Ok(_) => (this.changed)(window, cx),
                    Err(e) => {
                        tracing::error!("Restore failed: {:?}", e);
                        toast("복원하지 못했습니다.", window, cx);
                    }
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
        let rows: Vec<_> =
            items
                .iter()
                .map(|item| {
                    let id = item.id;
                    let text = format::collapse_whitespace(&item.content, 200);
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(10.))
                        .h(px(40.))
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
                    .text_color(palette.muted)
                    .child("옮긴 지 7일이 지나면 자동으로 지워집니다."),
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
