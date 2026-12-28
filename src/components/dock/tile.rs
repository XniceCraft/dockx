use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::{ActiveTheme as _, Icon, IconName};
use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, ClickEvent, Context, Div, ElementId, Hsla,
    IntoElement, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Render, RenderImage,
    RenderOnce, SharedString, Styled, Window, div,
};

use crate::components::ui::app_icon::AppIcon;
use crate::theme::tokens::{
    self, AppTokens, DRAGGING_OPACITY, duration, easing, radius, scale, shadow, space,
};

type HoverCallback = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
type MouseDownCallback = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;
type MouseUpCallback = Rc<dyn Fn(&MouseUpEvent, &mut Window, &mut App)>;
type ClickCallback = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileDrag {
    pub from: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileMotion {
    pub from: f32,
    pub to: f32,
    pub duration: Duration,
    pub id: u64,
}

impl Default for TileMotion {
    fn default() -> Self {
        Self {
            from: scale::rest(),
            to: scale::rest(),
            duration: duration::tile_hover(),
            id: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileKind {
    App { missing: bool },
    Empty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TileIndicator {
    #[default]
    None,
    Running,
    Focused,
}

#[derive(IntoElement)]
pub struct DockTile {
    id: SharedString,
    label: SharedString,
    kind: TileKind,
    indicator: TileIndicator,
    icon: Option<Arc<RenderImage>>,
    main_color: Option<Hsla>,
    hovered: bool,
    pressed: bool,
    dragging: bool,
    motion: TileMotion,
    drag_from: Option<usize>,
    on_hover: Option<HoverCallback>,
    on_mouse_down: Option<MouseDownCallback>,
    on_right_mouse_down: Option<MouseDownCallback>,
    on_mouse_up: Option<MouseUpCallback>,
    on_click: Option<ClickCallback>,
}

impl DockTile {
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        kind: TileKind,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            kind,
            indicator: TileIndicator::None,
            icon: None,
            main_color: None,
            hovered: false,
            pressed: false,
            dragging: false,
            motion: TileMotion::default(),
            drag_from: None,
            on_hover: None,
            on_mouse_down: None,
            on_right_mouse_down: None,
            on_mouse_up: None,
            on_click: None,
        }
    }

    #[must_use]
    pub fn indicator(mut self, indicator: TileIndicator) -> Self {
        self.indicator = indicator;
        self
    }

    #[must_use]
    pub fn icon(mut self, icon: Option<Arc<RenderImage>>) -> Self {
        self.icon = icon;
        self
    }

    #[must_use]
    pub fn main_color(mut self, main_color: Option<Hsla>) -> Self {
        self.main_color = main_color;
        self
    }

    #[must_use]
    pub fn hovered(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }

    #[must_use]
    pub fn pressed(mut self, pressed: bool) -> Self {
        self.pressed = pressed;
        self
    }

    #[must_use]
    pub fn motion(mut self, motion: TileMotion) -> Self {
        self.motion = motion;
        self
    }

    #[must_use]
    pub fn dragging(mut self, dragging: bool) -> Self {
        self.dragging = dragging;
        self
    }

    #[must_use]
    pub fn drag_from(mut self, from: usize) -> Self {
        self.drag_from = Some(from);
        self
    }

    #[must_use]
    pub fn on_hover(mut self, callback: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_mouse_down(
        mut self,
        callback: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_mouse_down = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_right_mouse_down(
        mut self,
        callback: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_right_mouse_down = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_mouse_up(
        mut self,
        callback: impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_mouse_up = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_click(
        mut self,
        callback: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(callback));
        self
    }
}

impl RenderOnce for DockTile {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let rem = tokens::rem_size();
        let tile_size = space::tile().to_pixels(rem);
        let icon_size = space::icon().to_pixels(rem);
        let motion = self.motion;
        let app_tokens = *cx.global::<AppTokens>();
        let preview_label = self.label.clone();
        let preview_kind = self.kind;
        let preview_indicator = self.indicator;
        let preview_icon = self.icon.clone();
        let preview_color = self.main_color;

        let inner = tile_inner(&self, tile_size, icon_size, app_tokens, cx);
        let inner = inner.when(self.dragging, |element| {
            element.shadow(shadow::md(app_tokens.shadow_color))
        });

        let animated = inner.with_animation(
            ElementId::NamedInteger("dock-tile-scale".into(), motion.id),
            Animation::new(motion.duration).with_easing(easing::ease_out),
            move |element, delta| {
                let factor = motion.from + (motion.to - motion.from) * delta;
                element.size(tile_size * factor)
            },
        );

        let mut tile = div()
            .id(self.id)
            .role(gpui_kit::Role::Button)
            .aria_label(self.label)
            .relative()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .size(tile_size)
            .when(matches!(self.kind, TileKind::App { .. }), |element| {
                element.cursor_pointer()
            })
            .when(self.dragging, |element| element.opacity(DRAGGING_OPACITY))
            .child(animated);

        if let Some(indicator) =
            indicator_element(self.indicator, tile_size, rem, app_tokens.indicator)
        {
            tile = tile.child(indicator);
        }

        if let Some(callback) = self.on_hover {
            tile = tile.on_hover(move |hovered, window, cx| callback(hovered, window, cx));
        }
        if let Some(callback) = self.on_mouse_down {
            tile = tile.on_mouse_down(MouseButton::Left, move |event, window, cx| {
                callback(event, window, cx);
            });
        }
        if let Some(callback) = self.on_right_mouse_down {
            tile = tile.on_mouse_down(MouseButton::Right, move |event, window, cx| {
                callback(event, window, cx);
            });
        }
        if let Some(callback) = self.on_mouse_up {
            let released_out = callback.clone();
            tile = tile
                .on_mouse_up(MouseButton::Left, move |event, window, cx| {
                    callback(event, window, cx);
                })
                .on_mouse_up_out(MouseButton::Left, move |event, window, cx| {
                    released_out(event, window, cx);
                });
        }
        if let Some(callback) = self.on_click {
            tile = tile.on_click(move |event, window, cx| callback(event, window, cx));
        }
        if let Some(from) = self.drag_from {
            tile = tile.on_drag(TileDrag { from }, move |_, _, _, cx| {
                let label = preview_label.clone();
                let icon = preview_icon.clone();
                cx.new(|_| TileDragPreview {
                    label,
                    kind: preview_kind,
                    indicator: preview_indicator,
                    icon,
                    main_color: preview_color,
                })
            });
        }

        tile
    }
}

fn tile_inner(
    tile: &DockTile,
    tile_size: Pixels,
    icon_size: Pixels,
    app_tokens: AppTokens,
    cx: &mut App,
) -> Div {
    match tile.kind {
        TileKind::Empty => {
            let hovered = tile.hovered || tile.pressed;
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(tile_size)
                .rounded(radius::tile())
                .border_1()
                .border_dashed()
                .border_color(cx.theme().border)
                .when(hovered, |element| element.bg(cx.theme().muted))
                .child(
                    Icon::new(IconName::Plus)
                        .size(icon_size)
                        .text_color(cx.theme().muted_foreground),
                )
        }
        TileKind::App { missing } => {
            let background = if missing {
                cx.theme().muted
            } else if let Some(color) = tile.main_color {
                let alpha = if tile.pressed {
                    app_tokens.tile_tint.pressed
                } else if tile.hovered {
                    app_tokens.tile_tint.hover
                } else {
                    app_tokens.tile_tint.rest
                };
                color.opacity(alpha)
            } else {
                cx.theme().muted
            };
            let icon = AppIcon::new(tile.icon.clone(), icon_size).missing(missing);
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(tile_size)
                .rounded(radius::tile())
                .bg(background)
                .child(icon)
        }
    }
}

pub struct TileDragPreview {
    label: SharedString,
    kind: TileKind,
    indicator: TileIndicator,
    icon: Option<Arc<RenderImage>>,
    main_color: Option<Hsla>,
}

impl Render for TileDragPreview {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        DockTile::new("dock-drag-preview", self.label.clone(), self.kind)
            .indicator(self.indicator)
            .icon(self.icon.clone())
            .main_color(self.main_color)
            .dragging(true)
    }
}

fn indicator_element(
    indicator: TileIndicator,
    tile_size: Pixels,
    rem: Pixels,
    color: Hsla,
) -> Option<AnyElement> {
    let (width, height) = match indicator {
        TileIndicator::None => return None,
        TileIndicator::Running => (
            space::indicator_width().to_pixels(rem),
            space::indicator_width().to_pixels(rem),
        ),
        TileIndicator::Focused => (
            space::indicator_width().to_pixels(rem),
            space::indicator_height().to_pixels(rem),
        ),
    };
    let padding = f32::from(space::sm().to_pixels(rem));
    let left = Pixels::from(-(padding + f32::from(width)) / 2.0);
    let top = Pixels::from((f32::from(tile_size) - f32::from(height)) / 2.0);
    Some(
        div()
            .absolute()
            .left(left)
            .top(top)
            .w(width)
            .h(height)
            .rounded(radius::full())
            .bg(color)
            .into_any_element(),
    )
}
