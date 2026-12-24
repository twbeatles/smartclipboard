//! Database and network work off the UI thread.

use std::rc::Rc;

use gpui_kit::{App, Context, Window};
use smartclipboard_core::app_state::AppState;
use smartclipboard_core::errors::Result;

pub type Callback = Rc<dyn Fn(&mut Window, &mut App)>;

/// Runs `work` in the background and `done` on the view, unless the view or
/// its window is gone by then.
pub fn run<V: 'static, T: Send + 'static>(
    state: &AppState,
    window: &Window,
    cx: &mut Context<V>,
    work: impl FnOnce(&AppState) -> Result<T> + Send + 'static,
    done: impl FnOnce(&mut V, Result<T>, &mut Window, &mut Context<V>) + 'static,
) {
    let state = state.clone();
    let task = cx.background_executor().spawn(async move { work(&state) });
    cx.spawn_in(window, async move |this, cx| {
        let result = task.await;
        let _ = this.update_in(cx, |this, window, cx| done(this, result, window, cx));
    })
    .detach();
}
