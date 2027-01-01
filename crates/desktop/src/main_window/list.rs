//! History list (Single Responsibility: rows + list pane).
//!
//! Pinned items first, then one group per day. Search results keep their
//! relevance order, so they are not grouped.

use super::*;

impl MainView {
    pub(super) fn render_row(
        &self,
        row: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = Palette::get(cx);
        let note = |text: SharedString| {
            div()
                .px(px(14.))
                .text_size(px(12.))
                .text_color(palette.muted)
                .child(text)
        };
        let index = match self.rows.get(row) {
            Some(Row::Item(index)) => *index,
            Some(Row::Heading(text)) => {
                return note(text.clone())
                    .pt(px(12.))
                    .pb(px(4.))
                    .font_weight(FontWeight::BOLD)
                    .into_any_element()
            }
            Some(Row::Limit) => {
                return note(
                    format!(
                        "최근 {HISTORY_LIMIT}개까지 표시합니다. 더 오래된 항목은 검색해 주세요."
                    )
                    .into(),
                )
                .py(px(12.))
                .into_any_element()
            }
            None => return div().into_any_element(),
        };
        let item = &self.items[index];
        let id = item.id;
        let selected = self.selected == Some(id);
        let focused = selected && self.list_focus_visible(window);
        div()
            .px(px(6.))
            .child(
                div()
                    .id(("item", id as u64))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(40.))
                    .px(px(6.))
                    .rounded(px(6.))
                    .border_2()
                    .border_color(palette.bg.opacity(0.))
                    .when(focused, |row| row.border_color(palette.blue))
                    .map(|row| {
                        if selected {
                            row.bg(palette.panel)
                        } else {
                            row.hover(|row| row.bg(palette.panel.opacity(0.5)))
                        }
                    })
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        this.list_focus.focus(window, cx);
                        this.show_selection(Some(id), window, cx);
                        if event.click_count() == 2 {
                            this.copy(id, window, cx);
                        }
                    }))
                    .child(sticker(&item.r#type, selected, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(format::summarize(item)),
                    )
                    .when(item.bookmark, |row| {
                        row.child(
                            Icon::new(IconName::Bookmark)
                                .with_size(px(12.))
                                .text_color(palette.blue),
                        )
                    })
                    .when(item.pinned, |row| {
                        row.child(
                            Icon::new(IconName::Pin)
                                .with_size(px(12.))
                                .text_color(palette.blue),
                        )
                    })
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(palette.muted)
                            .child(format::relative_time(&item.timestamp)),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_list(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        // The selected row shows the focus; the list itself only without one.
        let focused = self.selected.is_none() && self.list_focus_visible(window);
        div()
            .id("history")
            .key_context("History")
            .track_focus(&self.list_focus)
            .on_action(
                cx.listener(|this, _: &SelectNext, window, cx| this.move_selection(1, window, cx)),
            )
            .on_action(cx.listener(|this, _: &SelectPrevious, window, cx| {
                this.move_selection(-1, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &CopySelected, window, cx| this.copy_selected(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &DeleteSelected, window, cx| {
                    this.delete_selected(window, cx)
                }),
            )
            .flex_none()
            .w(px(380.))
            .h_full()
            .border_r_1()
            .border_color(palette.border)
            .when(focused, |list| list.border_color(palette.blue))
            .map(|container| {
                if self.items.is_empty() {
                    container.child(self.render_empty(cx))
                } else {
                    container
                        .child(
                            list(
                                self.list.clone(),
                                cx.processor(|this, row, window, cx| {
                                    this.render_row(row, window, cx)
                                }),
                            )
                            .size_full(),
                        )
                        .vertical_scrollbar(&self.list)
                }
            })
    }

    pub(super) fn list_focus_visible(&self, window: &Window) -> bool {
        self.list_focus.is_focused(window) && window.last_input_was_keyboard()
    }

    pub(super) fn render_empty(&self, cx: &App) -> impl IntoElement {
        let (title, detail) = if !self.loaded {
            ("", "")
        } else if self.filters != Filters::default() || !self.query(cx).is_empty() {
            (
                "찾는 항목이 없습니다.",
                "검색어를 줄이거나 왼쪽에서 전체를 눌러 보세요.",
            )
        } else {
            (
                "아직 복사한 내용이 없습니다.",
                "무엇이든 복사하면 이름표를 달고 여기에 쌓입니다. Alt+V로 바로 꺼내 붙여넣을 수 있습니다.",
            )
        };
        div()
            .p(px(24.))
            .flex()
            .flex_col()
            .gap_1()
            .child(div().font_weight(FontWeight::BOLD).child(title))
            .child(div().text_color(Palette::get(cx).muted).child(detail))
    }
}

pub(super) fn can_transform(item: &HistoryItem) -> bool {
    !matches!(item.r#type.as_str(), "IMAGE" | "FILE")
}

/// Pinned items first, then one group per day. Search results keep their
/// relevance order, so they are not grouped.
pub(super) fn build_rows(items: &[HistoryItem], searching: bool) -> Vec<Row> {
    let mut rows = Vec::with_capacity(items.len() + 4);
    if searching && !items.is_empty() {
        rows.push(Row::Heading(format!("검색 결과 {}개", items.len()).into()));
    }
    let today = chrono::Local::now().date_naive();
    let mut group = None;
    for (index, item) in items.iter().enumerate() {
        if !searching {
            let heading = if item.pinned {
                "고정"
            } else {
                match format::day(&item.timestamp, today) {
                    Day::Today => "오늘",
                    Day::Yesterday => "어제",
                    Day::Earlier => "이전",
                }
            };
            if group != Some(heading) {
                rows.push(Row::Heading(heading.into()));
                group = Some(heading);
            }
        }
        rows.push(Row::Item(index));
    }
    if items.len() >= HISTORY_LIMIT {
        rows.push(Row::Limit);
    }
    rows
}
