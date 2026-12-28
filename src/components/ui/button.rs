use std::rc::Rc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, ElementId, IntoElement, RenderOnce, SharedString, Window};

use crate::theme::tokens::{AppTokens, radius};

pub type ClickCallback = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Outline,
    Ghost,
    Danger,
}

#[derive(IntoElement)]
pub struct AppButton {
    id: ElementId,
    label: SharedString,
    variant: ButtonVariant,
    compact: bool,
    on_click: Option<ClickCallback>,
}

impl AppButton {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            variant: ButtonVariant::Outline,
            compact: false,
            on_click: None,
        }
    }

    #[must_use]
    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    #[must_use]
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    #[must_use]
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for AppButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let app_tokens = *cx.global::<AppTokens>();
        let foreground = cx.theme().foreground;
        let border = cx.theme().border;
        let button = match self.variant {
            ButtonVariant::Primary => Button::new(self.id).primary(),
            ButtonVariant::Outline => Button::new(self.id).outline(),
            ButtonVariant::Ghost => Button::new(self.id).ghost(),
            ButtonVariant::Danger => Button::new(self.id).danger(),
        }
        .label(self.label)
        .rounded(radius::lg());
        let button = match self.variant {
            ButtonVariant::Primary => button,
            ButtonVariant::Outline => button
                .bg(app_tokens.card)
                .border_color(border)
                .text_color(foreground),
            ButtonVariant::Ghost => button.text_color(cx.theme().muted_foreground),
            ButtonVariant::Danger => button.text_color(cx.theme().danger),
        };
        let button = if self.compact {
            button.compact()
        } else {
            button
        };
        if let Some(on_click) = self.on_click {
            button.on_click(move |event, window, cx| on_click(event, window, cx))
        } else {
            button
        }
    }
}
