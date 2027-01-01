//! Top bar and menu (Single Responsibility: title bar + dropdown).

use super::*;

impl MainView {
    pub(super) fn render_top_bar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let palette = Palette::get(cx);
        let privacy = self.state.privacy_mode.load(Ordering::SeqCst);
        let hint = if privacy {
            "프라이버시 모드 끄기"
        } else if self.state.monitoring_paused.load(Ordering::SeqCst) {
            "수집 다시 시작"
        } else {
            "수집 일시정지"
        };
        let searching = self.search.read(cx).focus_handle(cx).is_focused(window);
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(50.))
            .pl(px(14.))
            .border_b_2()
            .border_color(palette.blue)
            .window_control_area(WindowControlArea::Drag)
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::BOLD)
                    .child("SmartClipboard"),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .h(px(32.))
                    .mx(px(14.))
                    .pl(px(10.))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(palette.border)
                    .when(searching, |field| field.focus_ring_style(window, cx))
                    .occlude()
                    .child(
                        Icon::new(IconName::Search)
                            .with_size(px(14.))
                            .text_color(palette.blue),
                    )
                    .child(
                        Input::new(&self.search)
                            .appearance(false)
                            .cleanable(true)
                            .flex_1(),
                    ),
            )
            .child(
                Button::new("capture")
                    .ghost()
                    .tooltip(hint)
                    .child(capture_label(&self.state, cx))
                    .on_click(cx.listener(move |this, _, _, _| {
                        this.send(if privacy {
                            Command::TogglePrivacy
                        } else {
                            Command::ToggleMonitoring
                        })
                    })),
            )
            .child(self.render_menu(cx))
            .child(
                div()
                    .flex()
                    .h_full()
                    .ml(px(6.))
                    .child(window_button(IconName::Minus, WindowControlArea::Min, cx))
                    .child(window_button(
                        if window.is_maximized() {
                            IconName::Copy
                        } else {
                            IconName::Square
                        },
                        WindowControlArea::Max,
                        cx,
                    ))
                    .child(window_button(IconName::X, WindowControlArea::Close, cx)),
            )
    }

    pub(super) fn render_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let collection = self
            .filters
            .collection
            .and_then(|id| self.collections.iter().find(|c| c.id == id))
            .map(|c| (c.id, c.name.clone()));
        let state = self.state.clone();
        let update_busy = self.update_busy;
        Button::new("menu")
            .ghost()
            .icon(IconName::Menu)
            .tooltip("메뉴")
            .accessibility_label("메뉴")
            .dropdown_menu(move |menu, window, cx| {
                let item = |label: &str, run: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                    menu_item(label, &this, run)
                };
                let theme_state = state.clone();
                let export = this.clone();
                let menu = menu
                    .min_w(px(220.))
                    .item(
                        item("프라이버시 모드", |this, _, _| {
                            this.send(Command::TogglePrivacy)
                        })
                        .checked(state.privacy_mode.load(Ordering::SeqCst)),
                    )
                    .item(
                        item("수집 일시정지", |this, _, _| {
                            this.send(Command::ToggleMonitoring)
                        })
                        .checked(state.monitoring_paused.load(Ordering::SeqCst)),
                    )
                    .separator()
                    .item(item("새 컬렉션…", Self::add_collection));
                let menu = match collection.clone() {
                    Some((id, name)) => menu.item(menu_item(
                        &format!("컬렉션 “{name}” 삭제…"),
                        &this,
                        move |this, window, cx| this.delete_collection(id, window, cx),
                    )),
                    None => menu,
                };
                menu.separator()
                    .item(item("보안 보관함", Self::open_vault))
                    .item(item("휴지통", |this, window, cx| {
                        trash::open(&this.state, &this.events, window, cx)
                    }))
                    .item(item("전체 기록 삭제…", Self::clear_history))
                    .separator()
                    .submenu("내보내기", window, cx, move |menu, _, _| {
                        ExportKind::ALL.into_iter().fold(menu, |menu, kind| {
                            menu.item(menu_item(kind.label(), &export, move |this, window, cx| {
                                this.export(kind, window, cx)
                            }))
                        })
                    })
                    .item(item("가져오기…", Self::import))
                    .separator()
                    .submenu("화면", window, cx, move |menu, _, cx| {
                        theme_menu(menu, &theme_state, cx)
                    })
                    .item(item("업데이트 확인", Self::check_update).disabled(update_busy))
                    .separator()
                    .item(item("종료", |this, _, _| this.send(Command::Quit)))
            })
    }
}

pub(super) fn menu_item(
    label: &str,
    view: &WeakEntity<MainView>,
    run: impl Fn(&mut MainView, &mut Window, &mut Context<MainView>) + 'static,
) -> PopupMenuItem {
    let view = view.clone();
    PopupMenuItem::new(label.to_string()).on_click(move |_, window, cx| {
        let _ = view.update(cx, |view, cx| run(view, window, cx));
    })
}

pub(super) fn theme_menu(menu: PopupMenu, state: &AppState, cx: &App) -> PopupMenu {
    let current = Preference::get(cx);
    Preference::ALL.into_iter().fold(menu, |menu, preference| {
        let state = state.clone();
        menu.item(
            PopupMenuItem::new(preference.label())
                .checked(preference == current)
                .on_click(move |_, _, cx| theme::set(preference, &state, cx)),
        )
    })
}
