//! Deleted clips: restore them or remove them for good.
//!
//! Split by responsibility (SOLID/SRP): `state` owns the view model,
//! `actions` owns restore/delete flows, `render` owns the layout.
//! Shared imports are re-exported here so every part stays in one
//! import scope (`use super::*`).

pub(in crate::trash) use gpui_kit::component::button::{Button, ButtonVariants as _};
pub(in crate::trash) use gpui_kit::component::scroll::ScrollableElement as _;
pub(in crate::trash) use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _};
pub(in crate::trash) use gpui_kit::{div, prelude::*, px, App, ClickEvent, Context, Window};
pub(in crate::trash) use smartclipboard_core::app_state::AppState;
pub(in crate::trash) use smartclipboard_core::database::TrashItem;
pub(in crate::trash) use smartclipboard_core::events::EventSink;

pub(in crate::trash) use crate::format;
pub(in crate::trash) use crate::jobs;
pub(in crate::trash) use crate::theme::Palette;
pub(in crate::trash) use crate::widgets::{confirm, sticker, toast};

pub(in crate::trash) use state::TrashView;

mod actions;
mod render;
mod state;

pub fn open(state: &AppState, events: &EventSink, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let view = TrashView {
            state: state.clone(),
            events: events.clone(),
            items: None,
            selected: std::collections::HashSet::new(),
        };
        view.load(window, cx);
        view
    });
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title("휴지통")
            .w(px(560.))
            .on_ok(|_, _, _| false)
            .child(view.clone())
    });
}
