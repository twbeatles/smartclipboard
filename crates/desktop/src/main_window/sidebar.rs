//! Filter sidebar (Single Responsibility: filter list).

use super::*;

impl MainView {
    pub(super) fn set_filters(
        &mut self,
        change: impl FnOnce(&mut Filters),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        change(&mut self.filters);
        self.reload(window, cx);
        cx.notify();
    }

    pub(super) fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        let filters = self.filters;
        let entry = |id: SharedString,
                     label: SharedString,
                     count: i64,
                     active: bool,
                     change: Box<dyn Fn(&mut Filters)>,
                     cx: &mut Context<Self>| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .gap_2()
                .h(px(30.))
                .px(px(8.))
                .rounded(px(6.))
                .border_2()
                .border_color(palette.bg.opacity(0.))
                .tab_index(0)
                .focus_visible(|entry| {
                    entry.border_color(if active { palette.text } else { palette.blue })
                })
                .map(|entry| {
                    if active {
                        entry.bg(palette.solid).text_color(palette.on_solid)
                    } else {
                        entry.hover(|entry| entry.bg(palette.border.opacity(0.6)))
                    }
                })
                .child(div().min_w_0().truncate().child(label))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .when(!active, |count| count.text_color(palette.muted))
                        .child(count.to_string()),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.set_filters(&change, window, cx)
                }))
        };
        let heading = |text: &'static str| {
            div()
                .pt(px(12.))
                .pb(px(4.))
                .px(px(10.))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(palette.muted)
                .child(text)
        };
        let mut entries: Vec<AnyElement> = vec![
            entry(
                "all".into(),
                "전체".into(),
                self.counts.total,
                filters == Filters::default(),
                Box::new(|filters| *filters = Filters::default()),
                cx,
            )
            .into_any_element(),
            entry(
                "pinned".into(),
                "고정".into(),
                self.counts.pinned,
                filters.pinned,
                Box::new(|filters| filters.pinned = !filters.pinned),
                cx,
            )
            .into_any_element(),
            entry(
                "bookmarked".into(),
                "북마크".into(),
                self.counts.bookmarked,
                filters.bookmarked,
                Box::new(|filters| filters.bookmarked = !filters.bookmarked),
                cx,
            )
            .into_any_element(),
            heading("유형").into_any_element(),
        ];
        for item_type in TYPES {
            let active = filters.item_type == Some(item_type);
            let count = self.counts.by_type.get(item_type).copied().unwrap_or(0);
            entries.push(
                entry(
                    item_type.into(),
                    format::type_label(item_type).into(),
                    count,
                    active,
                    Box::new(move |filters| filters.item_type = (!active).then_some(item_type)),
                    cx,
                )
                .into_any_element(),
            );
        }
        if !self.collections.is_empty() {
            entries.push(heading("컬렉션").into_any_element());
        }
        for collection in &self.collections {
            let id = collection.id;
            let active = filters.collection == Some(id);
            let count = self.counts.by_collection.get(&id).copied().unwrap_or(0);
            entries.push(
                entry(
                    format!("collection-{id}").into(),
                    collection.name.clone().into(),
                    count,
                    active,
                    Box::new(move |filters| filters.collection = (!active).then_some(id)),
                    cx,
                )
                .into_any_element(),
            );
        }
        div()
            .flex_none()
            .w(px(156.))
            .h_full()
            .bg(palette.panel)
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .py(px(10.))
                    .px_2()
                    .children(entries)
                    .overflow_y_scrollbar(),
            )
    }
}
