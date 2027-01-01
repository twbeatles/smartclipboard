//! Reusable popup window (Single Responsibility: open/toggle/bridge).

use super::*;

/// Owns the reusable, initially hidden window.
pub struct MiniWindow {
    window: AnyWindowHandle,
    view: Entity<MiniView>,
}

impl MiniWindow {
    pub async fn open(state: AppState, cx: &mut AsyncApp) -> Result<Self> {
        let opening = cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    WINDOW_SIZE,
                    cx,
                ))),
                titlebar: None,
                focus: false,
                show: false,
                kind: WindowKind::PopUp,
                is_resizable: false,
                is_minimizable: false,
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| MiniView::new(state, window, cx))
            })
        });
        let (window, view) = opening.await?;
        Ok(Self { window, view })
    }

    pub fn toggle(&self, cx: &mut AsyncApp) {
        self.update(cx, |view, window, cx| {
            if view.visible {
                view.hide(cx);
            } else {
                view.show(window, cx);
            }
        });
    }

    pub fn reload_if_visible(&self, cx: &mut AsyncApp) {
        self.update(cx, |view, _, cx| {
            if view.visible {
                view.reload(cx);
            }
        });
    }

    fn update(
        &self,
        cx: &mut AsyncApp,
        f: impl FnOnce(&mut MiniView, &mut Window, &mut Context<MiniView>),
    ) {
        let result = self.window.update(cx, |_, window, cx| {
            self.view.update(cx, |view, cx| f(view, window, cx))
        });
        if let Err(e) = result {
            tracing::error!("Mini window is gone: {:?}", e);
        }
    }
}
