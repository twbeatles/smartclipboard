//! The main window: search, filters, the history list and the preview.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use async_channel::Sender;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Enter, Escape, Input, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Icon, Sizable as _, ThemeStyled as _, WindowExt as _};
use gpui_kit::{
    actions, div, list, prelude::*, px, size, AnyElement, AnyWindowHandle, App, AsyncApp, Bounds,
    ClickEvent, Context, Entity, FocusHandle, Focusable as _, FontWeight, Image, KeyBinding,
    ListAlignment, ListState, PathPromptOptions, Result, SharedString, Subscription, Task,
    TitlebarOptions, WeakEntity, Window, WindowBounds, WindowControlArea, WindowOptions,
};
use smartclipboard_core::app_state::AppState;
use smartclipboard_core::database::{Collection, HistoryCounts, HistoryItem, SearchFilter};
use smartclipboard_core::events::{AppEvent, EventSink};
use smartclipboard_core::updater::flow as updates;
use smartclipboard_core::{import_export, paste, services};

use crate::format::{self, Day};
use crate::saver::{Key, Saver};
use crate::shell::Command;
use crate::theme::{self, Palette, Preference};
use crate::widgets::{capture_label, confirm, sticker, toast, window_button};
use crate::win32::NativeWindow;
use crate::{jobs, transform, trash, vault};

mod preview;

const HISTORY_LIMIT: usize = 200;
const SEARCH_DELAY: Duration = Duration::from_millis(120);
const TYPES: [&str; 6] = ["TEXT", "LINK", "CODE", "IMAGE", "COLOR", "FILE"];

actions!(
    main_window,
    [
        SelectNext,
        SelectPrevious,
        CopySelected,
        DeleteSelected,
        FocusSearch,
        Transform
    ]
);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("down", SelectNext, Some("History")),
        KeyBinding::new("up", SelectPrevious, Some("History")),
        KeyBinding::new("enter", CopySelected, Some("History")),
        KeyBinding::new("delete", DeleteSelected, Some("History")),
        KeyBinding::new("ctrl-f", FocusSearch, Some("Main")),
        KeyBinding::new("alt-a", Transform, Some("Main")),
    ]);
}

/// Closing the window frees it; showing it again opens a new one.
pub struct MainWindow {
    window: AnyWindowHandle,
    view: WeakEntity<MainView>,
}

impl MainWindow {
    pub async fn open(
        state: AppState,
        events: EventSink,
        commands: Sender<Command>,
        cx: &mut AsyncApp,
    ) -> Result<Self> {
        let opening = cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1000.), px(660.)),
                    cx,
                ))),
                window_min_size: Some(size(px(820.), px(480.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("SmartClipboard Pro".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| MainView::new(state, events, commands, window, cx))
            })
        });
        let (window, view) = opening.await?;
        Ok(Self {
            window,
            view: view.downgrade(),
        })
    }

    /// Returns `false` when the window has been closed.
    pub fn activate(&self, cx: &mut AsyncApp) -> bool {
        match self
            .window
            .update(cx, |_, window, _| NativeWindow::of(window))
        {
            Ok(Some(native)) => {
                native.bring_to_front();
                true
            }
            _ => false,
        }
    }

    pub fn is_open(&self, cx: &mut AsyncApp) -> bool {
        self.window.update(cx, |_, _, _| ()).is_ok()
    }

    pub fn notify(&self, message: impl Into<SharedString>, cx: &mut AsyncApp) {
        let message = message.into();
        let _ = self.window.update(cx, |_, window, cx| {
            toast(message, window, cx);
        });
    }

    pub fn reload(&self, cx: &mut AsyncApp) {
        let _ = self.window.update(cx, |_, window, cx| {
            self.view.update(cx, |view, cx| view.reload(window, cx))
        });
    }

    pub fn refresh(&self, cx: &mut AsyncApp) {
        let _ = self
            .view
            .update(cx, |_, cx: &mut Context<MainView>| cx.notify());
    }

    pub fn save_note(&self, cx: &mut AsyncApp) {
        let _ = self.view.update(cx, |view, cx| view.save_note(cx));
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Filters {
    pinned: bool,
    bookmarked: bool,
    item_type: Option<&'static str>,
    collection: Option<i64>,
}

enum Row {
    Heading(SharedString),
    Item(usize),
    /// Tells that older items exist beyond the loaded page.
    Limit,
}

pub struct MainView {
    state: AppState,
    events: EventSink,
    commands: Sender<Command>,
    search: Entity<InputState>,
    note: Entity<InputState>,
    list_focus: FocusHandle,
    filters: Filters,
    items: Vec<HistoryItem>,
    rows: Vec<Row>,
    list: ListState,
    counts: HistoryCounts,
    collections: Vec<Collection>,
    loaded: bool,
    selected: Option<i64>,
    /// The item being deleted and the one to select once it is gone.
    deleting: Option<(i64, Option<i64>)>,
    /// The item whose note is in the input, and the note as last saved.
    noted: Option<(i64, String)>,
    image: Option<(i64, Arc<Image>)>,
    update_busy: bool,
    // Replacing a task drops the superseded load.
    load: Task<()>,
    image_load: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl MainView {
    fn new(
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

    fn query(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_string()
    }

    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reload_after(Duration::ZERO, window, cx);
    }

    fn reload_after(&mut self, delay: Duration, window: &mut Window, cx: &mut Context<Self>) {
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

    fn show_items(&mut self, searching: bool, window: &mut Window, cx: &mut Context<Self>) {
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

    fn index_of(&self, id: Option<i64>) -> Option<usize> {
        let id = id?;
        self.items.iter().position(|item| item.id == id)
    }

    fn selected_item(&self) -> Option<&HistoryItem> {
        self.index_of(self.selected).map(|index| &self.items[index])
    }

    // ---------- Selection ----------

    fn show_selection(&mut self, id: Option<i64>, window: &mut Window, cx: &mut Context<Self>) {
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

    fn select_index(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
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

    fn move_selection(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.index_of(self.selected).unwrap_or(0);
        let last = self.items.len().saturating_sub(1);
        self.select_index(current.saturating_add_signed(delta).min(last), window, cx);
    }

    fn save_note(&mut self, cx: &mut App) {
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
    fn change(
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

    fn copy(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        jobs::edit(
            &self.state,
            &self.events,
            window,
            cx,
            move |state| paste::copy_item(state, &state.write_guard, id),
            |_, result, window, cx| {
                let message = match result {
                    Ok(()) => "복사했습니다.",
                    Err(e) => {
                        tracing::error!("Copy failed: {:?}", e);
                        "복사하지 못했습니다. 다시 시도해 주세요."
                    }
                };
                toast(message, window, cx);
            },
        );
    }

    fn copy_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.selected {
            self.copy(id, window, cx);
        }
    }

    fn delete_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(self.selected) else {
            return;
        };
        let id = self.items[index].id;
        let next = self
            .items
            .get(index + 1)
            .or(index.checked_sub(1).and_then(|i| self.items.get(i)))
            .map(|item| item.id);
        self.deleting = Some((id, next));
        jobs::edit(
            &self.state,
            &self.events,
            window,
            cx,
            move |state| state.db.soft_delete(id),
            |_, result, window, cx| {
                let message = match result {
                    Ok(()) => "휴지통으로 옮겼습니다.",
                    Err(e) => {
                        tracing::error!("Delete failed: {:?}", e);
                        "삭제하지 못했습니다."
                    }
                };
                toast(message, window, cx);
            },
        );
    }

    fn fetch_title(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let events = self.events.clone();
        jobs::run(
            &self.state,
            window,
            cx,
            move |state| services::fetch_title(state, &events, id),
            |_, result, window, cx| {
                let message = match result {
                    Ok(true) => "페이지 제목을 가져오는 중입니다.",
                    Ok(false) => "이 항목에는 주소가 없습니다.",
                    Err(e) => {
                        tracing::error!("Title fetch failed: {:?}", e);
                        "페이지 제목을 가져오지 못했습니다."
                    }
                };
                toast(message, window, cx);
            },
        );
    }

    fn open_transform(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.selected_item().filter(|item| can_transform(item)) else {
            return;
        };
        transform::open(&self.state, item, &self.events, window, cx);
    }

    // ---------- Menu actions ----------

    fn send(&self, command: Command) {
        let _ = self.commands.try_send(command);
    }

    fn add_collection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("예: 업무"));
        name.update(cx, |name, cx| name.focus(window, cx));
        let this = cx.weak_entity();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (this, input) = (this.clone(), name.clone());
            dialog
                .confirm()
                .title("새 컬렉션")
                .child(Input::new(&name))
                .ok_text("만들기")
                .cancel_text("취소")
                .on_ok(move |_, window, cx| {
                    let name = input.read(cx).value().trim().to_string();
                    if name.is_empty() {
                        return false;
                    }
                    let _ = this.update(cx, |this, cx| {
                        this.change(
                            "컬렉션을 만들지 못했습니다.",
                            move |state| {
                                state.db.add_collection(&name, "📁", "#6366f1").map(|_| ())
                            },
                            window,
                            cx,
                        );
                    });
                    true
                })
        });
    }

    fn delete_collection(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(collection) = self.collections.iter().find(|c| c.id == id) else {
            return;
        };
        let this = cx.weak_entity();
        confirm(
            format!("컬렉션 “{}” 삭제", collection.name),
            "안에 있던 항목은 기록에 그대로 남습니다.",
            "삭제",
            true,
            move |window, cx| {
                let _ = this.update(cx, |this, cx| {
                    if this.filters.collection == Some(id) {
                        this.filters.collection = None;
                    }
                    this.change(
                        "컬렉션을 삭제하지 못했습니다.",
                        move |state| state.db.delete_collection(id),
                        window,
                        cx,
                    );
                });
            },
            window,
            cx,
        );
    }

    fn export(&mut self, kind: ExportKind, window: &mut Window, cx: &mut Context<Self>) {
        let target = cx.prompt_for_new_path(&documents_dir(), Some(kind.file_name()));
        let state = self.state.clone();
        let saver = Saver::get(cx);
        cx.spawn_in(window, async move |_, cx| {
            let path = match target.await {
                Ok(Ok(Some(path))) => path,
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(e)) => {
                    tracing::error!("Save dialog failed: {:?}", e);
                    return;
                }
            };
            let result = cx
                .background_executor()
                .spawn(async move {
                    let _ = saver.flush(&state.db);
                    let text = match kind {
                        ExportKind::Json => import_export::export_to_json(&state.db),
                        ExportKind::Csv => import_export::export_to_csv(&state.db),
                        ExportKind::Markdown => import_export::export_to_markdown(&state.db),
                    }?;
                    std::fs::write(&path, text)?;
                    smartclipboard_core::errors::Result::Ok(path)
                })
                .await;
            let message = match result {
                Ok(path) => format!("내보냈습니다: {}", path.display()),
                Err(e) => {
                    tracing::error!("Export failed: {:?}", e);
                    format!("내보내지 못했습니다. {e}")
                }
            };
            let _ = cx.update(|window, cx| toast(message, window, cx));
        })
        .detach();
    }

    fn import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let source = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("JSON 또는 CSV 파일 선택".into()),
        });
        let state = self.state.clone();
        let events = self.events.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = source.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move {
                    let count = import_file(&state, path)?;
                    // The window may be closed and open again by now.
                    events(AppEvent::history_edited());
                    smartclipboard_core::errors::Result::Ok(count)
                })
                .await;
            let _ = this.update_in(cx, |_, window, cx| {
                let message = match result {
                    Ok(summary) => {
                        let mut text = format!(
                            "기록 {}개, 스니펫 {}개를 가져왔습니다.",
                            summary.history, summary.snippets
                        );
                        if summary.skipped > 0 {
                            text.push_str(&format!(" {}개는 건너뛰었습니다.", summary.skipped));
                        }
                        text
                    }
                    Err(e) => {
                        tracing::error!("Import failed: {:?}", e);
                        format!("가져오지 못했습니다. {e}")
                    }
                };
                toast(message, window, cx);
            });
        })
        .detach();
    }

    fn clear_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        confirm(
            "전체 기록 삭제",
            "고정한 항목을 제외한 모든 기록을 휴지통으로 옮깁니다.",
            "휴지통으로 이동",
            true,
            move |window, cx| {
                let _ = this.update(cx, |this, cx| {
                    jobs::edit(
                        &this.state,
                        &this.events,
                        window,
                        cx,
                        move |state| state.db.soft_delete_all(),
                        |_, result, window, cx| match result {
                            Ok(moved) => {
                                toast(format!("{moved}개를 휴지통으로 옮겼습니다."), window, cx)
                            }
                            Err(e) => {
                                tracing::error!("Clear history failed: {:?}", e);
                                toast("기록을 삭제하지 못했습니다.", window, cx);
                            }
                        },
                    );
                });
            },
            window,
            cx,
        );
    }

    fn check_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.update_busy {
            return;
        }
        self.update_busy = true;
        toast("업데이트를 확인하는 중입니다.", window, cx);
        jobs::run(
            &self.state,
            window,
            cx,
            |_| updates::check(),
            |this, result, window, cx| {
                this.update_busy = false;
                match result {
                    Ok(update) => match update.version {
                        Some(version) if update.status == "available" => {
                            let this = cx.weak_entity();
                            confirm(
                                format!("새 버전 v{version}"),
                                format!(
                                    "지금 버전은 v{}입니다. 내려받을까요?",
                                    update.current_version
                                ),
                                "내려받기",
                                false,
                                move |window, cx| {
                                    let _ = this
                                        .update(cx, |this, cx| this.download_update(window, cx));
                                },
                                window,
                                cx,
                            );
                        }
                        _ => toast(
                            format!("최신 버전입니다. (v{})", update.current_version),
                            window,
                            cx,
                        ),
                    },
                    Err(e) => {
                        tracing::error!("Update check failed: {:?}", e);
                        toast("업데이트를 확인하지 못했습니다.", window, cx);
                    }
                }
            },
        );
    }

    fn download_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.update_busy = true;
        toast("업데이트를 내려받는 중입니다.", window, cx);
        jobs::run(
            &self.state,
            window,
            cx,
            |_| updates::download(),
            |this, result, window, cx| {
                this.update_busy = false;
                match result {
                    Ok(download) => {
                        let view = cx.weak_entity();
                        confirm(
                            format!("v{} 설치 준비 완료", download.version),
                            "파일 검증을 마쳤습니다. 설치하고 다시 시작할까요?",
                            "설치",
                            false,
                            move |window, cx| {
                                let path = download.staged_path.clone();
                                let _ =
                                    view.update(cx, |this, cx| this.apply_update(path, window, cx));
                            },
                            window,
                            cx,
                        );
                    }
                    Err(e) => {
                        tracing::error!("Update download failed: {:?}", e);
                        toast("업데이트를 내려받지 못했습니다.", window, cx);
                    }
                }
            },
        );
    }

    fn open_vault(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        jobs::run(
            &self.state,
            window,
            cx,
            |state| state.db.vault_has_password(),
            |this, result, window, cx| match result {
                Ok(has_password) => vault::open(&this.state, has_password, window, cx),
                Err(e) => {
                    tracing::error!("Vault check failed: {:?}", e);
                    toast("보관함을 열지 못했습니다.", window, cx);
                }
            },
        );
    }

    /// Checks the update once more, starts the installer and quits.
    fn apply_update(&mut self, staged_path: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.update_busy {
            return;
        }
        self.update_busy = true;
        toast("업데이트를 설치하는 중입니다.", window, cx);
        let commands = self.commands.clone();
        jobs::run(
            &self.state,
            window,
            cx,
            move |_| {
                updates::apply(&staged_path)?;
                // Sent from here: the installer now waits for this process to
                // exit, even if the window was closed in the meantime.
                let _ = commands.try_send(Command::Quit);
                Ok(())
            },
            |this, result, window, cx| {
                this.update_busy = false;
                if let Err(e) = result {
                    tracing::error!("Update failed: {:?}", e);
                    toast("업데이트를 설치하지 못했습니다.", window, cx);
                }
            },
        );
    }

    // ---------- Rendering ----------

    fn render_top_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        let privacy = self.state.privacy_mode.load(Ordering::SeqCst);
        let hint = if privacy {
            "프라이버시 모드 끄기"
        } else if self.state.monitoring_paused.load(Ordering::SeqCst) {
            "수집 다시 시작"
        } else {
            "수집 일시정지"
        };
        let searching = self.search.read(cx).focus_handle(cx).is_focused(window);
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(50.))
            .pl(px(14.))
            .border_b_2()
            .border_color(palette.blue)
            .window_control_area(WindowControlArea::Drag)
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::BOLD)
                    .child("SmartClipboard"),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .h(px(32.))
                    .mx(px(14.))
                    .pl(px(10.))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(palette.border)
                    .when(searching, |field| field.focus_ring_style(window, cx))
                    .occlude()
                    .child(
                        Icon::new(IconName::Search)
                            .with_size(px(14.))
                            .text_color(palette.blue),
                    )
                    .child(
                        Input::new(&self.search)
                            .appearance(false)
                            .cleanable(true)
                            .flex_1(),
                    ),
            )
            .child(
                Button::new("capture")
                    .ghost()
                    .tooltip(hint)
                    .child(capture_label(&self.state, cx))
                    .on_click(cx.listener(move |this, _, _, _| {
                        this.send(if privacy {
                            Command::TogglePrivacy
                        } else {
                            Command::ToggleMonitoring
                        })
                    })),
            )
            .child(self.render_menu(cx))
            .child(
                div()
                    .flex()
                    .h_full()
                    .ml(px(6.))
                    .child(window_button(IconName::Minus, WindowControlArea::Min, cx))
                    .child(window_button(
                        if window.is_maximized() {
                            IconName::Copy
                        } else {
                            IconName::Square
                        },
                        WindowControlArea::Max,
                        cx,
                    ))
                    .child(window_button(IconName::X, WindowControlArea::Close, cx)),
            )
    }

    fn render_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let collection = self
            .filters
            .collection
            .and_then(|id| self.collections.iter().find(|c| c.id == id))
            .map(|c| (c.id, c.name.clone()));
        let state = self.state.clone();
        let update_busy = self.update_busy;
        Button::new("menu")
            .ghost()
            .icon(IconName::Menu)
            .tooltip("메뉴")
            .accessibility_label("메뉴")
            .dropdown_menu(move |menu, window, cx| {
                let item = |label: &str, run: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                    menu_item(label, &this, run)
                };
                let theme_state = state.clone();
                let export = this.clone();
                let menu = menu
                    .min_w(px(220.))
                    .item(
                        item("프라이버시 모드", |this, _, _| {
                            this.send(Command::TogglePrivacy)
                        })
                        .checked(state.privacy_mode.load(Ordering::SeqCst)),
                    )
                    .item(
                        item("수집 일시정지", |this, _, _| {
                            this.send(Command::ToggleMonitoring)
                        })
                        .checked(state.monitoring_paused.load(Ordering::SeqCst)),
                    )
                    .separator()
                    .item(item("새 컬렉션…", Self::add_collection));
                let menu = match collection.clone() {
                    Some((id, name)) => menu.item(menu_item(
                        &format!("컬렉션 “{name}” 삭제…"),
                        &this,
                        move |this, window, cx| this.delete_collection(id, window, cx),
                    )),
                    None => menu,
                };
                menu.separator()
                    .item(item("보안 보관함", Self::open_vault))
                    .item(item("휴지통", |this, window, cx| {
                        trash::open(&this.state, &this.events, window, cx)
                    }))
                    .item(item("전체 기록 삭제…", Self::clear_history))
                    .separator()
                    .submenu("내보내기", window, cx, move |menu, _, _| {
                        ExportKind::ALL.into_iter().fold(menu, |menu, kind| {
                            menu.item(menu_item(kind.label(), &export, move |this, window, cx| {
                                this.export(kind, window, cx)
                            }))
                        })
                    })
                    .item(item("가져오기…", Self::import))
                    .separator()
                    .submenu("화면", window, cx, move |menu, _, cx| {
                        theme_menu(menu, &theme_state, cx)
                    })
                    .item(item("업데이트 확인", Self::check_update).disabled(update_busy))
                    .separator()
                    .item(item("종료", |this, _, _| this.send(Command::Quit)))
            })
    }

    fn set_filters(
        &mut self,
        change: impl FnOnce(&mut Filters),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        change(&mut self.filters);
        self.reload(window, cx);
        cx.notify();
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        let filters = self.filters;
        let entry = |id: SharedString,
                     label: SharedString,
                     count: i64,
                     active: bool,
                     change: Box<dyn Fn(&mut Filters)>,
                     cx: &mut Context<Self>| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .gap_2()
                .h(px(30.))
                .px(px(8.))
                .rounded(px(6.))
                .border_2()
                .border_color(palette.bg.opacity(0.))
                .tab_index(0)
                .focus_visible(|entry| {
                    entry.border_color(if active { palette.text } else { palette.blue })
                })
                .map(|entry| {
                    if active {
                        entry.bg(palette.solid).text_color(palette.on_solid)
                    } else {
                        entry.hover(|entry| entry.bg(palette.border.opacity(0.6)))
                    }
                })
                .child(div().min_w_0().truncate().child(label))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .when(!active, |count| count.text_color(palette.muted))
                        .child(count.to_string()),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.set_filters(&change, window, cx)
                }))
        };
        let heading = |text: &'static str| {
            div()
                .pt(px(12.))
                .pb(px(4.))
                .px(px(10.))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(palette.muted)
                .child(text)
        };
        let mut entries: Vec<AnyElement> = vec![
            entry(
                "all".into(),
                "전체".into(),
                self.counts.total,
                filters == Filters::default(),
                Box::new(|filters| *filters = Filters::default()),
                cx,
            )
            .into_any_element(),
            entry(
                "pinned".into(),
                "고정".into(),
                self.counts.pinned,
                filters.pinned,
                Box::new(|filters| filters.pinned = !filters.pinned),
                cx,
            )
            .into_any_element(),
            entry(
                "bookmarked".into(),
                "북마크".into(),
                self.counts.bookmarked,
                filters.bookmarked,
                Box::new(|filters| filters.bookmarked = !filters.bookmarked),
                cx,
            )
            .into_any_element(),
            heading("유형").into_any_element(),
        ];
        for item_type in TYPES {
            let active = filters.item_type == Some(item_type);
            let count = self.counts.by_type.get(item_type).copied().unwrap_or(0);
            entries.push(
                entry(
                    item_type.into(),
                    format::type_label(item_type).into(),
                    count,
                    active,
                    Box::new(move |filters| filters.item_type = (!active).then_some(item_type)),
                    cx,
                )
                .into_any_element(),
            );
        }
        if !self.collections.is_empty() {
            entries.push(heading("컬렉션").into_any_element());
        }
        for collection in &self.collections {
            let id = collection.id;
            let active = filters.collection == Some(id);
            let count = self.counts.by_collection.get(&id).copied().unwrap_or(0);
            entries.push(
                entry(
                    format!("collection-{id}").into(),
                    collection.name.clone().into(),
                    count,
                    active,
                    Box::new(move |filters| filters.collection = (!active).then_some(id)),
                    cx,
                )
                .into_any_element(),
            );
        }
        div()
            .flex_none()
            .w(px(156.))
            .h_full()
            .bg(palette.panel)
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .py(px(10.))
                    .px_2()
                    .children(entries)
                    .overflow_y_scrollbar(),
            )
    }

    fn render_row(&self, row: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = Palette::get(cx);
        let note = |text: SharedString| {
            div()
                .px(px(14.))
                .text_size(px(12.))
                .text_color(palette.muted)
                .child(text)
        };
        let index = match self.rows.get(row) {
            Some(Row::Item(index)) => *index,
            Some(Row::Heading(text)) => {
                return note(text.clone())
                    .pt(px(12.))
                    .pb(px(4.))
                    .font_weight(FontWeight::BOLD)
                    .into_any_element()
            }
            Some(Row::Limit) => {
                return note(
                    format!(
                        "최근 {HISTORY_LIMIT}개까지 표시합니다. 더 오래된 항목은 검색해 주세요."
                    )
                    .into(),
                )
                .py(px(12.))
                .into_any_element()
            }
            None => return div().into_any_element(),
        };
        let item = &self.items[index];
        let id = item.id;
        let selected = self.selected == Some(id);
        let focused = selected && self.list_focus_visible(window);
        div()
            .px(px(6.))
            .child(
                div()
                    .id(("item", id as u64))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(40.))
                    .px(px(6.))
                    .rounded(px(6.))
                    .border_2()
                    .border_color(palette.bg.opacity(0.))
                    .when(focused, |row| row.border_color(palette.blue))
                    .map(|row| {
                        if selected {
                            row.bg(palette.panel)
                        } else {
                            row.hover(|row| row.bg(palette.panel.opacity(0.5)))
                        }
                    })
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        this.list_focus.focus(window, cx);
                        this.show_selection(Some(id), window, cx);
                        if event.click_count() == 2 {
                            this.copy(id, window, cx);
                        }
                    }))
                    .child(sticker(&item.r#type, selected, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(format::summarize(item)),
                    )
                    .when(item.bookmark, |row| {
                        row.child(
                            Icon::new(IconName::Bookmark)
                                .with_size(px(12.))
                                .text_color(palette.blue),
                        )
                    })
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
            .into_any_element()
    }

    fn render_list(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        // The selected row shows the focus; the list itself only without one.
        let focused = self.selected.is_none() && self.list_focus_visible(window);
        div()
            .id("history")
            .key_context("History")
            .track_focus(&self.list_focus)
            .on_action(
                cx.listener(|this, _: &SelectNext, window, cx| this.move_selection(1, window, cx)),
            )
            .on_action(cx.listener(|this, _: &SelectPrevious, window, cx| {
                this.move_selection(-1, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &CopySelected, window, cx| this.copy_selected(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &DeleteSelected, window, cx| {
                    this.delete_selected(window, cx)
                }),
            )
            .flex_none()
            .w(px(380.))
            .h_full()
            .border_r_1()
            .border_color(palette.border)
            .when(focused, |list| list.border_color(palette.blue))
            .map(|container| {
                if self.items.is_empty() {
                    container.child(self.render_empty(cx))
                } else {
                    container
                        .child(
                            list(
                                self.list.clone(),
                                cx.processor(|this, row, window, cx| {
                                    this.render_row(row, window, cx)
                                }),
                            )
                            .size_full(),
                        )
                        .vertical_scrollbar(&self.list)
                }
            })
    }

    fn list_focus_visible(&self, window: &Window) -> bool {
        self.list_focus.is_focused(window) && window.last_input_was_keyboard()
    }

    fn render_empty(&self, cx: &App) -> impl IntoElement {
        let (title, detail) = if !self.loaded {
            ("", "")
        } else if self.filters != Filters::default() || !self.query(cx).is_empty() {
            (
                "찾는 항목이 없습니다.",
                "검색어를 줄이거나 왼쪽에서 전체를 눌러 보세요.",
            )
        } else {
            (
                "아직 복사한 내용이 없습니다.",
                "무엇이든 복사하면 이름표를 달고 여기에 쌓입니다. Alt+V로 바로 꺼내 붙여넣을 수 있습니다.",
            )
        };
        div()
            .p(px(24.))
            .flex()
            .flex_col()
            .gap_1()
            .child(div().font_weight(FontWeight::BOLD).child(title))
            .child(div().text_color(Palette::get(cx).muted).child(detail))
    }
}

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

fn can_transform(item: &HistoryItem) -> bool {
    !matches!(item.r#type.as_str(), "IMAGE" | "FILE")
}

/// Pinned items first, then one group per day. Search results keep their
/// relevance order, so they are not grouped.
fn build_rows(items: &[HistoryItem], searching: bool) -> Vec<Row> {
    let mut rows = Vec::with_capacity(items.len() + 4);
    if searching && !items.is_empty() {
        rows.push(Row::Heading(format!("검색 결과 {}개", items.len()).into()));
    }
    let today = chrono::Local::now().date_naive();
    let mut group = None;
    for (index, item) in items.iter().enumerate() {
        if !searching {
            let heading = if item.pinned {
                "고정"
            } else {
                match format::day(&item.timestamp, today) {
                    Day::Today => "오늘",
                    Day::Yesterday => "어제",
                    Day::Earlier => "이전",
                }
            };
            if group != Some(heading) {
                rows.push(Row::Heading(heading.into()));
                group = Some(heading);
            }
        }
        rows.push(Row::Item(index));
    }
    if items.len() >= HISTORY_LIMIT {
        rows.push(Row::Limit);
    }
    rows
}

fn menu_item(
    label: &str,
    view: &WeakEntity<MainView>,
    run: impl Fn(&mut MainView, &mut Window, &mut Context<MainView>) + 'static,
) -> PopupMenuItem {
    let view = view.clone();
    PopupMenuItem::new(label.to_string()).on_click(move |_, window, cx| {
        let _ = view.update(cx, |view, cx| run(view, window, cx));
    })
}

fn theme_menu(menu: PopupMenu, state: &AppState, cx: &App) -> PopupMenu {
    let current = Preference::get(cx);
    Preference::ALL.into_iter().fold(menu, |menu, preference| {
        let state = state.clone();
        menu.item(
            PopupMenuItem::new(preference.label())
                .checked(preference == current)
                .on_click(move |_, _, cx| theme::set(preference, &state, cx)),
        )
    })
}

#[derive(Clone, Copy)]
enum ExportKind {
    Json,
    Csv,
    Markdown,
}

impl ExportKind {
    const ALL: [Self; 3] = [Self::Json, Self::Csv, Self::Markdown];

    fn label(self) -> &'static str {
        match self {
            Self::Json => "JSON (다시 가져오기용)",
            Self::Csv => "CSV",
            Self::Markdown => "Markdown",
        }
    }

    fn file_name(self) -> &'static str {
        match self {
            Self::Json => "smartclipboard.json",
            Self::Csv => "smartclipboard.csv",
            Self::Markdown => "smartclipboard.md",
        }
    }
}

fn documents_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_default();
    let documents = home.join("Documents");
    if documents.is_dir() {
        documents
    } else {
        home
    }
}

#[derive(Debug)]
struct ImportSummary {
    history: usize,
    snippets: usize,
    skipped: usize,
}

fn import_file(
    state: &AppState,
    path: PathBuf,
) -> smartclipboard_core::errors::Result<ImportSummary> {
    // Reject an oversized file before reading it: the core length check
    // would only fire after the whole file is already in memory.
    let len = std::fs::metadata(&path)
        .map(|m| m.len() as usize)
        .unwrap_or(usize::MAX);
    import_export::check_import_size(len)?;
    let text = std::fs::read_to_string(&path)?;
    let text = text.trim_start_matches('\u{feff}');
    let is_csv = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("csv"));
    let (history, snippets, skipped) = if is_csv {
        import_export::import_from_csv(text, &state.db)
    } else {
        import_export::import_from_json(text, &state.db)
    }?;
    Ok(ImportSummary {
        history,
        snippets,
        skipped,
    })
}

#[cfg(test)]
mod import_file_tests {
    use super::*;

    #[test]
    fn oversized_import_file_is_rejected_before_reading() {
        let probe_dir =
            std::env::temp_dir().join(format!("sc-import-probe-{}", std::process::id()));
        std::fs::create_dir_all(&probe_dir).expect("probe dir");
        let path = probe_dir.join("huge.json");
        let big = vec![b'x'; import_export::MAX_IMPORT_BYTES + 1];
        std::fs::write(&path, &big).expect("probe file");
        drop(big);
        let state = AppState::new(
            smartclipboard_core::database::Database::open_read_write(probe_dir.join("probe.db"))
                .expect("probe db"),
        );
        let err = import_file(&state, path).expect_err("oversized file must be rejected");
        assert!(
            err.to_string().contains("too large"),
            "unexpected error: {err}"
        );
        std::fs::remove_dir_all(&probe_dir).ok();
    }
}
