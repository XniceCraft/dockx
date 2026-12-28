use gpui_kit::{Global, Hsla, Pixels, px};

use crate::theme::Mode;

pub const FONT_FAMILY: &str = "Geist";
pub const MISSING_ICON_OPACITY: f32 = 0.40;
pub const DRAGGING_OPACITY: f32 = 0.80;
pub const MAX_DOCK_HEIGHT_RATIO: f32 = 0.80;
pub const EDGE_TRIGGER_WIDTH: i32 = 4;

pub fn rem_size() -> Pixels {
    px(16.0)
}

mod palette {
    use gpui_kit::{Hsla, hsla};

    pub fn white() -> Hsla {
        hsla(0.0, 0.0, 1.0, 1.0)
    }

    pub fn black() -> Hsla {
        hsla(0.0, 0.0, 0.0, 1.0)
    }

    pub fn zinc_50() -> Hsla {
        hsla(0.0, 0.0, 0.9804, 1.0)
    }

    pub fn zinc_100() -> Hsla {
        hsla(0.6667, 0.0476, 0.9588, 1.0)
    }

    pub fn zinc_200() -> Hsla {
        hsla(0.6667, 0.0588, 0.9000, 1.0)
    }

    pub fn zinc_300() -> Hsla {
        hsla(0.6667, 0.0588, 0.8392, 1.0)
    }

    pub fn zinc_400() -> Hsla {
        hsla(0.6667, 0.0503, 0.6490, 1.0)
    }

    pub fn zinc_500() -> Hsla {
        hsla(0.6667, 0.0383, 0.4608, 1.0)
    }

    pub fn zinc_700() -> Hsla {
        hsla(0.6667, 0.0526, 0.2608, 1.0)
    }

    pub fn zinc_800() -> Hsla {
        hsla(0.6667, 0.0370, 0.1588, 1.0)
    }

    pub fn zinc_900() -> Hsla {
        hsla(0.6667, 0.0588, 0.1000, 1.0)
    }

    pub fn zinc_950() -> Hsla {
        hsla(0.6667, 0.1000, 0.0392, 1.0)
    }

    pub fn blue_400() -> Hsla {
        hsla(0.5920, 0.9390, 0.6784, 1.0)
    }

    pub fn blue_500() -> Hsla {
        hsla(0.6034, 0.9122, 0.5980, 1.0)
    }

    pub fn blue_600() -> Hsla {
        hsla(0.6145, 0.8320, 0.5333, 1.0)
    }

    pub fn blue_700() -> Hsla {
        hsla(0.6230, 0.7633, 0.4804, 1.0)
    }

    pub fn blue_800() -> Hsla {
        hsla(0.6275, 0.7073, 0.4020, 1.0)
    }

    pub fn red_400() -> Hsla {
        hsla(0.0, 0.9060, 0.7078, 1.0)
    }

    pub fn red_600() -> Hsla {
        hsla(0.0, 0.7222, 0.5059, 1.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Semantic {
    pub background: Hsla,
    pub foreground: Hsla,
    pub popover: Hsla,
    pub popover_foreground: Hsla,
    pub muted: Hsla,
    pub muted_foreground: Hsla,
    pub accent: Hsla,
    pub border: Hsla,
    pub ring: Hsla,
    pub indicator: Hsla,
    pub destructive: Hsla,
    pub primary: Hsla,
    pub primary_foreground: Hsla,
    pub primary_hover: Hsla,
    pub primary_active: Hsla,
    pub secondary: Hsla,
    pub secondary_foreground: Hsla,
    pub secondary_hover: Hsla,
    pub secondary_active: Hsla,
    pub switch: Hsla,
    pub switch_thumb: Hsla,
}

pub fn light() -> Semantic {
    Semantic {
        background: palette::white().alpha(0.72),
        foreground: palette::zinc_950(),
        popover: palette::white(),
        popover_foreground: palette::zinc_950(),
        muted: palette::zinc_100(),
        muted_foreground: palette::zinc_500(),
        accent: palette::zinc_100(),
        border: palette::black().alpha(0.10),
        ring: palette::blue_500(),
        indicator: palette::zinc_700(),
        destructive: palette::red_600(),
        primary: palette::blue_600(),
        primary_foreground: palette::white(),
        primary_hover: palette::blue_700(),
        primary_active: palette::blue_800(),
        secondary: palette::zinc_100(),
        secondary_foreground: palette::zinc_900(),
        secondary_hover: palette::zinc_200(),
        secondary_active: palette::zinc_300(),
        switch: palette::zinc_200(),
        switch_thumb: palette::white(),
    }
}

pub fn dark() -> Semantic {
    Semantic {
        background: palette::zinc_900().alpha(0.72),
        foreground: palette::zinc_50(),
        popover: palette::zinc_900(),
        popover_foreground: palette::zinc_50(),
        muted: palette::zinc_800(),
        muted_foreground: palette::zinc_400(),
        accent: palette::zinc_800(),
        border: palette::white().alpha(0.12),
        ring: palette::blue_400(),
        indicator: palette::zinc_200(),
        destructive: palette::red_400(),
        primary: palette::blue_500(),
        primary_foreground: palette::white(),
        primary_hover: palette::blue_400(),
        primary_active: palette::blue_600(),
        secondary: palette::zinc_800(),
        secondary_foreground: palette::zinc_50(),
        secondary_hover: palette::zinc_700(),
        secondary_active: palette::zinc_700(),
        switch: palette::zinc_700(),
        switch_thumb: palette::white(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileTint {
    pub rest: f32,
    pub hover: f32,
    pub pressed: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppTokens {
    pub indicator: Hsla,
    pub tile_tint: TileTint,
    pub glass_highlight: Hsla,
    pub shadow_color: Hsla,
    pub background_solid: Hsla,
    pub window: Hsla,
    pub card: Hsla,
    pub segmented: Hsla,
    pub segmented_selected: Hsla,
}

impl Global for AppTokens {}

pub fn app(mode: Mode, semantic: &Semantic) -> AppTokens {
    match mode {
        Mode::Light => AppTokens {
            indicator: semantic.indicator,
            tile_tint: TileTint {
                rest: 0.20,
                hover: 0.30,
                pressed: 0.38,
            },
            glass_highlight: palette::white().alpha(0.40),
            shadow_color: palette::black().alpha(0.10),
            background_solid: palette::white(),
            window: palette::zinc_50(),
            card: palette::white(),
            segmented: palette::zinc_100(),
            segmented_selected: palette::white(),
        },
        Mode::Dark => AppTokens {
            indicator: semantic.indicator,
            tile_tint: TileTint {
                rest: 0.28,
                hover: 0.38,
                pressed: 0.46,
            },
            glass_highlight: palette::white().alpha(0.08),
            shadow_color: palette::black().alpha(0.10),
            background_solid: palette::zinc_900(),
            window: palette::zinc_900(),
            card: palette::zinc_800(),
            segmented: palette::zinc_900(),
            segmented_selected: palette::zinc_700(),
        },
    }
}

pub mod space {
    use gpui_kit::{Rems, rems};

    pub fn xs() -> Rems {
        rems(0.25)
    }

    pub fn sm() -> Rems {
        rems(0.5)
    }

    pub fn md() -> Rems {
        rems(0.75)
    }

    pub fn lg() -> Rems {
        rems(1.0)
    }

    pub fn xl() -> Rems {
        rems(1.5)
    }

    pub fn xxl() -> Rems {
        rems(2.0)
    }

    pub fn dock_width() -> Rems {
        rems(4.0)
    }

    pub fn tile() -> Rems {
        rems(3.0)
    }

    pub fn icon() -> Rems {
        rems(2.0)
    }

    pub fn indicator_width() -> Rems {
        rems(0.25)
    }

    pub fn indicator_height() -> Rems {
        rems(1.0)
    }

    pub fn edge_offset() -> Rems {
        rems(0.75)
    }

    pub fn shadow_margin() -> Rems {
        rems(2.0)
    }

    pub fn tooltip_padding_y() -> Rems {
        rems(0.375)
    }

    pub fn tooltip_max_width() -> Rems {
        rems(10.0)
    }

    pub fn context_menu_min_width() -> Rems {
        rems(10.0)
    }

    pub fn menu_item_height() -> Rems {
        rems(2.0)
    }

    pub fn control_inset() -> Rems {
        rems(0.25)
    }
}

pub mod radius {
    use gpui_kit::{Pixels, px};

    pub fn sm() -> Pixels {
        px(4.0)
    }

    pub fn md() -> Pixels {
        px(6.0)
    }

    pub fn lg() -> Pixels {
        px(8.0)
    }

    pub fn card() -> Pixels {
        px(12.0)
    }

    pub fn tile() -> Pixels {
        px(16.0)
    }

    pub fn dock() -> Pixels {
        px(24.0)
    }

    pub fn full() -> Pixels {
        px(9999.0)
    }
}

pub mod border_width {
    use gpui_kit::{Pixels, px};

    pub fn hairline() -> Pixels {
        px(1.0)
    }

    pub fn ring() -> Pixels {
        px(2.0)
    }
}

pub mod font_size {
    use gpui_kit::{Rems, rems};

    pub fn xs() -> Rems {
        rems(0.75)
    }

    pub fn sm() -> Rems {
        rems(0.875)
    }

    pub fn base() -> Rems {
        rems(1.0)
    }

    pub fn line_xs() -> Rems {
        rems(1.0)
    }

    pub fn line_sm() -> Rems {
        rems(1.25)
    }
}

pub mod font_weight {
    use gpui_kit::FontWeight;

    pub fn regular() -> FontWeight {
        FontWeight::NORMAL
    }

    pub fn medium() -> FontWeight {
        FontWeight::MEDIUM
    }

    pub fn semibold() -> FontWeight {
        FontWeight::SEMIBOLD
    }

    pub fn bold() -> FontWeight {
        FontWeight::BOLD
    }
}

pub mod duration {
    use std::time::Duration;

    pub fn tile_hover() -> Duration {
        Duration::from_millis(150)
    }

    pub fn tile_press() -> Duration {
        Duration::from_millis(100)
    }

    pub fn tooltip() -> Duration {
        Duration::from_millis(150)
    }

    pub fn tooltip_delay() -> Duration {
        Duration::from_millis(400)
    }

    pub fn dock() -> Duration {
        Duration::from_millis(200)
    }

    pub fn reorder() -> Duration {
        Duration::from_millis(200)
    }

    pub fn running_poll() -> Duration {
        Duration::from_millis(500)
    }

    pub fn auto_hide_poll() -> Duration {
        Duration::from_millis(100)
    }

    pub fn reveal_timeout() -> Duration {
        Duration::from_secs(1)
    }

    pub fn drag_poll() -> Duration {
        Duration::from_millis(16)
    }

    pub fn tray_poll() -> Duration {
        Duration::from_millis(100)
    }
}

pub mod layout_size {
    use gpui_kit::{Pixels, px};

    pub fn settings_window_width() -> Pixels {
        px(768.0)
    }

    pub fn settings_min_width() -> Pixels {
        px(560.0)
    }

    pub fn settings_min_height() -> Pixels {
        px(480.0)
    }

    pub fn control_height() -> Pixels {
        px(36.0)
    }

    pub fn settings_select_width() -> Pixels {
        px(176.0)
    }
    pub fn settings_number_input_width() -> Pixels {
        px(144.0)
    }

    pub fn segmented_height() -> Pixels {
        px(28.0)
    }

    pub fn app_icon_size() -> Pixels {
        px(28.0)
    }
}

pub mod trigger_zone {
    pub fn small_percent() -> i32 {
        20
    }

    pub fn medium_percent() -> i32 {
        40
    }

    pub fn large_percent() -> i32 {
        70
    }
}

pub mod scale {
    pub fn rest() -> f32 {
        1.0
    }

    pub fn hover() -> f32 {
        1.08
    }

    pub fn pressed() -> f32 {
        0.96
    }
}

pub mod easing {
    pub fn ease_out(delta: f32) -> f32 {
        let x = delta.clamp(0.0, 1.0);
        let mut t = x;
        for _ in 0..8 {
            let x_error = 0.4 * t * t * t + 0.6 * t * t - x;
            let slope = 1.2 * t * t + 1.2 * t;
            if slope > f32::EPSILON {
                t = (t - x_error / slope).clamp(0.0, 1.0);
            }
        }
        3.0 * t * t - 2.0 * t * t * t
    }
}

pub mod shadow {
    use gpui_kit::{BoxShadow, Hsla, px};

    pub fn md(color: Hsla) -> Vec<BoxShadow> {
        vec![
            BoxShadow::new(px(0.0), px(4.0), color)
                .blur_radius(px(3.0))
                .spread_radius(px(-1.0)),
            BoxShadow::new(px(0.0), px(2.0), color)
                .blur_radius(px(2.0))
                .spread_radius(px(-2.0)),
        ]
    }

    pub fn lg(color: Hsla) -> Vec<BoxShadow> {
        vec![
            BoxShadow::new(px(0.0), px(10.0), color)
                .blur_radius(px(7.5))
                .spread_radius(px(-3.0)),
            BoxShadow::new(px(0.0), px(4.0), color)
                .blur_radius(px(3.0))
                .spread_radius(px(-4.0)),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_tokens_match_design() {
        let tokens = light();
        assert!((tokens.background.a - 0.72).abs() < f32::EPSILON);
        assert!((tokens.border.a - 0.10).abs() < f32::EPSILON);
        assert_eq!(tokens.indicator, palette::zinc_700());
        assert_eq!(tokens.ring, palette::blue_500());
        assert_eq!(tokens.destructive, palette::red_600());
    }

    #[test]
    fn dark_tokens_match_design() {
        let tokens = dark();
        assert!((tokens.background.a - 0.72).abs() < f32::EPSILON);
        assert!((tokens.border.a - 0.12).abs() < f32::EPSILON);
        assert_eq!(tokens.indicator, palette::zinc_200());
        assert_eq!(tokens.ring, palette::blue_400());
        assert_eq!(tokens.destructive, palette::red_400());
    }

    #[test]
    fn dock_radius_is_concentric_with_tile() {
        assert_eq!(
            radius::dock(),
            radius::tile() + space::sm().to_pixels(rem_size())
        );
    }

    #[test]
    fn indicator_sizes_match_design() {
        let rem = rem_size();
        assert_eq!(space::indicator_width().to_pixels(rem), px(4.0));
        assert_eq!(space::indicator_height().to_pixels(rem), px(16.0));
    }

    #[test]
    fn tile_tint_strengthens_with_interaction() {
        let semantics = light();
        let app_tokens = app(Mode::Light, &semantics);
        assert!(app_tokens.tile_tint.rest < app_tokens.tile_tint.hover);
        assert!(app_tokens.tile_tint.hover < app_tokens.tile_tint.pressed);

        let dark_tokens = app(Mode::Dark, &dark());
        assert!(dark_tokens.tile_tint.rest > app_tokens.tile_tint.rest);
    }
}
