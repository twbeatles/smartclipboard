//! Command dispatch (Single Responsibility: what each Command does).

use super::*;

pub(in crate::shell) struct Shell {
    pub(in crate::shell) state: AppState,
    pub(in crate::shell) events: EventSink,
    pub(in crate::shell) commands: Sender<Command>,
    pub(in crate::shell) main: Option<MainWindow>,
    pub(in crate::shell) mini: MiniWindow,
    /// Notices that arrived while the main window was closed.
    pub(in crate::shell) notices: Vec<String>,
    // Dropping these removes the tray icon and the shortcuts.
    pub(in crate::shell) tray: Option<Tray>,
    pub(in crate::shell) _hotkeys: Option<GlobalHotKeyManager>,
}

impl Shell {
    pub(in crate::shell) async fn show_main(&mut self, cx: &mut AsyncApp) {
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

    pub(in crate::shell) fn capture_changed(&self, cx: &mut AsyncApp) {
        if let Some(tray) = &self.tray {
            tray.sync(&self.state);
        }
        if let Some(main) = &self.main {
            main.refresh(cx);
        }
    }

    pub(in crate::shell) fn save_flag(&self, setting: &'static str, on: bool, cx: &mut AsyncApp) {
        let value = if on { "1" } else { "0" }.to_string();
        cx.update(|cx| Saver::get(cx).save(&self.state, Key::Setting(setting), value, cx));
    }

    pub(in crate::shell) fn notify(&mut self, notice: String, cx: &mut AsyncApp) {
        match &self.main {
            Some(main) if main.is_open(cx) => main.notify(notice, cx),
            _ => self.notices.push(notice),
        }
    }

    pub(in crate::shell) async fn handle(&mut self, command: Command, cx: &mut AsyncApp) {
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
