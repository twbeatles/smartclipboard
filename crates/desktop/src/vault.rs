//! The secure vault. It is unlocked only while its dialog is open.

use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _};
use gpui_kit::{div, prelude::*, px, App, Context, Entity, SharedString, Subscription, Window};
use smartclipboard_core::app_state::AppState;
use smartclipboard_core::services;
use smartclipboard_core::vault::VaultItem;

use crate::jobs;
use crate::theme::Palette;
use crate::widgets::{confirm, toast};

const MIN_PASSWORD_CHARS: usize = 8;

struct VaultView {
    state: AppState,
    has_password: bool,
    unlocked: bool,
    busy: bool,
    changing_password: bool,
    error: Option<SharedString>,
    items: Vec<VaultItem>,
    password: Entity<InputState>,
    new_password: Entity<InputState>,
    label: Entity<InputState>,
    secret: Entity<InputState>,
    _subscriptions: [Subscription; 3],
    /// Tells overlapping idle watchers apart: only the newest one may relock.
    watch_gen: u64,
}

impl Drop for VaultView {
    fn drop(&mut self) {
        // Adding or copying holds the key while it waits for the database.
        let state = self.state.clone();
        std::thread::spawn(move || state.vault.lock());
    }
}

/// `has_password`: whether the vault exists; otherwise the dialog creates it.
pub fn open(state: &AppState, has_password: bool, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| VaultView::new(state.clone(), has_password, window, cx));
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title("보안 보관함")
            .w(px(480.))
            // Enter belongs to the input fields; it must not close the dialog.
            .on_ok(|_, _, _| false)
            .child(view.clone())
    });
}

impl VaultView {
    fn new(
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

    fn submit_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.unlocked {
            self.change_password(window, cx);
        } else {
            self.unlock(window, cx);
        }
    }

    fn fail(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.error = Some(message.into());
        cx.notify();
    }

    fn clear(input: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) {
        input.update(cx, |input, cx| input.set_value("", window, cx));
    }

    fn unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn relock(&mut self, message: &'static str, cx: &mut Context<Self>) {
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
    fn watch_idle(&mut self, cx: &mut Context<Self>) {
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

    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn copy(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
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

    fn delete(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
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

    fn change_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn render_locked(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_color(Palette::get(cx).muted)
                    .child(if self.has_password {
                        "창을 닫으면 다시 잠깁니다."
                    } else {
                        "비밀번호를 잊으면 보관한 내용을 되찾을 수 없습니다."
                    }),
            )
            .child(Input::new(&self.password).mask_toggle())
            .child(
                Button::new("unlock")
                    .primary()
                    .label(match (self.busy, self.has_password) {
                        (true, _) => "여는 중…",
                        (false, true) => "열기",
                        (false, false) => "만들고 열기",
                    })
                    .disabled(self.busy)
                    .on_click(cx.listener(|this, _, window, cx| this.unlock(window, cx))),
            )
    }

    fn render_unlocked(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        let rows: Vec<_> = self
            .items
            .iter()
            .map(|item| {
                let id = item.id;
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .h(px(40.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(item.label.clone()),
                    )
                    .child(
                        Button::new(("copy", id as u64))
                            .outline()
                            .small()
                            .label("복사")
                            .on_click(
                                cx.listener(move |this, _, window, cx| this.copy(id, window, cx)),
                            ),
                    )
                    .child(
                        Button::new(("delete", id as u64))
                            .ghost()
                            .small()
                            .text_color(palette.red_text)
                            .label("삭제")
                            .on_click(
                                cx.listener(move |this, _, window, cx| this.delete(id, window, cx)),
                            ),
                    )
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .map(|view| {
                if rows.is_empty() {
                    view.child(
                        div()
                            .text_color(palette.muted)
                            .child("보관한 항목이 없습니다. 아래에서 추가해 주세요."),
                    )
                } else {
                    view.child(
                        div().h(px((rows.len() as f32 * 40.).min(240.))).child(
                            div()
                                .size_full()
                                .flex()
                                .flex_col()
                                .pr(px(12.))
                                .children(rows)
                                .overflow_y_scrollbar(),
                        ),
                    )
                }
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().w(px(130.)).child(Input::new(&self.label)))
                    .child(div().flex_1().child(Input::new(&self.secret).mask_toggle()))
                    .child(
                        Button::new("add")
                            .primary()
                            .label("추가")
                            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
                    ),
            )
            .map(|view| {
                if !self.changing_password {
                    return view.child(
                        div().flex().child(
                            Button::new("change")
                                .ghost()
                                .small()
                                .label("마스터 비밀번호 바꾸기")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.changing_password = true;
                                    this.password.update(cx, |input, cx| {
                                        input.set_placeholder("현재 비밀번호", window, cx);
                                        input.focus(window, cx);
                                    });
                                    cx.notify();
                                })),
                        ),
                    );
                }
                view.child(
                    div()
                        .flex()
                        .gap_2()
                        .child(div().flex_1().child(Input::new(&self.password)))
                        .child(div().flex_1().child(Input::new(&self.new_password)))
                        .child(
                            Button::new("save-password")
                                .outline()
                                .label("바꾸기")
                                .disabled(self.busy)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.change_password(window, cx)
                                })),
                        ),
                )
            })
    }
}

impl Render for VaultView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = if self.unlocked {
            self.render_unlocked(cx).into_any_element()
        } else {
            self.render_locked(cx).into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .text_size(px(13.))
            .child(body)
            .children(
                self.error
                    .clone()
                    .map(|error| div().text_color(Palette::get(cx).red_text).child(error)),
            )
    }
}
