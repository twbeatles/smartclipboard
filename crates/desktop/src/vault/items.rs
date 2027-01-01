//! Vault secret rows (Single Responsibility: list/add/copy/delete).

use super::*;

impl VaultView {
    pub(in crate::vault) fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        jobs::run(
            &self.state,
            window,
            cx,
            |state| state.vault.list_secrets(&state.db),
            |this, result, _, cx| {
                match result {
                    Ok(items) => this.items = items,
                    Err(e) => {
                        tracing::error!("Vault list failed: {:?}", e);
                        this.relock("보관함을 다시 열어 주세요.", cx);
                    }
                }
                cx.notify();
            },
        );
    }

    pub(in crate::vault) fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let label = self.label.read(cx).value().trim().to_string();
        let secret = self.secret.read(cx).value().to_string();
        if self.busy {
            return;
        }
        if label.is_empty() || secret.is_empty() {
            return self.fail("이름과 내용을 모두 입력해 주세요.", cx);
        }
        self.busy = true;
        cx.notify();
        jobs::run(
            &self.state,
            window,
            cx,
            move |state| state.vault.add_secret(&label, &secret, &state.db),
            |this, result, window, cx| {
                this.busy = false;
                match result {
                    Ok(_) => {
                        this.error = None;
                        Self::clear(&this.label, window, cx);
                        Self::clear(&this.secret, window, cx);
                        this.label.update(cx, |label, cx| label.focus(window, cx));
                        this.reload(window, cx);
                    }
                    Err(e) => {
                        tracing::error!("Vault add failed: {:?}", e);
                        this.relock("저장하지 못했습니다. 보관함을 다시 열어 주세요.", cx);
                    }
                }
                cx.notify();
            },
        );
    }

    pub(in crate::vault) fn copy(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        jobs::run(
            &self.state,
            window,
            cx,
            move |state| services::copy_secret(state, id),
            |this, result, window, cx| match result {
                Ok(()) => toast("복사했습니다. 30초 뒤 클립보드에서 지워집니다.", window, cx),
                Err(e) => {
                    tracing::error!("Vault copy failed: {:?}", e);
                    this.relock("복사하지 못했습니다. 보관함을 다시 열어 주세요.", cx);
                }
            },
        );
    }

    pub(in crate::vault) fn delete(
        &mut self,
        id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        confirm(
            "보관한 항목 삭제",
            "이 항목은 되돌릴 수 없습니다.",
            "삭제",
            true,
            move |window, cx| {
                let _ = this.update(cx, |this, cx| {
                    jobs::run(
                        &this.state,
                        window,
                        cx,
                        move |state| state.vault.delete_secret(id, &state.db),
                        |this, result, window, cx| match result {
                            Ok(()) => this.reload(window, cx),
                            Err(e) => {
                                tracing::error!("Vault delete failed: {:?}", e);
                                this.fail("삭제하지 못했습니다.", cx);
                            }
                        },
                    );
                });
            },
            window,
            cx,
        );
    }
}
