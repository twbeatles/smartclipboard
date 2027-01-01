//! Vault authentication (Single Responsibility: unlock/relock/password).

use super::*;

impl VaultView {
    pub(in crate::vault) fn unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let password = self.password.read(cx).value().to_string();
        if password.is_empty() || self.busy {
            return;
        }
        let first_use = !self.has_password;
        if first_use && password.chars().count() < MIN_PASSWORD_CHARS {
            return self.fail("마스터 비밀번호는 8자 이상이어야 합니다.", cx);
        }
        self.busy = true;
        self.error = None;
        cx.notify();

        let state = self.state.clone();
        let task = cx.background_executor().spawn({
            let state = state.clone();
            async move {
                if first_use {
                    state.vault.set_master_password(&password, &state.db)?;
                }
                if !state.vault.unlock(&password, &state.db)? {
                    return Ok(None);
                }
                state.vault.list_secrets(&state.db).map(Some)
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result: smartclipboard_core::errors::Result<_> = task.await;
            let shown = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(Some(items)) => {
                        this.has_password = true;
                        this.unlocked = true;
                        this.items = items;
                        Self::clear(&this.password, window, cx);
                        this.label.update(cx, |label, cx| label.focus(window, cx));
                        this.watch_idle(cx);
                    }
                    Ok(None) => this.fail("비밀번호가 맞지 않습니다.", cx),
                    Err(e) => {
                        tracing::error!("Vault unlock failed: {:?}", e);
                        this.fail("보관함을 열지 못했습니다.", cx);
                    }
                }
                cx.notify();
            });
            if shown.is_err() {
                // The dialog closed while the key was being derived.
                state.vault.lock();
            }
        })
        .detach();
    }

    pub(in crate::vault) fn relock(&mut self, message: &'static str, cx: &mut Context<Self>) {
        self.state.vault.lock();
        self.unlocked = false;
        self.changing_password = false;
        self.items.clear();
        self.fail(message, cx);
    }

    /// Watches the core idle timeout and locks the dialog when it fires:
    /// without this, the label list would stay on screen after the key
    /// was dropped. Only the newest watcher acts; it ends when the dialog
    /// is locked, superseded, or closed.
    pub(in crate::vault) fn watch_idle(&mut self, cx: &mut Context<Self>) {
        self.watch_gen = self.watch_gen.wrapping_add(1);
        let gen = self.watch_gen;
        let state = self.state.clone();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let watch = this.update(cx, |this, cx| {
                if this.watch_gen != gen {
                    return false;
                }
                if state.vault.is_unlocked() {
                    return true;
                }
                if this.unlocked {
                    this.relock("5분 동안 사용하지 않아 자동으로 잠갔습니다.", cx);
                }
                false
            });
            if !matches!(watch, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    pub(in crate::vault) fn change_password(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let current = self.password.read(cx).value().to_string();
        let new = self.new_password.read(cx).value().to_string();
        if current.is_empty() || new.chars().count() < MIN_PASSWORD_CHARS {
            return self.fail(
                "현재 비밀번호와 8자 이상의 새 비밀번호를 입력해 주세요.",
                cx,
            );
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        jobs::run(
            &self.state,
            window,
            cx,
            move |state| {
                state
                    .vault
                    .change_master_password(&current, &new, &state.db)
            },
            |this, result, window, cx| {
                this.busy = false;
                match result {
                    Ok(_) => {
                        this.changing_password = false;
                        Self::clear(&this.password, window, cx);
                        Self::clear(&this.new_password, window, cx);
                        toast("마스터 비밀번호를 바꿨습니다.", window, cx);
                    }
                    Err(e) => {
                        tracing::error!("Vault password change failed: {:?}", e);
                        this.fail(
                            "비밀번호를 바꾸지 못했습니다. 현재 비밀번호를 확인해 주세요.",
                            cx,
                        );
                    }
                }
                cx.notify();
            },
        );
    }
}
