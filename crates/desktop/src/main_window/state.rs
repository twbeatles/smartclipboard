//! Window state (Single Responsibility: view model + loading + selection).
//!
//! Owns `MainView`'s fields, background loading, selection bookkeeping and
//! the `change` helper that runs DB work off the UI thread.

use super::*;

pub(super) const HISTORY_LIMIT: usize = 200;
pub(super) const SEARCH_DELAY: Duration = Duration::from_millis(120);
pub(super) const TYPES: [&str; 6] = ["TEXT", "LINK", "CODE", "IMAGE", "COLOR", "FILE"];

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Filters {
    pub(super) pinned: bool,
    pub(super) bookmarked: bool,
    pub(super) item_type: Option<&'static str>,
    pub(super) collection: Option<i64>,
}

pub(super) enum Row {
    Heading(SharedString),
    Item(usize),
    /// Tells that older items exist beyond the loaded page.
    Limit,
}

pub struct MainView {
    pub(super) state: AppState,
    pub(super) events: EventSink,
    pub(super) commands: Sender<Command>,
    pub(super) search: Entity<InputState>,
    pub(super) note: Entity<InputState>,
    pub(super) list_focus: FocusHandle,
    pub(super) filters: Filters,
    pub(super) items: Vec<HistoryItem>,
    pub(super) rows: Vec<Row>,
    pub(super) list: ListState,
    pub(super) counts: HistoryCounts,
    pub(super) collections: Vec<Collection>,
    pub(super) loaded: bool,
    pub(super) selected: Option<i64>,
    /// The item being deleted and the one to select once it is gone.
    pub(super) deleting: Option<(i64, Option<i64>)>,
    /// The item whose note is in the input, and the note as last saved.
    pub(super) noted: Option<(i64, String)>,
    pub(super) image: Option<(i64, Arc<Image>)>,
    pub(super) update_busy: bool,
    // Replacing a task drops the superseded load.
    pub(super) load: Task<()>,
    pub(super) image_load: Task<()>,
    pub(super) _subscriptions: Vec<Subscription>,
}

impl MainView {
    pub(super) fn new(
        state: AppState,
        events: EventSink,
        commands: Sender<Command>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("복사한 내용 검색"));
        let note = cx.new(|cx| InputState::new(window, cx).placeholder("메모 추가"));
        let subscriptions = vec![
            cx.subscribe_in(&search, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.reload_after(SEARCH_DELAY, window, cx);
                }
            }),
            cx.subscribe_in(&note, window, |this, _, event, window, cx| match event {
                InputEvent::Blur => this.save_note(cx),
                InputEvent::PressEnter { .. } => {
                    this.save_note(cx);
                    this.list_focus.focus(window, cx);
                }
                _ => {}
            }),
            cx.observe_window_appearance(window, |_, _, cx| theme::refresh(cx)),
            cx.on_release(|this, cx| {
                this.save_note(cx);
                if let Some((_, image)) = this.image.take() {
                    image.remove_asset(cx);
                }
            }),
        ];
        search.update(cx, |search, cx| search.focus(window, cx));
        let mut this = Self {
            state,
            events,
            commands,
            search,
            note,
            list_focus: cx.focus_handle().tab_stop(true),
            filters: Filters::default(),
            items: Vec::new(),
            rows: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, px(200.)),
            counts: HistoryCounts::default(),
            collections: Vec::new(),
            loaded: false,
            selected: None,
            deleting: None,
            noted: None,
            image: None,
            update_busy: false,
            load: Task::ready(()),
            image_load: Task::ready(()),
            _subscriptions: subscriptions,
        };
        this.reload(window, cx);
        this
    }

    // ---------- Loading ----------

    pub(super) fn query(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_string()
    }

    pub(super) fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reload_after(Duration::ZERO, window, cx);
    }

    pub(super) fn reload_after(
        &mut self,
        delay: Duration,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let db = self.state.db.clone();
        let filters = self.filters;
        let query = self.query(cx);
        let searching = !query.is_empty();
        let executor = cx.background_executor().clone();
        let loading = cx.background_executor().spawn(async move {
            if !delay.is_zero() {
                executor.timer(delay).await;
            }
            let items = if searching || filters != Filters::default() {
                db.search_items(&SearchFilter {
                    query,
                    type_filter: filters
                        .item_type
                        .map(|item_type| format::type_label(item_type).to_string()),
                    bookmarked: filters.bookmarked.then_some(true),
                    pinned: filters.pinned.then_some(true),
                    collection_id: filters.collection,
                    limit: Some(HISTORY_LIMIT),
                    ..Default::default()
                })
            } else {
                db.list_history(HISTORY_LIMIT)
            }?;
            smartclipboard_core::errors::Result::Ok((
                items,
                db.history_counts()?,
                db.get_collections()?,
            ))
        });
        self.load = cx.spawn_in(window, async move |this, cx| {
            let loaded = loading.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match loaded {
                    Ok((items, counts, collections)) => {
                        this.items = items;
                        let saver = Saver::get(cx);
                        for item in &mut this.items {
                            if let Some(note) = saver.pending_note(item.id) {
                                item.note = note;
                            }
                        }
                        this.counts = counts;
                        this.collections = collections;
                        this.show_items(searching, window, cx);
                    }
                    Err(e) => {
                        tracing::error!("Failed to load the history: {:?}", e);
                        toast("기록을 불러오지 못했습니다.", window, cx);
                    }
                }
                this.loaded = true;
                cx.notify();
            });
        });
    }

    pub(super) fn show_items(
        &mut self,
        searching: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.rows = build_rows(&self.items, searching);
        let scroll = self.list.logical_scroll_top();
        self.list.reset(self.rows.len());
        let next = self
            .deleting
            .filter(|(id, _)| self.selected == Some(*id))
            .and_then(|(_, next)| next);
        let selected = self
            .index_of(self.selected)
            .or(self.index_of(next))
            .or((!self.items.is_empty()).then_some(0));
        if self.index_of(self.selected).is_some() {
            // The same selection: a background reload must not move the list.
            self.list.scroll_to(scroll);
        }
        self.show_selection(selected.map(|index| self.items[index].id), window, cx);
    }

    pub(super) fn index_of(&self, id: Option<i64>) -> Option<usize> {
        let id = id?;
        self.items.iter().position(|item| item.id == id)
    }

    pub(super) fn selected_item(&self) -> Option<&HistoryItem> {
        self.index_of(self.selected).map(|index| &self.items[index])
    }

    // ---------- Selection ----------

    pub(super) fn show_selection(
        &mut self,
        id: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected = id;
        let note = self
            .selected_item()
            .map(|item| (item.id, item.note.clone()));
        let same_item = self.noted.as_ref().map(|(id, _)| *id) == id;
        // Keep what is being typed when only the list was reloaded.
        let unsaved = same_item
            && self
                .noted
                .as_ref()
                .is_some_and(|(_, saved)| self.note.read(cx).value() != saved.as_str());
        if !unsaved {
            self.save_note(cx);
            if self.noted != note {
                let text = note.as_ref().map(|(_, text)| text.clone());
                self.note.update(cx, |input, cx| {
                    input.set_value(text.unwrap_or_default(), window, cx)
                });
                self.noted = note;
            }
        }
        self.load_image(window, cx);
        cx.notify();
    }

    pub(super) fn select_index(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.items.get(index).map(|item| item.id) else {
            return;
        };
        self.show_selection(Some(id), window, cx);
        let row = self
            .rows
            .iter()
            .position(|row| matches!(row, Row::Item(i) if *i == index));
        if let Some(row) = row {
            // Keep the heading of the first item in view.
            self.list
                .scroll_to_reveal_item(if index == 0 { 0 } else { row });
        }
    }

    pub(super) fn move_selection(
        &mut self,
        delta: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.index_of(self.selected).unwrap_or(0);
        let last = self.items.len().saturating_sub(1);
        self.select_index(current.saturating_add_signed(delta).min(last), window, cx);
    }

    pub(super) fn save_note(&mut self, cx: &mut App) {
        let Some((id, saved)) = self.noted.as_mut() else {
            return;
        };
        let text = self.note.read(cx).value().to_string();
        if text == *saved {
            return;
        }
        if let Some(item) = self.items.iter_mut().find(|item| item.id == *id) {
            item.note = text.clone();
        }
        *saved = text.clone();
        Saver::get(cx).save(&self.state, Key::Note(*id), text, cx);
    }

    // ---------- Item actions ----------

    /// Changes the database off the UI thread, then reloads the list.
    pub(super) fn change(
        &mut self,
        failure: &'static str,
        work: impl FnOnce(&AppState) -> smartclipboard_core::errors::Result<()> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        jobs::edit(
            &self.state,
            &self.events,
            window,
            cx,
            work,
            move |_, result, window, cx| {
                if let Err(e) = result {
                    tracing::error!("{} {:?}", failure, e);
                    toast(failure, window, cx);
                }
            },
        );
    }
}
