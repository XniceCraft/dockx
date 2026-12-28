use std::rc::Rc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Hsla, Pixels, RenderOnce, Window, div};

use crate::theme::tokens::{
    AppTokens, border_width, font_size, font_weight, radius, shadow, space,
};

type ActionCallback = Rc<dyn Fn(ContextMenuAction, &mut Window, &mut App)>;
type DismissCallback = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextMenuAction {
    Open,
    OpenFileLocation,
    Remove,
}

pub fn menu_size(rem: Pixels) -> (Pixels, Pixels) {
    let width = space::context_menu_min_width().to_pixels(rem);
    let height = space::xs().to_pixels(rem) * 2.0
        + space::menu_item_height().to_pixels(rem) * 3.0
        + border_width::hairline();
    (width, height)
}

#[derive(IntoElement)]
pub struct ContextMenu {
    on_action: ActionCallback,
    on_dismiss: Option<DismissCallback>,
}

impl ContextMenu {
    pub fn new(on_action: impl Fn(ContextMenuAction, &mut Window, &mut App) + 'static) -> Self {
        Self {
            on_action: Rc::new(on_action),
            on_dismiss: None,
        }
    }

    #[must_use]
    pub fn on_dismiss(mut self, callback: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(callback));
        self
    }
}

impl RenderOnce for ContextMenu {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let app_tokens = *cx.global::<AppTokens>();
        let foreground = cx.theme().popover_foreground;
        let destructive = cx.theme().danger;
        let accent = cx.theme().accent;
        let border = cx.theme().border;
        let item = |label: &'static str,
                    id: &'static str,
                    action: ContextMenuAction,
                    color: Hsla|
         -> AnyElement {
            let callback = self.on_action.clone();
            div()
                .id(id)
                .h(space::menu_item_height())
                .pl(space::sm())
                .pr(space::sm())
                .rounded(radius::sm())
                .flex()
                .items_center()
                .text_size(font_size::sm())
                .line_height(font_size::line_sm())
                .font_weight(font_weight::regular())
                .text_color(color)
                .hover(move |style| style.bg(accent))
                .on_click(move |_, window, cx| callback(action, window, cx))
                .child(label)
                .into_any_element()
        };

        let mut menu = div()
            .id("dock-context-menu")
            .min_w(space::context_menu_min_width())
            .p(space::xs())
            .flex()
            .flex_col()
            .rounded(radius::lg())
            .border_1()
            .border_color(border)
            .bg(cx.theme().popover)
            .text_color(foreground)
            .shadow(shadow::md(app_tokens.shadow_color))
            .child(item(
                "Open",
                "dock-context-open",
                ContextMenuAction::Open,
                foreground,
            ))
            .child(item(
                "Open file location",
                "dock-context-open-location",
                ContextMenuAction::OpenFileLocation,
                foreground,
            ))
            .child(div().h(border_width::hairline()).w_full().bg(border))
            .child(item(
                "Remove",
                "dock-context-remove",
                ContextMenuAction::Remove,
                destructive,
            ));

        if let Some(on_dismiss) = self.on_dismiss {
            menu = menu.on_mouse_down_out(move |_, window, cx| on_dismiss(window, cx));
        }
        menu
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tokens;

    #[test]
    fn menu_size_matches_design_tokens() {
        let rem = tokens::rem_size();
        let (width, height) = menu_size(rem);
        assert_eq!(f32::from(width), 160.0);
        assert_eq!(f32::from(height), 105.0);
    }
}
