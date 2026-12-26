//! The Alt+V window: search the history and paste into the previous app.

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Enter, Escape, Input, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::{
    div, prelude::*, px, size, uniform_list, AnyWindowHandle, AsyncApp, Bounds, ClickEvent,
    Context, Entity, Pixels, Result, ScrollStrategy, SharedString, Size, Subscription, Task,
    UniformListScrollHandle, Window, WindowBounds, WindowKind, WindowOptions,
};
use smartclipboard_core::app_state::AppState;
use smartclipboard_core::database::{HistoryItem, SearchFilter};
use smartclipboard_core::paste;

use crate::format;
use crate::theme::{self, Palette};
use crate::widgets::{capture_label, capture_status, sticker};
use crate::win32::NativeWindow;

const ROW_LIMIT: usize = 30;
const WINDOW_SIZE: Size<Pixels> = size(px(420.), px(520.));
/// Time for the previous app to regain focus before Ctrl+V.
const REFOCUS_DELAY: Duration = Duration::from_millis(120);

/// Owns the reusable, initially hidden window.
pub struct MiniWindow {
    window: AnyWindowHandle,
    view: Entity<MiniView>,
}

impl MiniWindow {
    pub async fn open(state: AppState, cx: &mut AsyncApp) -> Result<Self> {
        let opening = cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    WINDOW_SIZE,
                    cx,
                ))),
                titlebar: None,
                focus: false,
                show: false,
                kind: WindowKind::PopUp,
                is_resizable: false,
                is_minimizable: false,
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| MiniView::new(state, window, cx))
            })
        });
        let (window, view) = opening.await?;
        Ok(Self { window, view })
    }

    pub fn toggle(&self, cx: &mut AsyncApp) {
        self.update(cx, |view, window, cx| {
            if view.visible {
                view.hide(cx);
            } else {
                view.show(window, cx);
            }
        });
    }

    pub fn reload_if_visible(&self, cx: &mut AsyncApp) {
        self.update(cx, |view, _, cx| {
            if view.visible {
                view.reload(cx);
            }
        });
    }

    fn update(
        &self,
        cx: &mut AsyncApp,
        f: impl FnOnce(&mut MiniView, &mut Window, &mut Context<MiniView>),
    ) {
        let result = self.window.update(cx, |_, window, cx| {
            self.view.update(cx, |view, cx| f(view, window, cx))
        });
        if let Err(e) = result {
            tracing::error!("Mini window is gone: {:?}", e);
        }
    }
}

/// Showing, hiding and focusing windows sends messages that GPUI handles
/// synchronously, and it drops them while the app is being updated. So these
/// calls run on the UI thread after the current update, in order.
fn native_call(cx: &mut Context<MiniView>, call: impl FnOnce() + 'static) {
    cx.spawn(async move |_, _| call()).detach();
}

struct MiniView {
    state: AppState,
    native: Option<NativeWindow>,
    /// The window that gets the paste.
    previous: Option<NativeWindow>,
    visible: bool,
    search: Entity<InputState>,
    items: Vec<HistoryItem>,
    loaded: bool,
    selected: usize,
    error: Option<SharedString>,
    scroll: UniformListScrollHandle,
    // Replacing the task drops a superseded load.
    load: Task<()>,
    _subscriptions: [Subscription; 3],
}

impl MiniView {
    fn new(state: AppState, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("검색해서 붙여넣기"));
        let subscriptions = [
            cx.observe_window_appearance(window, |_, _, cx| theme::refresh(cx)),
            cx.subscribe(&search, |this, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    this.reload(cx);
                }
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if this.visible && !window.is_window_active() {
                    this.hide(cx);
                }
            }),
        ];
        Self {
            state,
            native: NativeWindow::of(window),
            previous: None,
            visible: false,
            search,
            items: Vec::new(),
            loaded: false,
            selected: 0,
            error: None,
            scroll: UniformListScrollHandle::new(),
            load: Task::ready(()),
            _subscriptions: subscriptions,
        }
    }

    /// The window is reused: start fresh each time it is shown.
    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(native) = self.native else { return };
        if !self.visible {
            self.previous = NativeWindow::foreground();
        }
        self.error = None;
        self.search.update(cx, |search, cx| {
            search.set_value("", window, cx);
            search.focus(window, cx);
        });
        self.reload(cx);
        native_call(cx, move || native.show_centered_at_cursor(WINDOW_SIZE));
        self.visible = true;
        cx.notify();
    }

    fn hide(&mut self, cx: &mut Context<Self>) {
        self.visible = false;
        if let Some(native) = self.native {
            native_call(cx, move || native.hide());
        }
        cx.notify();
    }

    fn refocus_previous(&self, cx: &mut Context<Self>) {
        if let Some(previous) = self.previous {
            native_call(cx, move || previous.focus());
        }
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let db = self.state.db.clone();
        let query = self.search.read(cx).value().trim().to_string();
        let rows = cx.background_executor().spawn(async move {
            if query.is_empty() {
                db.list_history(ROW_LIMIT)
            } else {
                db.search_items(&SearchFilter {
                    query,
                    limit: Some(ROW_LIMIT),
                    ..Default::default()
                })
            }
        });
        self.load = cx.spawn(async move |this, cx| {
            let rows = rows.await;
            let _ = this.update(cx, |this, cx| {
                match rows {
                    Ok(rows) => {
                        this.items = rows;
                        this.loaded = true;
                        this.select(0, cx);
                    }
                    Err(e) => {
                        tracing::error!("Mini window load failed: {:?}", e);
                        this.error = Some("목록을 불러오지 못했습니다.".into());
                    }
                }
                cx.notify();
            });
        });
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        self.selected = index.min(self.items.len().saturating_sub(1));
        self.scroll
            .scroll_to_item(self.selected, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn paste(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.items.get(index).map(|item| item.id) else {
            return;
        };
        self.error = None;
        self.hide(cx);
        self.refocus_previous(cx);
        let state = self.state.clone();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(REFOCUS_DELAY).await;
            if let Err(e) = paste::paste_item(&state, &state.write_guard, id) {
                tracing::warn!("Paste failed: {:?}", e);
                // The window is already hidden: come back with an error
                // instead of failing silently.
                let _ = this.update_in(cx, |this, window, cx| {
                    this.error = Some("붙여넣지 못했습니다. 다시 시도해 주세요.".into());
                    this.show(window, cx);
                });
            }
        })
        .detach();
    }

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
