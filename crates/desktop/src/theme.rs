//! Colors of the "label sticker" look and the light/dark preference.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{rgb, Anchor, App, Global, Hsla, WindowAppearance};
use smartclipboard_core::app_state::AppState;

use crate::saver::{Key, Saver};

const SETTING: &str = "theme";

/// How the app picks its colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preference {
    System,
    Light,
    Dark,
}

impl Global for Preference {}

impl Preference {
    pub const ALL: [Preference; 3] = [Self::System, Self::Light, Self::Dark];

    pub fn get(cx: &App) -> Self {
        *cx.global::<Self>()
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "시스템 설정",
            Self::Light => "밝게",
            Self::Dark => "어둡게",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// Also maps the five color themes of earlier versions. "Ocean" was the
    /// default, so it says nothing about what the user prefers.
    fn parse(value: Option<&str>) -> Self {
        match value {
            Some("light" | "Light") => Self::Light,
            Some("dark" | "Dark" | "Purple" | "Midnight") => Self::Dark,
            _ => Self::System,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Hsla,
    /// Sidebar, selected row and other quiet surfaces.
    pub panel: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub border: Hsla,
    /// Sticker outlines and other blue lines and text.
    pub blue: Hsla,
    /// Filled blue surfaces and the text on them.
    pub solid: Hsla,
    pub on_solid: Hsla,
    /// The selected sticker and destructive actions only.
    pub red: Hsla,
    pub red_text: Hsla,
    /// Filled red surfaces; they carry `on_solid` text.
    pub red_solid: Hsla,
}

impl Global for Palette {}

impl Palette {
    pub fn get(cx: &App) -> Palette {
        *cx.global::<Palette>()
    }

    fn new(dark: bool) -> Palette {
        let [bg, panel, text, muted, border, blue, solid, on_solid, red, red_text, red_solid] =
            if dark {
                [
                    0x101828, 0x1b2740, 0xe8eefa, 0xa3b3d0, 0x32425f, 0x8db0ff, 0x2f66d6, 0xffffff,
                    0xf0524a, 0xff8a82, 0xc93430,
                ]
            } else {
                [
                    0xffffff, 0xe7edf8, 0x14203a, 0x4b5a78, 0xcdd8ee, 0x1f55c4, 0x1f55c4, 0xffffff,
                    0xd8322f, 0xb9211e, 0xd8322f,
                ]
            }
            .map(|hex| Hsla::from(rgb(hex)));
        Palette {
            bg,
            panel,
            text,
            muted,
            border,
            blue,
            solid,
            on_solid,
            red,
            red_text,
            red_solid,
        }
    }
}

pub fn init(state: &AppState, cx: &mut App) {
    let saved = state.db.get_setting(SETTING).ok().flatten();
    cx.set_global(Preference::parse(saved.as_deref()));
    refresh(cx);
}

pub fn set(preference: Preference, state: &AppState, cx: &mut App) {
    cx.set_global(preference);
    refresh(cx);
    let value = preference.key().to_string();
    Saver::get(cx).save(state, Key::Setting(SETTING), value, cx);
}

/// Applies the preference to the app and the component library. Call again
/// when the Windows appearance changes.
pub fn refresh(cx: &mut App) {
    let dark = match Preference::get(cx) {
        Preference::Light => false,
        Preference::Dark => true,
        Preference::System => matches!(
            cx.window_appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    };
    let palette = Palette::new(dark);
    let mode = if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| {
        theme.font_family = "Malgun Gothic".into();
        // The rem size: component text ("small") comes out at 13px.
        theme.font_size = gpui_kit::px(15.);
        // Over the end of the preview: clear of its buttons, menus and dialogs.
        theme.notification.placement = Anchor::BottomRight;
        theme.notification.margins.bottom = gpui_kit::px(70.);
        theme.notification.width = gpui_kit::px(320.);
        let colors = &mut theme.colors;
        colors.background = palette.bg;
        colors.foreground = palette.text;
        colors.muted = palette.panel;
        colors.muted_foreground = palette.muted;
        colors.border = palette.border;
        colors.input = palette.border;
        colors.ring = palette.blue;
        colors.caret = palette.text;
        colors.selection = palette.blue.opacity(0.3);
        colors.primary = palette.solid;
        colors.primary_hover = palette.solid.opacity(0.9);
        colors.primary_active = palette.solid.opacity(0.8);
        colors.primary_foreground = palette.on_solid;
        colors.button_primary = palette.solid;
        colors.button_primary_hover = palette.solid.opacity(0.9);
        colors.button_primary_active = palette.solid.opacity(0.8);
        colors.button_primary_foreground = palette.on_solid;
        colors.secondary = palette.panel;
        colors.secondary_hover = palette.border;
        colors.secondary_active = palette.border;
        colors.secondary_foreground = palette.text;
        let darker = |by: f32| Hsla {
            l: palette.red_solid.l * by,
            ..palette.red_solid
        };
        colors.danger = palette.red;
        colors.button_danger = palette.red_solid;
        colors.button_danger_hover = darker(0.92);
        colors.button_danger_active = darker(0.84);
        colors.button_danger_foreground = palette.on_solid;
        colors.popover = palette.bg;
        colors.popover_foreground = palette.text;
        colors.accent = palette.panel;
        colors.accent_foreground = palette.text;
        colors.list_active = palette.panel;
        colors.list_hover = palette.panel;
    });
    cx.set_global(palette);
    cx.refresh_windows();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earlier_themes_keep_their_brightness() {
        let parse = |name| Preference::parse(Some(name));
        assert_eq!(parse("Light"), Preference::Light);
        assert_eq!(parse("Midnight"), Preference::Dark);
        assert_eq!(parse("Ocean"), Preference::System);
        assert_eq!(Preference::parse(None), Preference::System);
        for preference in Preference::ALL {
            assert_eq!(parse(preference.key()), preference);
        }
    }

    #[test]
    fn text_colors_meet_wcag_aa() {
        fn luminance(color: Hsla) -> f32 {
            let rgb = color.to_rgb();
            let linear = |c: f32| {
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(rgb.r) + 0.7152 * linear(rgb.g) + 0.0722 * linear(rgb.b)
        }
        fn contrast(a: Hsla, b: Hsla) -> f32 {
            let (a, b) = (luminance(a), luminance(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        }
        for dark in [false, true] {
            let p = Palette::new(dark);
            for (name, text, surface) in [
                ("text/panel", p.text, p.panel),
                ("muted/bg", p.muted, p.bg),
                ("muted/panel", p.muted, p.panel),
                ("blue/bg", p.blue, p.bg),
                ("red/bg", p.red_text, p.bg),
                ("on solid", p.on_solid, p.solid),
                ("on red", p.on_solid, p.red_solid),
            ] {
                let ratio = contrast(text, surface);
                assert!(ratio >= 4.5, "{name} dark={dark}: {ratio}");
            }
        }
    }
}
