use gpui_kit::component::{Theme, ThemeColor, ThemeMode};
use gpui_kit::{App, Subscription, Window};

use crate::theme::Mode;
use crate::theme::tokens::{self, AppTokens};

pub fn observe_appearance(window: &mut Window) -> Subscription {
    window.observe_window_appearance(|window, cx| {
        apply(Mode::from(window.appearance()), cx);
        window.refresh();
    })
}

pub fn apply(mode: Mode, cx: &mut App) {
    let semantic = match mode {
        Mode::Light => tokens::light(),
        Mode::Dark => tokens::dark(),
    };
    let app_tokens = tokens::app(mode, &semantic);

    Theme::change(ThemeMode::from(mode), None, cx);
    Theme::update(cx, |theme| {
        let mut colors = if mode.is_dark() {
            *ThemeColor::dark()
        } else {
            *ThemeColor::light()
        };
        colors.background = semantic.background;
        colors.foreground = semantic.foreground;
        colors.popover = semantic.popover;
        colors.popover_foreground = semantic.popover_foreground;
        colors.muted = semantic.muted;
        colors.muted_foreground = semantic.muted_foreground;
        colors.accent = semantic.accent;
        colors.accent_foreground = semantic.foreground;
        colors.border = semantic.border;
        colors.input = semantic.border;
        colors.ring = semantic.ring;
        colors.danger = semantic.destructive;
        colors.primary = semantic.primary;
        colors.primary_foreground = semantic.primary_foreground;
        colors.primary_hover = semantic.primary_hover;
        colors.primary_active = semantic.primary_active;
        colors.button_primary = semantic.primary;
        colors.button_primary_foreground = semantic.primary_foreground;
        colors.button_primary_hover = semantic.primary_hover;
        colors.button_primary_active = semantic.primary_active;
        colors.secondary = semantic.secondary;
        colors.secondary_foreground = semantic.secondary_foreground;
        colors.secondary_hover = semantic.secondary_hover;
        colors.secondary_active = semantic.secondary_active;
        colors.button = semantic.secondary;
        colors.button_foreground = semantic.foreground;
        colors.button_hover = semantic.secondary_hover;
        colors.button_active = semantic.secondary_active;
        colors.button_secondary = semantic.secondary;
        colors.button_secondary_foreground = semantic.secondary_foreground;
        colors.button_secondary_hover = semantic.secondary_hover;
        colors.button_secondary_active = semantic.secondary_active;
        colors.switch = semantic.switch;
        colors.switch_thumb = semantic.switch_thumb;
        colors.group_box = app_tokens.card;
        colors.group_box_foreground = semantic.foreground;
        theme.colors = colors;
        theme.radius = tokens::radius::lg();
        theme.radius_lg = tokens::radius::card();
        theme.font_family = tokens::FONT_FAMILY.into();
        theme.font_size = tokens::rem_size();
    });

    cx.set_global::<AppTokens>(app_tokens);
}
