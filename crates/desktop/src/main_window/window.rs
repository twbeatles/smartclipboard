//! Window handle (Single Responsibility: open/activate/reload bridge).
//!
//! Closing the window frees it; showing it again opens a new one.

use super::*;

/// Closing the window frees it; showing it again opens a new one.
pub struct MainWindow {
    window: AnyWindowHandle,
    view: WeakEntity<MainView>,
}

impl MainWindow {
    pub async fn open(
        state: AppState,
        events: EventSink,
        commands: Sender<Command>,
        cx: &mut AsyncApp,
    ) -> Result<Self> {
        let opening = cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1000.), px(660.)),
                    cx,
                ))),
                window_min_size: Some(size(px(820.), px(480.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("SmartClipboard Pro".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| MainView::new(state, events, commands, window, cx))
            })
        });
        let (window, view) = opening.await?;
        Ok(Self {
            window,
            view: view.downgrade(),
        })
    }

    /// Returns `false` when the window has been closed.
    pub fn activate(&self, cx: &mut AsyncApp) -> bool {
        match self
            .window
            .update(cx, |_, window, _| NativeWindow::of(window))
        {
            Ok(Some(native)) => {
                native.bring_to_front();
                true
            }
            _ => false,
        }
    }

    pub fn is_open(&self, cx: &mut AsyncApp) -> bool {
        self.window.update(cx, |_, _, _| ()).is_ok()
    }

    pub fn notify(&self, message: impl Into<SharedString>, cx: &mut AsyncApp) {
        let message = message.into();
        let _ = self.window.update(cx, |_, window, cx| {
            toast(message, window, cx);
        });
    }

    pub fn reload(&self, cx: &mut AsyncApp) {
        let _ = self.window.update(cx, |_, window, cx| {
            self.view.update(cx, |view, cx| view.reload(window, cx))
        });
    }

    pub fn refresh(&self, cx: &mut AsyncApp) {
        let _ = self
            .view
            .update(cx, |_, cx: &mut Context<MainView>| cx.notify());
    }

    pub fn save_note(&self, cx: &mut AsyncApp) {
        let _ = self.view.update(cx, |view, cx| view.save_note(cx));
    }
}
