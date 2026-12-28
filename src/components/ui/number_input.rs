use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{InputState, NumberInput};
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, IntoElement, Pixels, RenderOnce, SharedString, Window, div};

use crate::theme::tokens::layout_size;

#[derive(IntoElement)]
pub struct AppNumberInput {
    state: Entity<InputState>,
    accessibility_label: SharedString,
    suffix: Option<SharedString>,
    width: Pixels,
}

impl AppNumberInput {
    pub fn new(state: &Entity<InputState>, accessibility_label: impl Into<SharedString>) -> Self {
        Self {
            state: state.clone(),
            accessibility_label: accessibility_label.into(),
            suffix: None,
            width: layout_size::settings_number_input_width(),
        }
    }

    #[must_use]
    pub fn suffix(mut self, suffix: impl Into<SharedString>) -> Self {
        self.suffix = Some(suffix.into());
        self
    }

    #[must_use]
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }
}

impl RenderOnce for AppNumberInput {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let number_input = NumberInput::new(&self.state)
            .accessibility_label(self.accessibility_label)
            .when_some(self.suffix, |number, suffix| {
                number.suffix(div().text_color(muted).child(suffix))
            });
        div().w(self.width).child(number_input)
    }
}
