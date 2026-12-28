use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::ElementExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::select::{SearchableVec, SelectEvent, SelectState};
use gpui_kit::component::{ActiveTheme as _, IndexPath, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Div, ElementId, Entity, Hsla, IntoElement, PathPromptOptions, Pixels,
    Render, RenderImage, SharedString, Subscription, Task, Window, div, size,
};

use crate::components::ui::app_icon::AppIcon;
use crate::components::ui::button::{AppButton, ButtonVariant};
use crate::components::ui::number_input::AppNumberInput;
use crate::components::ui::segmented::AppSegmentedControl;
use crate::components::ui::select::{AppSelect, AppSelectState};
use crate::components::ui::switch::AppSwitch;
use crate::config;
use crate::ffi::monitor::{self, MonitorInfo};
use crate::ffi::startup;
use crate::providers::dock_state::{
    DockState, DockStateGlobal, display_name, load_app_icon, normalized_path,
};
use crate::theme::apply::observe_appearance;
use crate::theme::tokens::{
    AppTokens, border_width, font_size, font_weight, layout_size, radius, space,
};
use crate::types::config::{DockBehavior, DockConfig, ExcludedApp, MonitorSelection, TriggerZone};

pub const SETTINGS_WINDOW_TITLE: &str = "Dock Settings";

const HIDE_TIMEOUT_MAX_MS: u32 = 10_000;
const HOVER_TRIGGER_MAX_MS: u32 = 5_000;
const HIDE_TIMEOUT_STEP_MS: f64 = 100.0;
const HOVER_TRIGGER_STEP_MS: f64 = 50.0;

type MonitorSelectState = SelectState<SearchableVec<String>>;
type TimeoutFields = (
    Entity<InputState>,
    Entity<InputState>,
    Subscription,
    Subscription,
);

#[derive(Default)]
struct InitialSize {
    content_height: Cell<Option<Pixels>>,
    footer_height: Cell<Option<Pixels>>,
    applied: Cell<bool>,
}

pub struct SettingsPage {
    state: Entity<DockState>,
    draft: DockConfig,
    excluded_icons: Vec<Option<Arc<RenderImage>>>,
    initial_size: Rc<InitialSize>,
    monitor_options: Vec<(MonitorSelection, String)>,
    monitor_select: Entity<AppSelectState>,
    hide_timeout_input: Entity<InputState>,
    hover_trigger_input: Entity<InputState>,
    _monitor_subscription: Subscription,
    _hide_timeout_subscription: Subscription,
    _hover_trigger_subscription: Subscription,
    _appearance_subscription: Subscription,
    _excluded_icon_task: Option<Task<()>>,
    picker_task: Option<Task<()>>,
}

impl SettingsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = cx.global::<DockStateGlobal>().0.clone();
        let mut draft = state.read(cx).config().clone();
        let monitors = monitor::active_monitors().unwrap_or_else(|error| {
            tracing::warn!(%error, "could not enumerate display monitors");
            Vec::new()
        });
        let monitor_options = monitor_options(&monitors);
        let selected_index = monitor_options
            .iter()
            .position(|(selection, _)| *selection == draft.monitor)
            .unwrap_or(0);
        if let Some((selection, _)) = monitor_options.get(selected_index) {
            draft.monitor = *selection;
        }
        let labels: Vec<String> = monitor_options
            .iter()
            .map(|(_, label)| label.clone())
            .collect();
        let monitor_select = cx.new(|cx| {
            let monitor_state: MonitorSelectState = SelectState::new(
                SearchableVec::new(labels),
                Some(IndexPath::new(selected_index)),
                window,
                cx,
            );
            monitor_state
        });
        let monitor_subscription = cx.subscribe_in(
            &monitor_select,
            window,
            |this, _state, event: &SelectEvent<SearchableVec<String>>, _window, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Some((selection, _)) = this
                        .monitor_options
                        .iter()
                        .find(|(_, option_label)| option_label == label)
                {
                    this.draft.monitor = *selection;
                    cx.notify();
                }
            },
        );
        let (hide_input, trigger_input, hide_sub, trigger_sub) = timeout_fields(window, cx, &draft);
        let appearance_subscription = observe_appearance(window);
        let excluded_icons = draft.excluded_apps.iter().map(|_| None).collect();
        let icon_jobs: Vec<(usize, PathBuf)> = draft
            .excluded_apps
            .iter()
            .enumerate()
            .map(|(index, app)| (index, app.path.clone()))
            .collect();
        let excluded_icon_task = (!icon_jobs.is_empty()).then(|| {
            cx.spawn(async move |this, cx| {
                let icons = cx
                    .background_spawn(async move {
                        icon_jobs
                            .into_iter()
                            .map(|(index, path)| {
                                let icon = load_app_icon(&path);
                                (index, path, icon)
                            })
                            .collect::<Vec<_>>()
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    for (index, path, icon) in icons {
                        if this
                            .draft
                            .excluded_apps
                            .get(index)
                            .is_some_and(|app| app.path == path)
                            && let Some(slot) = this.excluded_icons.get_mut(index)
                        {
                            *slot = icon;
                        }
                    }
                    cx.notify();
                });
            })
        });
        Self {
            state,
            draft,
            excluded_icons,
            initial_size: Rc::new(InitialSize::default()),
            monitor_options,
            monitor_select,
            hide_timeout_input: hide_input,
            hover_trigger_input: trigger_input,
            _monitor_subscription: monitor_subscription,
            _hide_timeout_subscription: hide_sub,
            _hover_trigger_subscription: trigger_sub,
            _appearance_subscription: appearance_subscription,
            _excluded_icon_task: excluded_icon_task,
            picker_task: None,
        }
    }

    fn pick_excluded_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(SharedString::from("Choose an app")),
        });
        self.picker_task = Some(cx.spawn_in(window, async move |this, cx| {
            let paths = match receiver.await {
                Ok(Ok(Some(paths))) => paths,
                Ok(Err(error)) => {
                    tracing::warn!(%error, "could not open the app picker");
                    return;
                }
                Ok(Ok(None)) | Err(_) => return,
            };
            for path in paths {
                if !config::is_exe_path(&path) {
                    let _ = this.update_in(cx, |_this, window, cx| {
                        window.push_notification(
                            Notification::error("Only .exe files can be excluded."),
                            cx,
                        );
                    });
                    continue;
                }
                let icon_path = path.clone();
                let icon = cx
                    .background_spawn(async move { load_app_icon(&icon_path) })
                    .await;
                let _ = this.update_in(cx, |this, _window, cx| {
                    if this.add_excluded_path(&path, icon) {
                        cx.notify();
                    }
                });
            }
        }));
    }

    fn add_excluded_path(&mut self, path: &Path, icon: Option<Arc<RenderImage>>) -> bool {
        let entry = excluded_app_from_path(path);
        let candidate = normalized_path(&entry.path);
        if self
            .draft
            .excluded_apps
            .iter()
            .any(|app| normalized_path(&app.path) == candidate)
        {
            return false;
        }
        self.draft.excluded_apps.push(entry);
        self.excluded_icons.push(icon);
        true
    }

    fn remove_excluded(&mut self, index: usize) {
        if index < self.draft.excluded_apps.len() {
            self.draft.excluded_apps.remove(index);
            self.excluded_icons.remove(index);
        }
    }

    fn reset_to_defaults(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let defaults = DockConfig::default();
        self.draft.monitor = defaults.monitor;
        self.draft.start_at_login = defaults.start_at_login;
        self.draft.trigger_zone = defaults.trigger_zone;
        self.draft.desktop_behavior = defaults.desktop_behavior;
        self.draft.app_open_behavior = defaults.app_open_behavior;
        self.draft.app_maximized_behavior = defaults.app_maximized_behavior;
        self.draft.fullscreen_behavior = defaults.fullscreen_behavior;
        self.draft.hide_timeout_ms = defaults.hide_timeout_ms;
        self.draft.hover_trigger_ms = defaults.hover_trigger_ms;
        self.draft.excluded_apps = defaults.excluded_apps;
        self.excluded_icons.clear();
        self.hide_timeout_input.update(cx, |state, cx| {
            state.set_value(defaults.hide_timeout_ms.to_string(), window, cx);
        });
        self.hover_trigger_input.update(cx, |state, cx| {
            state.set_value(defaults.hover_trigger_ms.to_string(), window, cx);
        });
        let primary_index = self
            .monitor_options
            .iter()
            .position(|(selection, _)| *selection == defaults.monitor)
            .unwrap_or(0);
        self.monitor_select.update(cx, |state, cx| {
            state.set_selected_index(Some(IndexPath::new(primary_index)), window, cx);
        });
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.draft.clone();
        let applied = self.state.update(cx, |state, cx| {
            let applied = state.apply_settings(&draft);
            cx.notify();
            applied
        });
        if !applied {
            return;
        }
        if let Ok(executable) = std::env::current_exe()
            && let Err(error) = startup::sync_start_at_login(draft.start_at_login, &executable)
        {
            tracing::warn!(%error, "could not sync start-at-login setting");
        }
        window.push_notification(Notification::success("Settings saved."), cx);
    }

    fn render_general(&self, cx: &mut Context<Self>) -> Div {
        let app_tokens = *cx.global::<AppTokens>();
        let foreground = cx.theme().foreground;
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let monitor_select = AppSelect::new("settings-monitor", &self.monitor_select)
            .placeholder("Select monitor")
            .accessibility_label("Monitor")
            .width(layout_size::settings_select_width());
        let start_switch = AppSwitch::new(
            "settings-start-login",
            "Start at login",
            self.draft.start_at_login,
        )
        .on_change(cx.listener(|this, checked: &bool, _window, cx| {
            this.draft.start_at_login = *checked;
            cx.notify();
        }));
        let card = card(app_tokens.card, border)
            .child(row(
                "Monitor",
                "Which display the dock appears on.",
                monitor_select,
                foreground,
                muted,
            ))
            .child(divider(border))
            .child(row(
                "Start at login",
                "Launch the dock automatically when you sign in.",
                start_switch,
                foreground,
                muted,
            ));
        section("GENERAL", card, muted)
    }

    fn render_behavior(&self, cx: &mut Context<Self>) -> Div {
        let app_tokens = *cx.global::<AppTokens>();
        let foreground = cx.theme().foreground;
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let desktop = behavior_control(
            "settings-behavior-desktop",
            self.draft.desktop_behavior,
            cx,
            |config, behavior| config.desktop_behavior = behavior,
        );
        let app_open = behavior_control(
            "settings-behavior-app-open",
            self.draft.app_open_behavior,
            cx,
            |config, behavior| config.app_open_behavior = behavior,
        );
        let app_maximized = behavior_control(
            "settings-behavior-app-maximized",
            self.draft.app_maximized_behavior,
            cx,
            |config, behavior| config.app_maximized_behavior = behavior,
        );
        let fullscreen = behavior_control(
            "settings-behavior-fullscreen",
            self.draft.fullscreen_behavior,
            cx,
            |config, behavior| config.fullscreen_behavior = behavior,
        );
        let card = card(app_tokens.card, border)
            .child(row(
                "Desktop",
                "When no app window is in front.",
                desktop,
                foreground,
                muted,
            ))
            .child(divider(border))
            .child(row(
                "App Open",
                "When an app window is open normally.",
                app_open,
                foreground,
                muted,
            ))
            .child(divider(border))
            .child(row(
                "App Maximized",
                "When the active app is maximized.",
                app_maximized,
                foreground,
                muted,
            ))
            .child(divider(border))
            .child(row(
                "Fullscreen",
                "When an active app covers the whole screen.",
                fullscreen,
                foreground,
                muted,
            ))
            .children(self.render_trigger_rows(foreground, muted, border, cx));
        section("BEHAVIOR", card, muted)
    }

    fn render_trigger_rows(
        &self,
        foreground: Hsla,
        muted: Hsla,
        border: Hsla,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let trigger_segmented = AppSegmentedControl::new(
            "settings-trigger-zone",
            self.draft.trigger_zone,
            [
                (TriggerZone::Small, SharedString::from("Small")),
                (TriggerZone::Medium, SharedString::from("Medium")),
                (TriggerZone::Large, SharedString::from("Large")),
            ],
        )
        .on_change(cx.processor(
            |this: &mut SettingsPage, zone: TriggerZone, _window, cx| {
                this.draft.trigger_zone = zone;
                cx.notify();
            },
        ));
        let hide_timeout =
            AppNumberInput::new(&self.hide_timeout_input, "Hide timeout").suffix("ms");
        let hover_trigger =
            AppNumberInput::new(&self.hover_trigger_input, "Hover trigger").suffix("ms");
        vec![
            divider(border),
            row(
                "Trigger zone",
                "Height of the hot area on the left edge.",
                trigger_segmented,
                foreground,
                muted,
            ),
            divider(border),
            row(
                "Hover trigger",
                "How long the cursor must stay in the trigger zone before the dock appears.",
                hover_trigger,
                foreground,
                muted,
            ),
            divider(border),
            row(
                "Hide timeout",
                "How long the dock stays visible after the cursor leaves.",
                hide_timeout,
                foreground,
                muted,
            ),
        ]
    }

    fn render_excluded(&self, cx: &mut Context<Self>) -> Div {
        let app_tokens = *cx.global::<AppTokens>();
        let foreground = cx.theme().foreground;
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let add_app = AppButton::new("settings-add-app", "Add app...")
            .variant(ButtonVariant::Outline)
            .on_click(cx.listener(|this, _event: &ClickEvent, window, cx| {
                this.pick_excluded_app(window, cx);
            }));
        let mut excluded_card = card(app_tokens.card, border).child(row(
            "Never show the dock over",
            "The dock stays hidden while these apps are in front.",
            add_app,
            foreground,
            muted,
        ));
        for (index, app) in self.draft.excluded_apps.iter().enumerate() {
            let icon = self.excluded_icons.get(index).cloned().flatten();
            let element_id = ElementId::NamedInteger(
                SharedString::from("settings-remove-app"),
                u64::try_from(index).unwrap_or(u64::MAX),
            );
            let remove = AppButton::new(element_id, "×")
                .variant(ButtonVariant::Ghost)
                .compact()
                .on_click(cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                    this.remove_excluded(index);
                    cx.notify();
                }));
            excluded_card = excluded_card.child(divider(border)).child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(space::md())
                    .pl(space::lg())
                    .pr(space::lg())
                    .py(space::md())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::md())
                            .child(AppIcon::new(icon, layout_size::app_icon_size()))
                            .child(
                                div()
                                    .text_size(font_size::sm())
                                    .line_height(font_size::line_sm())
                                    .font_weight(font_weight::medium())
                                    .text_color(foreground)
                                    .child(SharedString::from(app.name.clone())),
                            ),
                    )
                    .child(remove),
            );
        }
        section("EXCLUDED APPS", excluded_card, muted)
    }

    fn render_footer(cx: &mut Context<Self>) -> Div {
        let reset = AppButton::new("settings-reset", "Reset to defaults")
            .variant(ButtonVariant::Outline)
            .on_click(cx.listener(|this, _event: &ClickEvent, window, cx| {
                this.reset_to_defaults(window, cx);
            }));
        let cancel = AppButton::new("settings-cancel", "Cancel")
            .variant(ButtonVariant::Outline)
            .on_click(cx.listener(|_this, _event: &ClickEvent, window, _cx| {
                window.remove_window();
            }));
        let save = AppButton::new("settings-save", "Save")
            .variant(ButtonVariant::Primary)
            .on_click(cx.listener(|this, _event: &ClickEvent, window, cx| {
                this.save(window, cx);
            }));
        div()
            .flex()
            .items_center()
            .justify_between()
            .pl(space::xl())
            .pr(space::xl())
            .py(space::lg())
            .child(reset)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::md())
                    .child(cancel)
                    .child(save),
            )
    }
}

impl Render for SettingsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let app_tokens = *cx.global::<AppTokens>();
        let border = cx.theme().border;
        let content_size = Rc::clone(&self.initial_size);
        let content = div()
            .w_full()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap(space::xl())
            .pl(space::xl())
            .pr(space::xl())
            .py(space::xl())
            .child(self.render_general(cx))
            .child(self.render_behavior(cx))
            .child(self.render_excluded(cx))
            .on_prepaint(move |bounds, window, cx| {
                content_size.content_height.set(Some(bounds.size.height));
                apply_initial_size(&content_size, window, cx);
            });
        let footer_size = Rc::clone(&self.initial_size);
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(app_tokens.window)
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .id("settings-content")
                    .w_full()
                    .flex_1()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .child(content),
            )
            .child(divider(border))
            .child(
                Self::render_footer(cx).on_prepaint(move |bounds, window, cx| {
                    footer_size.footer_height.set(Some(bounds.size.height));
                    apply_initial_size(&footer_size, window, cx);
                }),
            )
    }
}

fn fitted_settings_height(
    content_height: Pixels,
    footer_height: Pixels,
    work_height: Pixels,
) -> Pixels {
    let min_height = layout_size::settings_min_height().min(work_height);
    (content_height + footer_height + border_width::hairline())
        .max(min_height)
        .min(work_height)
}

fn apply_initial_size(state: &InitialSize, window: &mut Window, cx: &mut App) {
    if state.applied.get() {
        return;
    }
    let (Some(content_height), Some(footer_height)) =
        (state.content_height.get(), state.footer_height.get())
    else {
        return;
    };
    state.applied.set(true);
    let Ok(monitor) = monitor::primary_monitor() else {
        return;
    };
    let work = monitor.dock_screen().work;
    let height = fitted_settings_height(content_height, footer_height, work.size.height);
    let width = layout_size::settings_window_width().min(work.size.width);
    window.resize(size(width, height));
    let x = work.origin.x + (work.size.width - width) / 2.0;
    let y = work.origin.y + (work.size.height - height) / 2.0;
    let scale_factor = window.scale_factor();
    cx.foreground_executor()
        .spawn(async move {
            if let Err(error) =
                crate::ffi::window::move_window(SETTINGS_WINDOW_TITLE, x, y, scale_factor)
            {
                tracing::warn!(%error, "could not recenter settings window");
            }
        })
        .detach();
}

fn timeout_fields(
    window: &mut Window,
    cx: &mut Context<SettingsPage>,
    draft: &DockConfig,
) -> TimeoutFields {
    let hide_timeout_input = timeout_input(
        window,
        cx,
        draft.hide_timeout_ms,
        HIDE_TIMEOUT_MAX_MS,
        HIDE_TIMEOUT_STEP_MS,
    );
    let hover_trigger_input = timeout_input(
        window,
        cx,
        draft.hover_trigger_ms,
        HOVER_TRIGGER_MAX_MS,
        HOVER_TRIGGER_STEP_MS,
    );
    let hide_timeout_subscription = timeout_subscription(
        &hide_timeout_input,
        window,
        cx,
        HIDE_TIMEOUT_MAX_MS,
        |config, value| config.hide_timeout_ms = value,
    );
    let hover_trigger_subscription = timeout_subscription(
        &hover_trigger_input,
        window,
        cx,
        HOVER_TRIGGER_MAX_MS,
        |config, value| config.hover_trigger_ms = value,
    );
    (
        hide_timeout_input,
        hover_trigger_input,
        hide_timeout_subscription,
        hover_trigger_subscription,
    )
}

fn timeout_input(
    window: &mut Window,
    cx: &mut Context<SettingsPage>,
    value_ms: u32,
    max_ms: u32,
    step_ms: f64,
) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(value_ms.to_string())
            .min(0.0)
            .max(f64::from(max_ms))
            .step(step_ms)
    })
}

fn timeout_subscription(
    input: &Entity<InputState>,
    window: &mut Window,
    cx: &mut Context<SettingsPage>,
    max_ms: u32,
    apply: impl Fn(&mut DockConfig, u32) + Copy + 'static,
) -> Subscription {
    cx.subscribe_in(
        input,
        window,
        move |this, state, event: &InputEvent, _window, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(value) = parse_timeout_ms(&state.read(cx).value(), max_ms)
            {
                apply(&mut this.draft, value);
                cx.notify();
            }
        },
    )
}

fn parse_timeout_ms(value: &str, max_ms: u32) -> Option<u32> {
    value
        .trim()
        .parse::<u32>()
        .ok()
        .map(|milliseconds| milliseconds.min(max_ms))
}

fn monitor_options(monitors: &[MonitorInfo]) -> Vec<(MonitorSelection, String)> {
    let mut options = vec![(MonitorSelection::Primary, "Primary".to_owned())];
    for (index, monitor) in monitors.iter().enumerate() {
        if monitor.is_primary {
            continue;
        }
        let number = index + 1;
        let Ok(number) = u32::try_from(number) else {
            continue;
        };
        options.push((MonitorSelection::Index(number), format!("Monitor {number}")));
    }
    options
}

fn excluded_app_from_path(path: &Path) -> ExcludedApp {
    ExcludedApp {
        name: display_name(path),
        path: path.to_path_buf(),
    }
}

fn section(title: &'static str, card: Div, muted: Hsla) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(space::sm())
        .child(
            div()
                .text_size(font_size::xs())
                .line_height(font_size::line_xs())
                .font_weight(font_weight::semibold())
                .text_color(muted)
                .child(title),
        )
        .child(card)
}

fn card(background: Hsla, border: Hsla) -> Div {
    div()
        .flex()
        .flex_col()
        .rounded(radius::card())
        .border_1()
        .border_color(border)
        .bg(background)
        .overflow_hidden()
}

fn divider(border: Hsla) -> Div {
    div().h(border_width::hairline()).w_full().bg(border)
}

fn row(
    title: &'static str,
    subtitle: &'static str,
    control: impl IntoElement,
    foreground: Hsla,
    muted: Hsla,
) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(space::xl())
        .pl(space::lg())
        .pr(space::lg())
        .py(space::md())
        .child(
            div()
                .flex()
                .flex_col()
                .gap(space::xs())
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(font_size::sm())
                        .line_height(font_size::line_sm())
                        .font_weight(font_weight::medium())
                        .text_color(foreground)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(font_size::xs())
                        .line_height(font_size::line_xs())
                        .font_weight(font_weight::regular())
                        .text_color(muted)
                        .child(subtitle),
                ),
        )
        .child(control)
}

fn behavior_control(
    id: &'static str,
    value: DockBehavior,
    cx: &mut Context<SettingsPage>,
    apply: impl Fn(&mut DockConfig, DockBehavior) + Copy + 'static,
) -> AppSegmentedControl<DockBehavior> {
    AppSegmentedControl::new(
        id,
        value,
        [
            (DockBehavior::Visible, SharedString::from("Visible")),
            (DockBehavior::Hover, SharedString::from("Hover")),
            (DockBehavior::Hidden, SharedString::from("Hidden")),
        ],
    )
    .on_change(cx.processor(
        move |this: &mut SettingsPage, behavior: DockBehavior, _window, cx| {
            apply(&mut this.draft, behavior);
            cx.notify();
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(handle: isize, is_primary: bool) -> MonitorInfo {
        MonitorInfo {
            handle,
            device_name: format!(r"\\.\DISPLAY{handle}"),
            monitor_rect: monitor::PixelRect {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            work_rect: monitor::PixelRect {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            },
            is_primary,
            scale_factor: 1.0,
        }
    }

    #[test]
    fn timeout_values_clamp_and_reject_invalid_text() {
        assert_eq!(parse_timeout_ms("250", 1000), Some(250));
        assert_eq!(parse_timeout_ms(" 1200 ", 1000), Some(1000));
        assert_eq!(parse_timeout_ms("0", 1000), Some(0));
        assert_eq!(parse_timeout_ms("", 1000), None);
        assert_eq!(parse_timeout_ms("-5", 1000), None);
        assert_eq!(parse_timeout_ms("12.5", 1000), None);
    }

    #[test]
    fn monitor_options_skip_primary_display() {
        let monitors = [monitor(1, true), monitor(2, false), monitor(3, false)];
        let options = monitor_options(&monitors);
        assert_eq!(
            options,
            vec![
                (MonitorSelection::Primary, "Primary".to_owned()),
                (MonitorSelection::Index(2), "Monitor 2".to_owned()),
                (MonitorSelection::Index(3), "Monitor 3".to_owned()),
            ]
        );
    }

    #[test]
    fn monitor_options_always_offer_primary() {
        let options = monitor_options(&[]);
        assert_eq!(
            options,
            vec![(MonitorSelection::Primary, "Primary".to_owned())]
        );
    }

    #[test]
    fn settings_height_fits_content_and_caps_to_work_area() {
        let content = Pixels::from(600.0);
        let footer = Pixels::from(64.0);
        assert_eq!(
            fitted_settings_height(content, footer, Pixels::from(1040.0)),
            Pixels::from(665.0)
        );
        assert_eq!(
            fitted_settings_height(Pixels::from(1200.0), footer, Pixels::from(1040.0)),
            Pixels::from(1040.0)
        );
        assert_eq!(
            fitted_settings_height(
                Pixels::from(100.0),
                Pixels::from(20.0),
                Pixels::from(1040.0)
            ),
            layout_size::settings_min_height()
        );
    }
}
