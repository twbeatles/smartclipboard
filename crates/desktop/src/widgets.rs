//! Pieces shared by the main and the mini window.

use std::rc::Rc;
use std::sync::atomic::Ordering;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{Icon, Sizable as _, WindowExt as _};
use gpui_kit::{
    div, prelude::*, px, App, Div, FontWeight, SharedString, Window, WindowControlArea,
};
use smartclipboard_core::app_state::AppState;

use crate::format;
use crate::theme::Palette;

/// The type label in front of every clip. It turns red on the selected one.
pub fn sticker(item_type: &str, selected: bool, cx: &App) -> Div {
    let palette = Palette::get(cx);
    let (border, text) = if selected {
        (palette.red, palette.red_text)
    } else {
        (palette.blue, palette.blue)
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(50.))
        .h(px(22.))
        .rounded(px(5.))
        .border(px(1.5))
        .border_color(border)
        .bg(palette.bg)
        .text_color(text)
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .child(format::type_label(item_type))
}

/// Whether clips are being recorded, and what to call that.
pub fn capture_status(state: &AppState) -> (&'static str, bool) {
    if state.privacy_mode.load(Ordering::SeqCst) {
        ("프라이버시 모드", false)
    } else if state.monitoring_paused.load(Ordering::SeqCst) {
        ("일시정지", false)
    } else {
        ("수집 중", true)
    }
}

/// The capture status as a dot, hollow while nothing is recorded, and a label.
pub fn capture_label(state: &AppState, cx: &App) -> Div {
    let palette = Palette::get(cx);
    let (label, capturing) = capture_status(state);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .child(
            div()
                .size(px(8.))
                .rounded_full()
                .border(px(1.5))
                .border_color(palette.blue)
                .when(capturing, |dot| dot.bg(palette.blue)),
        )
        .child(label)
}

/// A caption button. Windows itself handles the click on these areas.
pub fn window_button(icon: IconName, area: WindowControlArea, cx: &App) -> impl IntoElement {
    let palette = Palette::get(cx);
    let closes = matches!(area, WindowControlArea::Close);
    let id = match area {
        WindowControlArea::Min => "minimize",
        WindowControlArea::Max => "maximize",
        _ => "close",
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .w(px(44.))
        .h_full()
        .occlude()
        .window_control_area(area)
        .hover(|button| {
            if closes {
                button.bg(palette.red_solid).text_color(palette.on_solid)
            } else {
                button.bg(palette.panel)
            }
        })
        .child(Icon::new(icon).with_size(px(14.)))
}

/// Shows a short message; a newer one takes its place.
pub fn toast(message: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    struct Toast;
    window.push_notification(Notification::new().id::<Toast>().message(message), cx);
}

/// Asks before running `on_ok`.
pub fn confirm(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    ok: &'static str,
    destructive: bool,
    on_ok: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let (title, description, on_ok) = (title.into(), description.into(), Rc::new(on_ok));
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let on_ok = on_ok.clone();
        dialog
            .confirm()
            .title(title.clone())
            .description(description.clone())
            .ok_text(ok)
            .cancel_text("취소")
            .ok_variant(if destructive {
                ButtonVariant::Danger
            } else {
                ButtonVariant::Primary
            })
            .on_ok(move |_, window, cx| {
                on_ok(window, cx);
                true
            })
    });
}
