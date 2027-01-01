//! Root render (Single Responsibility: layout + key bindings).

use super::*;

impl Render for MainView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        div()
            .key_context("Main")
            .size_full()
            .flex()
            .flex_col()
            .bg(palette.bg)
            .text_color(palette.text)
            .text_size(px(13.))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                this.search
                    .update(cx, |search, cx| search.focus(window, cx))
            }))
            .on_action(
                cx.listener(|this, _: &Transform, window, cx| this.open_transform(window, cx)),
            )
            // The search field handles these keys itself, so take them first.
            .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                this.in_search(window, cx, |this, window, cx| {
                    this.move_selection(1, window, cx)
                })
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                this.in_search(window, cx, |this, window, cx| {
                    this.move_selection(-1, window, cx)
                })
            }))
            .capture_action(cx.listener(|this, _: &Enter, window, cx| {
                this.in_search(window, cx, Self::copy_selected)
            }))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                this.in_search(window, cx, |this, window, cx| {
                    this.search
                        .update(cx, |search, cx| search.set_value("", window, cx));
                    this.reload(window, cx);
                })
            }))
            .child(self.render_top_bar(window, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_sidebar(cx))
                    .child(self.render_list(window, cx))
                    .child(self.render_preview(cx)),
            )
    }
}

impl MainView {
    /// Runs `f` instead of the input's own handling when the search field has
    /// the focus; other inputs keep their keys.
    fn in_search(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>),
    ) {
        if self.search.read(cx).focus_handle(cx).is_focused(window) {
            f(self, window, cx);
            cx.stop_propagation();
        }
    }
}
