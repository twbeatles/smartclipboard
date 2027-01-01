//! Process-level wiring: global shortcuts, tray icon, clipboard capture and
//! the windows they control.
//!
//! Split by responsibility (SOLID/SRP): `state` dispatches commands,
//! `hotkeys` owns global shortcuts, `tray` owns the tray icon, and this
//! module owns startup. Shared imports are re-exported here so every part
//! stays in one import scope (`use super::*`).

pub(in crate::shell) use std::error::Error;
pub(in crate::shell) use std::sync::atomic::Ordering;
pub(in crate::shell) use std::sync::Arc;

pub(in crate::shell) use async_channel::{Receiver, Sender};
pub(in crate::shell) use global_hotkey::hotkey::HotKey;
pub(in crate::shell) use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
pub(in crate::shell) use gpui_kit::{App, AsyncApp};
pub(in crate::shell) use smartclipboard_core::app_state::AppState;
pub(in crate::shell) use smartclipboard_core::events::{AppEvent, EventSink};
pub(in crate::shell) use smartclipboard_core::updater::flow as updates;
pub(in crate::shell) use smartclipboard_core::{paste, services};
pub(in crate::shell) use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem};
pub(in crate::shell) use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};

pub(in crate::shell) use crate::main_window::MainWindow;
pub(in crate::shell) use crate::mini::MiniWindow;
pub(in crate::shell) use crate::saver::{Key, Saver};

pub(in crate::shell) use hotkeys::register_hotkeys;
pub(in crate::shell) use state::Shell;
pub(in crate::shell) use tray::Tray;

mod hotkeys;
mod state;
mod tray;

/// Everything that reaches the UI thread from hotkeys, the tray, other
/// processes and background work.
pub enum Command {
    ShowWindow,
    ToggleMini,
    PasteLast,
    TogglePrivacy,
    ToggleMonitoring,
    Quit,
    Event(AppEvent),
    /// Something the user should know, shown in the main window.
    Notice(String),
}

pub fn start(state: AppState, commands: Sender<Command>, inbox: Receiver<Command>, cx: &mut App) {
    cx.set_global(Saver::new(commands.clone()));
    let events: EventSink = {
        let commands = commands.clone();
        Arc::new(move |event| {
            let _ = commands.try_send(Command::Event(event));
        })
    };
    if state.db_readonly {
        let _ = commands.try_send(Command::Notice(
            "데이터베이스를 읽기 전용으로 열었습니다. 저장이 되지 않으니 앱을 다시 시작해 주세요."
                .into(),
        ));
    } else {
        services::start_capture(&state, events.clone());
    }

    let hotkeys = register_hotkeys(commands.clone())
        .inspect_err(|e| tracing::error!("Global shortcuts unavailable: {}", e))
        .ok();
    let tray = Tray::new(&state, commands.clone())
        .inspect_err(|e| tracing::error!("Tray icon unavailable: {}", e))
        .ok();

    if let Some(notice) = update_notice() {
        let _ = commands.try_send(Command::Notice(notice));
    }

    cx.spawn(async move |cx| {
        let mini = match MiniWindow::open(state.clone(), cx).await {
            Ok(mini) => mini,
            Err(e) => {
                tracing::error!("Failed to open the mini window: {:?}", e);
                cx.update(|cx| cx.quit());
                return;
            }
        };
        let mut shell = Shell {
            state,
            events,
            commands,
            main: None,
            mini,
            notices: Vec::new(),
            tray,
            _hotkeys: hotkeys,
        };
        while let Ok(command) = inbox.recv().await {
            shell.handle(command, cx).await;
        }
    })
    .detach();
}

/// What the update helper did since the last start, if anything.
fn update_notice() -> Option<String> {
    let result = updates::pending_result();
    if result.is_err() {
        tracing::warn!("Failed to read the update result: {:?}", result);
        // Surface once: move the unreadable file aside so later boots
        // stay silent while the evidence is preserved.
        if let Err(e) = updates::quarantine_pending_result() {
            tracing::warn!("Failed to quarantine the update result: {:?}", e);
        }
    }
    // The helper does not know the version; the updated app is this one.
    updates::update_notice_for(&result, env!("CARGO_PKG_VERSION"))
}
