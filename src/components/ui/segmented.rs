use std::rc::Rc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, IntoElement, RenderOnce, SharedString, Window, div};

use crate::theme::tokens::{AppTokens, font_size, font_weight, layout_size, radius, space};

pub type SegmentedChangeCallback<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct AppSegmentedControl<T: Copy + PartialEq + 'static> {
    id: SharedString,
    selected: T,
    options: Vec<(T, SharedString)>,
    on_change: Option<SegmentedChangeCallback<T>>,
}

impl<T: Copy + PartialEq + 'static> AppSegmentedControl<T> {
    pub fn new(
        id: impl Into<SharedString>,
        selected: T,
        options: impl IntoIterator<Item = (T, SharedString)>,
    ) -> Self {
        Self {
            id: id.into(),
            selected,
            options: options.into_iter().collect(),
            on_change: None,
        }
    }

    #[must_use]
    pub fn on_change(mut self, handler: impl Fn(T, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl<T: Copy + PartialEq + 'static> RenderOnce for AppSegmentedControl<T> {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let app_tokens = *cx.global::<AppTokens>();
        let foreground = cx.theme().foreground;
        let muted_foreground = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let transparent = cx.theme().transparent;
        let Self {
            id,
            selected,
            options,
            on_change,
        } = self;
        let mut container = div()
            .flex()
            .items_center()
            .gap(space::xs())
            .p(space::xs())
            .rounded(radius::lg())
            .bg(app_tokens.segmented);
        for (index, (value, label)) in options.into_iter().enumerate() {
            let is_selected = value == selected;
            let element_id =
                ElementId::NamedInteger(id.clone(), u64::try_from(index).unwrap_or(u64::MAX));
            let on_change = on_change.clone();
            let segment = div()
                .id(element_id)
                .h(layout_size::segmented_height())
                .pl(space::md())
                .pr(space::md())
                .flex()
                .items_center()
                .justify_center()
                .rounded(radius::md())
                .border_1()
                .border_color(if is_selected { border } else { transparent })
                .text_size(font_size::sm())
                .line_height(font_size::line_sm())
                .font_weight(if is_selected {
                    font_weight::medium()
                } else {
                    font_weight::regular()
                })
                .text_color(if is_selected {
                    foreground
                } else {
                    muted_foreground
                })
                .when(is_selected, |element| {
                    element.bg(app_tokens.segmented_selected)
                })
                .hover(move |style| style.text_color(foreground))
                .on_click(move |_, window, cx| {
                    if let Some(on_change) = &on_change {
                        on_change(value, window, cx);
                    }
                })
                .child(label);
            container = container.child(segment);
        }
        container
    }
}
