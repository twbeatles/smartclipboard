//! Tray icon (Single Responsibility: menu + capture state sync).

use super::*;

pub(in crate::shell) struct Tray {
    _icon: TrayIcon,
    privacy: CheckMenuItem,
    pause: CheckMenuItem,
}

impl Tray {
    pub(in crate::shell) fn new(
        state: &AppState,
        commands: Sender<Command>,
    ) -> Result<Self, Box<dyn Error>> {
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

    pub(in crate::shell) fn sync(&self, state: &AppState) {
        self.privacy
            .set_checked(state.privacy_mode.load(Ordering::SeqCst));
        self.pause
            .set_checked(state.monitoring_paused.load(Ordering::SeqCst));
    }
}
