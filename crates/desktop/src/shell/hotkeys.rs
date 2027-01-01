//! Global shortcuts (Single Responsibility: Alt+V / Ctrl+Shift+Z).

use super::*;

pub(in crate::shell) const MINI_SHORTCUT: &str = "Alt+V";
pub(in crate::shell) const PASTE_LAST_SHORTCUT: &str = "Ctrl+Shift+Z";

pub(in crate::shell) fn register_hotkeys(
    commands: Sender<Command>,
) -> global_hotkey::Result<GlobalHotKeyManager> {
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
