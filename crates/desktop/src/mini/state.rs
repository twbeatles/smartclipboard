//! Mini view model (Single Responsibility: search + paste flow).

use super::*;

pub(in crate::mini) struct MiniView {
    pub(in crate::mini) state: AppState,
    pub(in crate::mini) native: Option<NativeWindow>,
    /// The window that gets the paste.
    pub(in crate::mini) previous: Option<NativeWindow>,
    pub(in crate::mini) visible: bool,
    pub(in crate::mini) search: Entity<InputState>,
    pub(in crate::mini) items: Vec<HistoryItem>,
    pub(in crate::mini) loaded: bool,
    pub(in crate::mini) selected: usize,
    pub(in crate::mini) error: Option<SharedString>,
    pub(in crate::mini) scroll: UniformListScrollHandle,
    // Replacing the task drops a superseded load.
    pub(in crate::mini) load: Task<()>,
    pub(in crate::mini) _subscriptions: [Subscription; 3],
}

impl MiniView {
    pub(in crate::mini) fn new(
        state: AppState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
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
    pub(in crate::mini) fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(in crate::mini) fn hide(&mut self, cx: &mut Context<Self>) {
        self.visible = false;
        if let Some(native) = self.native {
            native_call(cx, move || native.hide());
        }
        cx.notify();
    }

    pub(in crate::mini) fn refocus_previous(&self, cx: &mut Context<Self>) {
        if let Some(previous) = self.previous {
            native_call(cx, move || previous.focus());
        }
    }

    pub(in crate::mini) fn reload(&mut self, cx: &mut Context<Self>) {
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

    pub(in crate::mini) fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        self.selected = index.min(self.items.len().saturating_sub(1));
        self.scroll
            .scroll_to_item(self.selected, ScrollStrategy::Nearest);
        cx.notify();
    }

    pub(in crate::mini) fn paste(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
}
