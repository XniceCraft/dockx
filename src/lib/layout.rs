use gpui_kit::{Bounds, Pixels, Point, Size, point, size};

use crate::ffi::window::HitRegion;
use crate::theme::tokens::{self, radius, space};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DockScreen {
    pub monitor: Bounds<Pixels>,
    pub work: Bounds<Pixels>,
}

#[derive(Debug, Clone, Copy)]
pub struct DockLayout {
    pub pill_height: Pixels,
    pub window_size: Size<Pixels>,
    pub origin: Point<Pixels>,
    pub list_height: Pixels,
    pub scrollable: bool,
}

impl DockLayout {
    pub fn bounds(self) -> Bounds<Pixels> {
        Bounds::new(self.origin, self.window_size)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct DockMetrics {
    tile: Pixels,
    gap: Pixels,
    padding: Pixels,
    dock_width: Pixels,
    margin: Pixels,
    edge_offset: Pixels,
    pill_radius: Pixels,
    tooltip_area: Pixels,
}

impl DockMetrics {
    pub fn from_tokens() -> Self {
        let rem = tokens::rem_size();
        Self {
            tile: space::tile().to_pixels(rem),
            gap: space::sm().to_pixels(rem),
            padding: space::sm().to_pixels(rem),
            dock_width: space::dock_width().to_pixels(rem),
            margin: space::shadow_margin().to_pixels(rem),
            edge_offset: space::edge_offset().to_pixels(rem),
            pill_radius: radius::dock(),
            tooltip_area: space::sm().to_pixels(rem) + space::tooltip_max_width().to_pixels(rem),
        }
    }

    pub fn tile(self) -> Pixels {
        self.tile
    }

    pub fn gap(self) -> Pixels {
        self.gap
    }

    pub fn padding(self) -> Pixels {
        self.padding
    }

    pub fn dock_width(self) -> Pixels {
        self.dock_width
    }

    pub fn margin(self) -> Pixels {
        self.margin
    }

    pub fn overlay_left(self) -> Pixels {
        self.margin + self.dock_width + self.gap
    }

    pub fn list_top(self) -> Pixels {
        self.margin + self.padding
    }

    pub fn tooltip_top(self, index: usize) -> Pixels {
        let index = u16::try_from(index).map_or(f32::from(u16::MAX), f32::from);
        self.padding + (self.tile + self.gap) * index
    }

    pub fn overlay_top(self, index: usize) -> Pixels {
        self.margin + self.tooltip_top(index)
    }

    fn window_width(self) -> Pixels {
        self.margin + self.dock_width + self.tooltip_area + self.margin
    }

    pub fn slide_distance(self) -> Pixels {
        self.margin + self.dock_width
    }

    pub fn layout(self, app_count: usize, screen: DockScreen) -> DockLayout {
        let count = u16::try_from(app_count.max(1)).map_or(f32::from(u16::MAX), f32::from);
        let raw_height = self.tile * count + self.gap * (count - 1.0) + self.padding * 2.0;
        let max_height = screen.work.size.height * tokens::MAX_DOCK_HEIGHT_RATIO;
        let scrollable = raw_height > max_height;
        let pill_height = if scrollable { max_height } else { raw_height };
        let list_height = pill_height - self.padding * 2.0;
        let window_size = size(self.window_width(), pill_height + self.margin * 2.0);
        let origin = point(
            screen.monitor.origin.x + self.edge_offset - self.margin,
            screen.work.origin.y + (screen.work.size.height - pill_height) * 0.5 - self.margin,
        );
        DockLayout {
            pill_height,
            window_size,
            origin,
            list_height,
            scrollable,
        }
    }

    pub fn hit_region(self, pill_height: Pixels, scale_factor: f32) -> HitRegion {
        HitRegion {
            logical_window_width: f32::from(self.window_width()),
            logical_window_height: f32::from(pill_height + self.margin * 2.0),
            logical_pill_left: f32::from(self.margin),
            logical_pill_top: f32::from(self.margin),
            logical_pill_right: f32::from(self.margin + self.dock_width),
            logical_pill_bottom: f32::from(self.margin + pill_height),
            corner_radius: f32::from(self.pill_radius),
            scale_factor,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(height: f32) -> DockScreen {
        let bounds = Bounds::new(
            point(Pixels::from(0.0), Pixels::from(0.0)),
            size(Pixels::from(1440.0), Pixels::from(height)),
        );
        DockScreen {
            monitor: bounds,
            work: bounds,
        }
    }

    #[test]
    fn dock_height_matches_design_formula() {
        let metrics = DockMetrics::from_tokens();
        let layout = metrics.layout(3, screen(900.0));
        assert_eq!(f32::from(layout.pill_height), 176.0);
        assert_eq!(f32::from(layout.list_height), 160.0);
        assert!(!layout.scrollable);
    }

    #[test]
    fn empty_dock_uses_single_tile_height() {
        let metrics = DockMetrics::from_tokens();
        let layout = metrics.layout(0, screen(900.0));
        assert_eq!(f32::from(layout.pill_height), 64.0);
    }

    #[test]
    fn caps_dock_height_and_scrolls() {
        let metrics = DockMetrics::from_tokens();
        let layout = metrics.layout(30, screen(900.0));
        assert_eq!(f32::from(layout.pill_height), 720.0);
        assert!(layout.scrollable);
    }

    #[test]
    fn positions_on_selected_monitor_work_area() {
        let metrics = DockMetrics::from_tokens();
        let screen = DockScreen {
            monitor: Bounds::new(
                point(Pixels::from(1920.0), Pixels::from(0.0)),
                size(Pixels::from(1920.0), Pixels::from(1080.0)),
            ),
            work: Bounds::new(
                point(Pixels::from(1920.0), Pixels::from(40.0)),
                size(Pixels::from(1920.0), Pixels::from(1000.0)),
            ),
        };
        let layout = metrics.layout(3, screen);
        assert_eq!(f32::from(layout.origin.x), 1900.0);
        assert_eq!(f32::from(layout.origin.y), 420.0);
    }
}
