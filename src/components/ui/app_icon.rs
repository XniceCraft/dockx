use std::sync::Arc;

use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::{App, IntoElement, Pixels, RenderImage, RenderOnce, Window, img};

use crate::theme::tokens::MISSING_ICON_OPACITY;

const GENERIC_APP_ICON: &str = "icons/generic-app.svg";

#[derive(IntoElement)]
pub struct AppIcon {
    icon: Option<Arc<RenderImage>>,
    size: Pixels,
    missing: bool,
}

impl AppIcon {
    pub fn new(icon: Option<Arc<RenderImage>>, size: Pixels) -> Self {
        Self {
            icon,
            size,
            missing: false,
        }
    }

    #[must_use]
    pub fn missing(mut self, missing: bool) -> Self {
        self.missing = missing;
        self
    }
}

impl RenderOnce for AppIcon {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        match self.icon {
            Some(icon) => img(icon)
                .size(self.size)
                .when(self.missing, |image| image.opacity(MISSING_ICON_OPACITY))
                .into_any_element(),
            None => Icon::default()
                .path(GENERIC_APP_ICON)
                .size(self.size)
                .text_color(cx.theme().foreground)
                .when(self.missing, |icon| icon.opacity(MISSING_ICON_OPACITY))
                .into_any_element(),
        }
    }
}
