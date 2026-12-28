use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::select::{SearchableVec, Select, SelectState};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ElementId, Entity, IntoElement, Pixels, RenderOnce, SharedString, Window, div,
};

use crate::theme::tokens::{layout_size, radius};

pub type AppSelectState = SelectState<SearchableVec<String>>;

#[derive(IntoElement)]
pub struct AppSelect {
    id: ElementId,
    state: Entity<AppSelectState>,
    placeholder: SharedString,
    accessibility_label: SharedString,
    width: Option<Pixels>,
}

impl AppSelect {
    pub fn new(id: impl Into<ElementId>, state: &Entity<AppSelectState>) -> Self {
        Self {
            id: id.into(),
            state: state.clone(),
            placeholder: SharedString::from("Select"),
            accessibility_label: SharedString::from("Select"),
            width: None,
        }
    }

    #[must_use]
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    #[must_use]
    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessibility_label = label.into();
        self
    }

    #[must_use]
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }
}

impl RenderOnce for AppSelect {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let select = Select::new(&self.state)
            .id(self.id)
            .placeholder(self.placeholder)
            .accessibility_label(self.accessibility_label)
            .bg(cx.theme().popover)
            .text_color(cx.theme().foreground)
            .border_color(cx.theme().border)
            .rounded(radius::lg())
            .h(layout_size::control_height());
        let mut container = div().child(select);
        if let Some(width) = self.width {
            container = container.w(width);
        }
        container
    }
}
