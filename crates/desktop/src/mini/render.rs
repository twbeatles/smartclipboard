//! Mini popup layout (Single Responsibility: rows + footer).

use super::*;

impl MiniView {
    fn render_row(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        let item = &self.items[index];
        let selected = index == self.selected;
        div().h(px(40.)).w_full().px(px(6.)).child(
            div()
                .id(index)
                .flex()
                .items_center()
                .gap(px(10.))
                .size_full()
                .px_2()
                .rounded(px(6.))
                .when(selected, |row| row.bg(palette.panel))
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    if this.selected != index {
                        this.selected = index;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.paste(index, window, cx)
                }))
                .child(sticker(&item.r#type, selected, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.))
                        .child(format::summarize(item)),
                )
                .when(item.pinned, |row| {
                    row.child(
                        Icon::new(IconName::Pin)
                            .with_size(px(12.))
                            .text_color(palette.blue),
                    )
                })
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(palette.muted)
                        .child(format::relative_time(&item.timestamp)),
                ),
        )
    }

    fn render_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        if self.items.is_empty() {
            let message = if !self.loaded {
                ""
            } else if self.search.read(cx).value().is_empty() {
                "아직 복사한 내용이 없습니다."
            } else {
                "검색 결과가 없습니다."
            };
            return div()
                .flex_1()
                .p_6()
                .text_center()
                .text_color(Palette::get(cx).muted)
                .child(message)
                .into_any_element();
        }
        uniform_list(
            "history",
            self.items.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|index| this.render_row(index, cx).into_any_element())
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .flex_1()
        .py(px(6.))
        .into_any_element()
    }
}

impl Render for MiniView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        let hint = |key: &'static str, action: &'static str| {
            div()
                .flex()
                .gap_1()
                .child(div().text_color(palette.text).child(key))
                .child(action)
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(palette.bg)
            .text_color(palette.text)
            .text_size(px(13.))
            .border_1()
            .border_color(palette.blue)
            // The focused input handles these keys itself, so take them first.
            // While the IME is composing they go to the IME, not to GPUI.
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                this.select(this.selected + 1, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                this.select(this.selected.saturating_sub(1), cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &Enter, window, cx| {
                this.paste(this.selected, window, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &Escape, _, cx| {
                this.hide(cx);
                this.refocus_previous(cx);
                cx.stop_propagation();
            }))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .px(px(14.))
                    .h(px(46.))
                    .border_b_2()
                    .border_color(palette.blue)
                    .child(
                        Icon::new(IconName::Search)
                            .with_size(px(15.))
                            .text_color(palette.blue),
                    )
                    .child(Input::new(&self.search).appearance(false).flex_1()),
            )
            .child(self.render_list(cx))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(14.))
                    .px(px(14.))
                    .h(px(30.))
                    .bg(palette.panel)
                    .text_size(px(12.))
                    .text_color(palette.muted)
                    .map(|footer| match self.error.clone() {
                        Some(error) => footer.text_color(palette.text).child(error),
                        None => footer
                            .child(hint("↑↓", "이동"))
                            .child(hint("Enter", "붙여넣기"))
                            .child(hint("Esc", "닫기"))
                            .when(!capture_status(&self.state).1, |footer| {
                                footer.child(
                                    capture_label(&self.state, cx)
                                        .ml_auto()
                                        .text_color(palette.text),
                                )
                            }),
                    }),
            )
    }
}
