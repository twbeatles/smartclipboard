//! Text transformations of one clip.

use gpui_kit::base::SelectableText;
use gpui_kit::component::button::Button;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Disableable as _, WindowExt as _};
use gpui_kit::{div, prelude::*, px, App, Context, FontWeight, SharedString, Window};
use smartclipboard_core::action_palette::{action_effect, PaletteAction, BUILTIN_ACTIONS};
use smartclipboard_core::app_state::AppState;
use smartclipboard_core::database::HistoryItem;
use smartclipboard_core::errors::AppError;
use smartclipboard_core::services;

use crate::format;
use crate::jobs::{self, Callback};
use crate::theme::Palette;

const RESULT_CHARS: usize = 5_000;

struct Outcome {
    text: SharedString,
    note: &'static str,
    failed: bool,
}

struct TransformView {
    state: AppState,
    changed: Callback,
    item_id: i64,
    source: SharedString,
    busy: bool,
    outcome: Option<Outcome>,
}

pub fn open(
    state: &AppState,
    item: &HistoryItem,
    changed: Callback,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|_| TransformView {
        state: state.clone(),
        changed,
        item_id: item.id,
        source: format::summarize(item).into(),
        busy: false,
        outcome: None,
    });
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title("변환")
            .w(px(480.))
            .on_ok(|_, _, _| false)
            .child(view.clone())
    });
}

impl TransformView {
    fn run(&mut self, action: &'static PaletteAction, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        let item_id = self.item_id;
        jobs::run(
            &self.state,
            window,
            cx,
            move |state| services::run_palette_action(state, item_id, action.id),
            move |this, result, window, cx| {
                this.busy = false;
                let effect = action_effect(action.id);
                this.outcome = Some(match result {
                    Ok(text) => Outcome {
                        text: text.chars().take(RESULT_CHARS).collect::<String>().into(),
                        note: match effect {
                            "replace" => "항목과 클립보드를 이 내용으로 바꿨습니다.",
                            "copy" => "결과를 클립보드에 복사했습니다. 원본은 그대로입니다.",
                            _ => "",
                        },
                        failed: false,
                    },
                    Err(e) => {
                        tracing::warn!("Transform {} failed: {:?}", action.id, e);
                        Outcome {
                            text: failure_reason(action.id, &e).into(),
                            note: "변환하지 못했습니다. 원본은 그대로입니다.",
                            failed: true,
                        }
                    }
                });
                if effect == "replace" {
                    (this.changed)(window, cx);
                }
                cx.notify();
            },
        );
        cx.notify();
    }
}

fn failure_reason(action_id: &str, error: &AppError) -> &'static str {
    match (error, action_id) {
        (AppError::InvalidInput(_), "base64_decode") => {
            "Base64 텍스트가 아니거나, 풀어낸 내용이 글자가 아닙니다. 앞뒤에 다른 글자가 섞여 있지 않은지 확인해 주세요."
        }
        (AppError::InvalidInput(_), "json_format") => {
            "올바른 JSON이 아닙니다. 쉼표, 따옴표, 괄호가 빠지지 않았는지 확인해 주세요."
        }
        _ => "결과를 저장하지 못했습니다. 다른 프로그램이 클립보드를 쓰고 있을 수 있으니 잠시 뒤 다시 시도해 주세요.",
    }
}

impl Render for TransformView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        let button = |action: &'static PaletteAction| {
            div().w(px(219.)).child(
                Button::new(action.id)
                    .outline()
                    .w_full()
                    .label(action.title)
                    .tooltip(action.description)
                    .disabled(self.busy)
                    .on_click(cx.listener(move |this, _, window, cx| this.run(action, window, cx))),
            )
        };
        let group = |title: &'static str, replaces: bool| {
            let buttons: Vec<_> = BUILTIN_ACTIONS
                .iter()
                .filter(|action| (action.effect == "replace") == replaces)
                .map(&button)
                .collect();
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().font_weight(FontWeight::BOLD).child(title))
                .child(div().flex().flex_wrap().gap_2().children(buttons))
        };
        let replacing = group("이 항목을 바꿉니다", true);
        let keeping = group("원본은 그대로 둡니다", false);
        div()
            .flex()
            .flex_col()
            .text_size(px(13.))
            .gap_3()
            .child(
                div()
                    .truncate()
                    .text_color(palette.muted)
                    .child(self.source.clone()),
            )
            .child(replacing)
            .child(keeping)
            .when_some(self.outcome.as_ref(), |view, outcome| {
                view.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .when(!outcome.note.is_empty(), |result| {
                            result.child(
                                div()
                                    .when(outcome.failed, |note| note.text_color(palette.red_text))
                                    .child(outcome.note),
                            )
                        })
                        .child(
                            div().h(px(130.)).rounded(px(6.)).bg(palette.panel).child(
                                div()
                                    .size_full()
                                    .p(px(10.))
                                    .child(SelectableText::new("result", outcome.text.clone()))
                                    .overflow_y_scrollbar(),
                            ),
                        ),
                )
            })
    }
}
