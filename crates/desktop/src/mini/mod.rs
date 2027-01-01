//! The Alt+V window: search the history and paste into the previous app.
//!
//! Split by responsibility (SOLID/SRP): `window` owns the reusable popup,
//! `state` owns search + paste flow, `render` owns the layout. Shared
//! imports are re-exported here so every part stays in one import scope
//! (`use super::*`).

pub(in crate::mini) use std::time::Duration;

pub(in crate::mini) use gpui_kit::assets::IconName;
pub(in crate::mini) use gpui_kit::component::input::{
    Enter, Escape, Input, InputEvent, InputState, MoveDown, MoveUp,
};
pub(in crate::mini) use gpui_kit::component::{Icon, Sizable as _};
pub(in crate::mini) use gpui_kit::{
    div, prelude::*, px, size, uniform_list, AnyWindowHandle, AsyncApp, Bounds, ClickEvent,
    Context, Entity, Pixels, Result, ScrollStrategy, SharedString, Size, Subscription, Task,
    UniformListScrollHandle, Window, WindowBounds, WindowKind, WindowOptions,
};
pub(in crate::mini) use smartclipboard_core::app_state::AppState;
pub(in crate::mini) use smartclipboard_core::database::{HistoryItem, SearchFilter};
pub(in crate::mini) use smartclipboard_core::paste;

pub(in crate::mini) use crate::format;
pub(in crate::mini) use crate::theme::{self, Palette};
pub(in crate::mini) use crate::widgets::{capture_label, capture_status, sticker};
pub(in crate::mini) use crate::win32::NativeWindow;

pub(in crate::mini) use state::MiniView;
pub use window::MiniWindow;

mod render;
mod state;
mod window;

pub(in crate::mini) const ROW_LIMIT: usize = 30;
pub(in crate::mini) const WINDOW_SIZE: Size<Pixels> = size(px(420.), px(520.));
/// Time for the previous app to regain focus before Ctrl+V.
pub(in crate::mini) const REFOCUS_DELAY: Duration = Duration::from_millis(120);

/// Showing, hiding and focusing windows sends messages that GPUI handles
/// synchronously, and it drops them while the app is being updated. So these
/// calls run on the UI thread after the current update, in order.
pub(in crate::mini) fn native_call(cx: &mut Context<MiniView>, call: impl FnOnce() + 'static) {
    cx.spawn(async move |_, _| call()).detach();
}
