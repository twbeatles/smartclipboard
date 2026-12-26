//! Process-level wiring: global shortcuts, tray icon, clipboard capture and
//! the windows they control.

use std::error::Error;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use async_channel::{Receiver, Sender};
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui_kit::{App, AsyncApp};
use smartclipboard_core::app_state::AppState;
use smartclipboard_core::events::{AppEvent, EventSink};
use smartclipboard_core::updater::flow as updates;
use smartclipboard_core::{paste, services};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::main_window::MainWindow;
use crate::mini::MiniWindow;
use crate::saver::{Key, Saver};

const MINI_SHORTCUT: &str = "Alt+V";
const PASTE_LAST_SHORTCUT: &str = "Ctrl+Shift+Z";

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

struct Shell {
    state: AppState,
    events: EventSink,
    commands: Sender<Command>,
    main: Option<MainWindow>,
    mini: MiniWindow,
    /// Notices that arrived while the main window was closed.
    notices: Vec<String>,
    // Dropping these removes the tray icon and the shortcuts.
    tray: Option<Tray>,
    _hotkeys: Option<GlobalHotKeyManager>,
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

impl Shell {
    async fn show_main(&mut self, cx: &mut AsyncApp) {
        let open = self.main.as_ref().is_some_and(|main| main.activate(cx));
        if !open {
            let opening = MainWindow::open(
                self.state.clone(),
                self.events.clone(),
                self.commands.clone(),
                cx,
            );
            match opening.await {
                Ok(main) => {
                    main.activate(cx);
                    self.main = Some(main);
                }
                Err(e) => {
                    tracing::error!("Failed to open the main window: {:?}", e);
                    return;
                }
            }
        }
        if let Some(main) = &self.main {
            for notice in self.notices.drain(..) {
                main.notify(notice, cx);
            }
        }
    }

    fn capture_changed(&self, cx: &mut AsyncApp) {
        if let Some(tray) = &self.tray {
            tray.sync(&self.state);
        }
        if let Some(main) = &self.main {
            main.refresh(cx);
        }
    }

    fn save_flag(&self, setting: &'static str, on: bool, cx: &mut AsyncApp) {
        let value = if on { "1" } else { "0" }.to_string();
        cx.update(|cx| Saver::get(cx).save(&self.state, Key::Setting(setting), value, cx));
    }

    fn notify(&mut self, notice: String, cx: &mut AsyncApp) {
        match &self.main {
            Some(main) if main.is_open(cx) => main.notify(notice, cx),
            _ => self.notices.push(notice),
        }
    }

    async fn handle(&mut self, command: Command, cx: &mut AsyncApp) {
        match command {
            Command::ShowWindow => self.show_main(cx).await,
            Command::ToggleMini => self.mini.toggle(cx),
            Command::PasteLast => {
                let state = self.state.clone();
                let commands = self.commands.clone();
                cx.background_executor()
                    .spawn(async move {
                        if let Err(e) = paste::paste_last(&state, &state.write_guard) {
                            tracing::warn!("Global-shortcut paste-last failed: {:?}", e);
                            let _ = commands.try_send(Command::Notice(
                                paste::paste_last_failure_notice(&e).to_string(),
                            ));
                        }
                    })
                    .detach();
            }
            Command::TogglePrivacy => {
                let enabled = !self.state.privacy_mode.load(Ordering::SeqCst);
                services::set_privacy(&self.state, &self.events, enabled);
                self.save_flag(services::PRIVACY_SETTING, enabled, cx);
            }
            Command::ToggleMonitoring => {
                let enabled = self.state.monitoring_paused.load(Ordering::SeqCst);
                services::set_monitoring(&self.state, &self.events, enabled);
                self.save_flag(services::PAUSED_SETTING, !enabled, cx);
            }
            Command::Quit => {
                if let Some(main) = &self.main {
                    main.save_note(cx);
                }
                let saver = cx.update(|cx| Saver::get(cx));
                let db = self.state.db.clone();
                // Quit only after the last note is written; a failure is logged.
                let _ = cx
                    .background_executor()
                    .spawn(async move { saver.flush(&db) })
                    .await;
                // Never leave a revealed secret on the clipboard.
                services::clear_armed_clipboard(&self.state);
                self.state.vault.lock();
                cx.update(|cx| cx.quit())
            }
            Command::Notice(notice) => self.notify(notice, cx),
            Command::Event(event) => {
                if let AppEvent::PrivacyChanged(_) | AppEvent::MonitoringChanged(_) = event {
                    return self.capture_changed(cx);
                }
                if let AppEvent::CaptureSkipped { reason } = event {
                    return self.notify(reason, cx);
                }
                if let AppEvent::TitleFetched {
                    title: None,
                    message,
                    ..
                } = event
                {
                    return self.notify(message, cx);
                }
                self.mini.reload_if_visible(cx);
                if let Some(main) = &self.main {
                    main.reload(cx);
                }
            }
        }
    }
}

fn register_hotkeys(commands: Sender<Command>) -> global_hotkey::Result<GlobalHotKeyManager> {
    let manager = GlobalHotKeyManager::new()?;
    let mini: HotKey = MINI_SHORTCUT.parse().expect("valid shortcut");
    let paste: HotKey = PASTE_LAST_SHORTCUT.parse().expect("valid shortcut");
    for (hotkey, label) in [(mini, MINI_SHORTCUT), (paste, PASTE_LAST_SHORTCUT)] {
        if let Err(e) = manager.register(hotkey) {
            tracing::error!("Global shortcut {} registration failed: {}", label, e);
            let _ = commands.try_send(Command::Notice(format!(
                "{label} 단축키를 등록하지 못했습니다. 다른 프로그램이 쓰고 있는지 확인해 주세요."
            )));
        }
    }
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state != HotKeyState::Pressed {
            return;
        }
        let command = if event.id == mini.id() {
            Command::ToggleMini
        } else {
            Command::PasteLast
        };
        let _ = commands.try_send(command);
    }));
    Ok(manager)
}

struct Tray {
    _icon: TrayIcon,
    privacy: CheckMenuItem,
    pause: CheckMenuItem,
}

impl Tray {
    fn new(state: &AppState, commands: Sender<Command>) -> Result<Self, Box<dyn Error>> {
        let privacy = CheckMenuItem::with_id("privacy", "프라이버시 모드", true, false, None);
        let pause = CheckMenuItem::with_id("pause", "수집 일시정지", true, false, None);
        let menu = Menu::new();
        menu.append(&MenuItem::with_id(
            "show",
            "SmartClipboard 열기",
            true,
            None,
        ))?;
        menu.append(&privacy)?;
        menu.append(&pause)?;
        menu.append(&MenuItem::with_id("quit", "종료", true, None))?;
        let icon = TrayIconBuilder::new()
            .with_tooltip("SmartClipboard Pro")
            .with_icon(Icon::from_resource(1, None)?)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;

        let clicks = commands.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = clicks.try_send(Command::ShowWindow);
            }
        }));
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let command = match event.id().as_ref() {
                "show" => Command::ShowWindow,
                "privacy" => Command::TogglePrivacy,
                "pause" => Command::ToggleMonitoring,
                "quit" => Command::Quit,
                _ => return,
            };
            let _ = commands.try_send(command);
        })));
        let tray = Self {
            _icon: icon,
            privacy,
            pause,
        };
        tray.sync(state);
        Ok(tray)
    }

    fn sync(&self, state: &AppState) {
        self.privacy
            .set_checked(state.privacy_mode.load(Ordering::SeqCst));
        self.pause
            .set_checked(state.monitoring_paused.load(Ordering::SeqCst));
    }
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
