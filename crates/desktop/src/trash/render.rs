//! Trash dialog layout (Single Responsibility: rows + toolbar).

use super::*;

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
