//! The right pane: the selected clip and what can be done with it.

use gpui_kit::base::SelectableText;
use gpui_kit::component::Disableable as _;
use gpui_kit::{img, rgb, ImageFormat};

use super::*;

/// Laying out a whole megabyte would block the window.
const PREVIEW_CHARS: usize = 20_000;

impl MainView {
    pub(super) fn load_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = self
            .selected_item()
            .filter(|item| item.r#type == "IMAGE")
            .map(|item| item.id);
        if self.image.as_ref().map(|(id, _)| *id) == wanted {
            return;
        }
        if let Some((_, image)) = self.image.take() {
            image.remove_asset(cx);
        }
        self.image_load = Task::ready(());
        let Some(id) = wanted else { return };
        let db = self.state.db.clone();
        let loading = cx.background_executor().spawn(async move {
            db.get_history_image(id)
                .inspect_err(|e| tracing::error!("Failed to load an image: {:?}", e))
                .ok()
                .flatten()
        });
        self.image_load = cx.spawn_in(window, async move |this, cx| {
            let png = loading.await;
            let _ = this.update(cx, |this, cx| {
                this.image =
                    png.map(|png| (id, Arc::new(Image::from_bytes(ImageFormat::Png, png))));
                cx.notify();
            });
        });
    }

    pub(super) fn render_preview(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pane = div().flex().flex_col().flex_1().min_w_0().h_full();
        let Some(item) = self.selected_item() else {
            return pane;
        };
        pane.child(self.render_header(item, cx))
            .child(
                div().flex_1().min_h_0().child(
                    div()
                        .id(("content", item.id as u64))
                        .size_full()
                        .px(px(16.))
                        .pb(px(12.))
                        .child(self.render_content(item, cx))
                        .overflow_y_scrollbar(),
                ),
            )
            .child(self.render_footer(item, cx))
    }

    fn render_header(&self, item: &HistoryItem, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        let id = item.id;
        let has_url = matches!(item.r#type.as_str(), "TEXT" | "LINK");
        let mut meta = format::full_time(&item.timestamp);
        if item.use_count > 0 {
            meta.push_str(&format!(" · {}회 사용", item.use_count));
        }
        let this = cx.weak_entity();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(52.))
            .px(px(16.))
            .child(sticker(&item.r#type, true, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(palette.muted)
                    .child(meta),
            )
            .child(
                Button::new("pin")
                    .outline()
                    .h(px(28.))
                    .text_size(px(13.))
                    .toggled(item.pinned)
                    .label(if item.pinned {
                        "고정 해제"
                    } else {
                        "고정"
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.change(
                            "고정 상태를 바꾸지 못했습니다.",
                            move |state| state.db.toggle_pin(id).map(|_| ()),
                            window,
                            cx,
                        )
                    })),
            )
            .child(
                Button::new("transform")
                    .outline()
                    .h(px(28.))
                    .text_size(px(13.))
                    .label("변환")
                    .tooltip("변환 (Alt+A)")
                    .disabled(!can_transform(item))
                    .on_click(cx.listener(|this, _, window, cx| this.open_transform(window, cx))),
            )
            .child(
                Button::new("more")
                    .outline()
                    .size(px(28.))
                    .icon(IconName::Ellipsis)
                    .tooltip("더 보기")
                    .accessibility_label("더 보기")
                    .dropdown_menu(move |menu, _, _| {
                        menu.item(
                            menu_item(
                                "페이지 제목 가져오기",
                                &this,
                                move |this, window, cx| this.fetch_title(id, window, cx),
                            )
                            .disabled(!has_url),
                        )
                        .separator()
                        .item(menu_item("휴지통으로 옮기기", &this, Self::delete_selected).danger())
                    }),
            )
            .child(
                Button::new("copy")
                    .primary()
                    .h(px(28.))
                    .text_size(px(13.))
                    .label("복사")
                    .tooltip("복사 (Enter)")
                    .on_click(cx.listener(|this, _, window, cx| this.copy_selected(window, cx))),
            )
    }

    fn render_content(&self, item: &HistoryItem, cx: &App) -> AnyElement {
        let palette = Palette::get(cx);
        if item.r#type == "IMAGE" {
            return match &self.image {
                Some((id, image)) if *id == item.id => img(image.clone())
                    .max_w_full()
                    .rounded(px(5.))
                    .border_1()
                    .border_color(palette.border)
                    .into_any_element(),
                _ => div()
                    .text_color(palette.muted)
                    .child(format::summarize(item))
                    .into_any_element(),
            };
        }
        let (text, shortened) = match item.content.char_indices().nth(PREVIEW_CHARS) {
            Some((end, _)) => (&item.content[..end], true),
            None => (item.content.as_str(), false),
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .when(!item.url_title.is_empty(), |content| {
                content.child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::BOLD)
                        .child(SelectableText::new("title", item.url_title.clone())),
                )
            })
            .when_some(format::parse_color(&item.content), |content, color| {
                content.child(
                    div()
                        .w_full()
                        .h(px(120.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(palette.border)
                        .bg(rgb(color)),
                )
            })
            .child(
                div()
                    .w_full()
                    .text_size(px(14.))
                    .line_height(gpui_kit::relative(1.7))
                    .when(matches!(item.r#type.as_str(), "CODE" | "COLOR"), |text| {
                        text.font_family("Consolas").text_size(px(13.))
                    })
                    .child(SelectableText::new("text", text.to_string())),
            )
            .when(shortened, |content| {
                content.child(
                    div()
                        .text_size(px(12.))
                        .text_color(palette.muted)
                        .child("내용이 길어 앞부분만 표시합니다. 복사하면 전체가 들어갑니다."),
                )
            })
            .into_any_element()
    }

    fn render_footer(&self, item: &HistoryItem, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        let id = item.id;
        let current = item.collection_id;
        let collections = self.collections.clone();
        let label = current
            .and_then(|id| collections.iter().find(|c| c.id == id))
            .map_or("컬렉션 없음".to_string(), |c| c.name.clone());
        let tags: Vec<String> = item
            .tags
            .split(',')
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .map(|tag| format!("#{tag}"))
            .collect();
        let this = cx.weak_entity();
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap_2()
            .px(px(16.))
            .py(px(12.))
            .border_t_1()
            .border_color(palette.border)
            .when(!tags.is_empty(), |footer| {
                footer.child(
                    div()
                        .text_size(px(12.))
                        .text_color(palette.muted)
                        .child(tags.join("  ")),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("bookmark")
                            .outline()
                            .icon(if item.bookmark {
                                IconName::BookmarkCheck
                            } else {
                                IconName::Bookmark
                            })
                            .toggled(item.bookmark)
                            .tooltip(if item.bookmark {
                                "북마크 해제"
                            } else {
                                "북마크"
                            })
                            .accessibility_label("북마크")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.change(
                                    "북마크를 바꾸지 못했습니다.",
                                    move |state| state.db.toggle_bookmark(id).map(|_| ()),
                                    window,
                                    cx,
                                )
                            })),
                    )
                    .child(div().flex_1().min_w_0().child(Input::new(&self.note)))
                    .when(!collections.is_empty(), |row| {
                        row.child(
                            Button::new("collection")
                                .outline()
                                .label(label)
                                .dropdown_caret(true)
                                .w(px(130.))
                                .dropdown_menu(move |menu, _, _| {
                                    let choice = |name: &str, value: Option<i64>| {
                                        menu_item(name, &this, move |this, window, cx| {
                                            this.change(
                                                "컬렉션을 바꾸지 못했습니다.",
                                                move |state| state.db.set_collection(id, value),
                                                window,
                                                cx,
                                            )
                                        })
                                        .checked(value == current)
                                    };
                                    collections.iter().fold(
                                        menu.item(choice("컬렉션 없음", None)),
                                        |menu, c| menu.item(choice(&c.name, Some(c.id))),
                                    )
                                }),
                        )
                    }),
            )
    }
}
