//! Vault dialog state (Single Responsibility: view model + construction).

use super::*;

pub(in crate::vault) const MIN_PASSWORD_CHARS: usize = 8;

pub(in crate::vault) struct VaultView {
    pub(in crate::vault) state: AppState,
    pub(in crate::vault) has_password: bool,
    pub(in crate::vault) unlocked: bool,
    pub(in crate::vault) busy: bool,
    pub(in crate::vault) changing_password: bool,
    pub(in crate::vault) error: Option<SharedString>,
    pub(in crate::vault) items: Vec<VaultItem>,
    pub(in crate::vault) password: Entity<InputState>,
    pub(in crate::vault) new_password: Entity<InputState>,
    pub(in crate::vault) label: Entity<InputState>,
    pub(in crate::vault) secret: Entity<InputState>,
    pub(in crate::vault) _subscriptions: [Subscription; 3],
    /// Tells overlapping idle watchers apart: only the newest one may relock.
    pub(in crate::vault) watch_gen: u64,
}

impl Drop for VaultView {
    fn drop(&mut self) {
        // Adding or copying holds the key while it waits for the database.
        let state = self.state.clone();
        std::thread::spawn(move || state.vault.lock());
    }
}

impl VaultView {
    pub(in crate::vault) fn new(
        state: AppState,
        has_password: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(if has_password {
                    "마스터 비밀번호"
                } else {
                    "새 마스터 비밀번호 (8자 이상)"
                })
        });
        let new_password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("새 비밀번호 (8자 이상)")
        });
        let label = cx.new(|cx| InputState::new(window, cx).placeholder("이름"));
        let secret = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("보관할 내용")
        });
        password.update(cx, |password, cx| password.focus(window, cx));
        let on_enter = |input: &Entity<InputState>,
                        run: fn(&mut Self, &mut Window, &mut Context<Self>),
                        window: &mut Window,
                        cx: &mut Context<Self>| {
            cx.subscribe_in(input, window, move |this, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    run(this, window, cx);
                }
            })
        };
        let subscriptions = [
            on_enter(&password, Self::submit_password, window, cx),
            on_enter(&new_password, Self::change_password, window, cx),
            on_enter(&secret, Self::add, window, cx),
        ];
        Self {
            state,
            has_password,
            unlocked: false,
            busy: false,
            changing_password: false,
            error: None,
            items: Vec::new(),
            password,
            new_password,
            label,
            secret,
            _subscriptions: subscriptions,
            watch_gen: 0,
        }
    }

    pub(in crate::vault) fn submit_password(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.unlocked {
            self.change_password(window, cx);
        } else {
            self.unlock(window, cx);
        }
    }

    pub(in crate::vault) fn fail(
        &mut self,
        message: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.error = Some(message.into());
        cx.notify();
    }

    pub(in crate::vault) fn clear(
        input: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        input.update(cx, |input, cx| input.set_value("", window, cx));
    }
}
