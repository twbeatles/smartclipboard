//! Database and network work off the UI thread.

use gpui_kit::{Context, Window};
use smartclipboard_core::app_state::AppState;
use smartclipboard_core::errors::Result;
use smartclipboard_core::events::{AppEvent, EventSink};

use crate::saver::Saver;

/// Runs `work` in the background, after the queued notes and settings, and `done` on the view, unless the view or
/// its window is gone by then.
pub fn run<V: 'static, T: Send + 'static>(
    state: &AppState,
    window: &Window,
    cx: &mut Context<V>,
    work: impl FnOnce(&AppState) -> Result<T> + Send + 'static,
    done: impl FnOnce(&mut V, Result<T>, &mut Window, &mut Context<V>) + 'static,
) {
    let state = state.clone();
    let saver = Saver::get(cx);
    let task = cx.background_executor().spawn(async move {
        // A failure is logged there and the value stays queued.
        let _ = saver.flush(&state.db);
        work(&state)
    });
    cx.spawn_in(window, async move |this, cx| {
        let result = task.await;
        let _ = this.update_in(cx, |this, window, cx| done(this, result, window, cx));
    })
    .detach();
}

/// Like [`run`], for work that edits the history. Every list reloads
/// afterwards, even when the view that started the work is gone by then.
pub fn edit<V: 'static, T: Send + 'static>(
    state: &AppState,
    events: &EventSink,
    window: &Window,
    cx: &mut Context<V>,
    work: impl FnOnce(&AppState) -> Result<T> + Send + 'static,
    done: impl FnOnce(&mut V, Result<T>, &mut Window, &mut Context<V>) + 'static,
) {
    let events = events.clone();
    let work = move |state: &AppState| {
        let result = work(state);
        // Also after a failure: the shown item may be gone already.
        events(AppEvent::history_edited());
        result
    };
    run(state, window, cx, work, done);
}
