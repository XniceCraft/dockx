use std::rc::Rc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::{App, ElementId, IntoElement, RenderOnce, SharedString, Window};

pub type ChangeCallback = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct AppSwitch {
    id: ElementId,
    checked: bool,
    accessibility_label: SharedString,
    on_change: Option<ChangeCallback>,
}

impl AppSwitch {
    pub fn new(
        id: impl Into<ElementId>,
        accessibility_label: impl Into<SharedString>,
        checked: bool,
    ) -> Self {
        Self {
            id: id.into(),
            checked,
            accessibility_label: accessibility_label.into(),
            on_change: None,
        }
    }

    #[must_use]
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for AppSwitch {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let switch = Switch::new(self.id)
            .checked(self.checked)
            .accessibility_label(self.accessibility_label)
            .color(cx.theme().primary);
        if let Some(on_change) = self.on_change {
            switch.on_change(move |next, window, cx| on_change(next, window, cx))
        } else {
            switch
        }
    }
}
