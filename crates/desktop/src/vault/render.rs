//! Vault dialog panes (Single Responsibility: locked/unlocked layout).

use super::*;

impl VaultView {
    fn render_locked(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_color(Palette::get(cx).muted)
                    .child(if self.has_password {
                        "창을 닫으면 다시 잠깁니다."
                    } else {
                        "비밀번호를 잊으면 보관한 내용을 되찾을 수 없습니다."
                    }),
            )
            .child(Input::new(&self.password).mask_toggle())
            .child(
                Button::new("unlock")
                    .primary()
                    .label(match (self.busy, self.has_password) {
                        (true, _) => "여는 중…",
                        (false, true) => "열기",
                        (false, false) => "만들고 열기",
                    })
                    .disabled(self.busy)
                    .on_click(cx.listener(|this, _, window, cx| this.unlock(window, cx))),
            )
    }

    fn render_unlocked(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        let rows: Vec<_> = self
            .items
            .iter()
            .map(|item| {
                let id = item.id;
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .h(px(40.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(item.label.clone()),
                    )
                    .child(
                        Button::new(("copy", id as u64))
                            .outline()
                            .small()
                            .label("복사")
                            .on_click(
                                cx.listener(move |this, _, window, cx| this.copy(id, window, cx)),
                            ),
                    )
                    .child(
                        Button::new(("delete", id as u64))
                            .ghost()
                            .small()
                            .text_color(palette.red_text)
                            .label("삭제")
                            .on_click(
                                cx.listener(move |this, _, window, cx| this.delete(id, window, cx)),
                            ),
                    )
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .map(|view| {
                if rows.is_empty() {
                    view.child(
                        div()
                            .text_color(palette.muted)
                            .child("보관한 항목이 없습니다. 아래에서 추가해 주세요."),
                    )
                } else {
                    view.child(
                        div().h(px((rows.len() as f32 * 40.).min(240.))).child(
                            div()
                                .size_full()
                                .flex()
                                .flex_col()
                                .pr(px(12.))
                                .children(rows)
                                .overflow_y_scrollbar(),
                        ),
                    )
                }
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().w(px(130.)).child(Input::new(&self.label)))
                    .child(div().flex_1().child(Input::new(&self.secret).mask_toggle()))
                    .child(
                        Button::new("add")
                            .primary()
                            .label("추가")
                            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
                    ),
            )
            .map(|view| {
                if !self.changing_password {
                    return view.child(
                        div().flex().child(
                            Button::new("change")
                                .ghost()
                                .small()
                                .label("마스터 비밀번호 바꾸기")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.changing_password = true;
                                    this.password.update(cx, |input, cx| {
                                        input.set_placeholder("현재 비밀번호", window, cx);
                                        input.focus(window, cx);
                                    });
                                    cx.notify();
                                })),
                        ),
                    );
                }
                view.child(
                    div()
                        .flex()
                        .gap_2()
                        .child(div().flex_1().child(Input::new(&self.password)))
                        .child(div().flex_1().child(Input::new(&self.new_password)))
                        .child(
                            Button::new("save-password")
                                .outline()
                                .label("바꾸기")
                                .disabled(self.busy)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.change_password(window, cx)
                                })),
                        ),
                )
            })
    }
}

impl Render for VaultView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = if self.unlocked {
            self.render_unlocked(cx).into_any_element()
        } else {
            self.render_locked(cx).into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .text_size(px(13.))
            .child(body)
            .children(
                self.error
                    .clone()
                    .map(|error| div().text_color(Palette::get(cx).red_text).child(error)),
            )
    }
}
