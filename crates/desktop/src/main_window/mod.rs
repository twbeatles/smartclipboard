//! The main window: search, filters, the history list and the preview.
//!
//! Split by responsibility (SOLID/SRP): `state` owns the view model,
//! loading and selection; `window` owns the window handle; `actions`
//! owns what clicks do; `topbar`/`sidebar`/`list`/`preview` own each
//! pane; `render` owns the root layout. Shared imports are re-exported
//! here so every pane stays in one import scope (`use super::*`).

pub(super) use std::path::PathBuf;
pub(super) use std::sync::atomic::Ordering;
pub(super) use std::sync::Arc;
pub(super) use std::time::Duration;

pub(super) use async_channel::Sender;
pub(super) use gpui_kit::assets::IconName;
pub(super) use gpui_kit::component::button::{Button, ButtonVariants as _};
pub(super) use gpui_kit::component::input::{
    Enter, Escape, Input, InputEvent, InputState, MoveDown, MoveUp,
};
pub(super) use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
pub(super) use gpui_kit::component::scroll::ScrollableElement as _;
pub(super) use gpui_kit::component::{Icon, Sizable as _, ThemeStyled as _, WindowExt as _};
pub(super) use gpui_kit::{
    actions, div, list, prelude::*, px, size, AnyElement, AnyWindowHandle, App, AsyncApp, Bounds,
    ClickEvent, Context, Entity, FocusHandle, Focusable as _, FontWeight, Image, KeyBinding,
    ListAlignment, ListState, PathPromptOptions, Result, SharedString, Subscription, Task,
    TitlebarOptions, WeakEntity, Window, WindowBounds, WindowControlArea, WindowOptions,
};
pub(super) use smartclipboard_core::app_state::AppState;
pub(super) use smartclipboard_core::database::{
    Collection, HistoryCounts, HistoryItem, SearchFilter,
};
pub(super) use smartclipboard_core::events::{AppEvent, EventSink};
pub(super) use smartclipboard_core::updater::flow as updates;
pub(super) use smartclipboard_core::{import_export, paste, services};

pub(super) use crate::format::{self, Day};
pub(super) use crate::saver::{Key, Saver};
pub(super) use crate::shell::Command;
pub(super) use crate::theme::{self, Palette, Preference};
pub(super) use crate::widgets::{capture_label, confirm, sticker, toast, window_button};
pub(super) use crate::win32::NativeWindow;
pub(super) use crate::{jobs, transform, trash, vault};

pub(in crate::main_window) use actions::ExportKind;
pub(in crate::main_window) use list::{build_rows, can_transform};
pub(in crate::main_window) use state::{Filters, MainView, Row, HISTORY_LIMIT, TYPES};
pub(in crate::main_window) use topbar::menu_item;

pub use window::MainWindow;

mod actions;
mod list;
mod preview;
mod render;
mod sidebar;
mod state;
mod topbar;
mod window;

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
