//! The secure vault. It is unlocked only while its dialog is open.
//!
//! Split by responsibility (SOLID/SRP): `state` owns the dialog view
//! model, `auth` owns unlock/relock/password, `items` owns secret rows,
//! `render` owns the panes. Shared imports are re-exported here so every
//! part stays in one import scope (`use super::*`).

pub(in crate::vault) use std::time::Duration;

pub(in crate::vault) use gpui_kit::component::button::{Button, ButtonVariants as _};
pub(in crate::vault) use gpui_kit::component::input::{Input, InputEvent, InputState};
pub(in crate::vault) use gpui_kit::component::scroll::ScrollableElement as _;
pub(in crate::vault) use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _};
pub(in crate::vault) use gpui_kit::{
    div, prelude::*, px, App, Context, Entity, SharedString, Subscription, Window,
};
pub(in crate::vault) use smartclipboard_core::app_state::AppState;
pub(in crate::vault) use smartclipboard_core::services;
pub(in crate::vault) use smartclipboard_core::vault::VaultItem;

pub(in crate::vault) use crate::jobs;
pub(in crate::vault) use crate::theme::Palette;
pub(in crate::vault) use crate::widgets::{confirm, toast};

pub(in crate::vault) use state::{VaultView, MIN_PASSWORD_CHARS};

mod auth;
mod items;
mod render;
mod state;

/// `has_password`: whether the vault exists; otherwise the dialog creates it.
pub fn open(state: &AppState, has_password: bool, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| VaultView::new(state.clone(), has_password, window, cx));
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title("보안 보관함")
            .w(px(480.))
            // Enter belongs to the input fields; it must not close the dialog.
            .on_ok(|_, _, _| false)
            .child(view.clone())
    });
}
