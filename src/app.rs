use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, ClickEvent, Context, Div, DragMoveEvent, ElementId,
    Entity, Hsla, IntoElement, MouseDownEvent, MouseUpEvent, Pixels, Render, RenderImage,
    SharedString, Subscription, Task, Window, div,
};

use crate::components::dock::context_menu::{ContextMenu, ContextMenuAction, menu_size};
use crate::components::dock::tile::{DockTile, TileDrag, TileIndicator, TileKind, TileMotion};
use crate::ffi::monitor::{self, MonitorInfo};
use crate::ffi::window::{ExternalDragEvent, OverlayRegion};
use crate::ffi::{launch, process_windows, window};
use crate::layout::{DockLayout, DockMetrics};
use crate::providers::dock_state::{AddAppOutcome, DockState, OpenApp};
use crate::theme::apply::observe_appearance;
use crate::theme::tokens::{
    self, AppTokens, border_width, duration, easing, font_size, font_weight, radius, scale, shadow,
    space,
};
use crate::types::config::{DockBehavior, MonitorSelection};
use crate::types::dock::AppRunningState;

pub const WINDOW_TITLE: &str = "dockx";

struct Notice {
    index: usize,
    message: SharedString,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TileDragState {
    from: usize,
    insert_index: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ExternalDragState {
    insert_index: usize,
}

struct EntryView {
    id: SharedString,
    name: SharedString,
    is_missing: bool,
    icon: Option<Arc<RenderImage>>,
    main_color: Option<Hsla>,
    running: AppRunningState,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct DockVisibility {
    visible: bool,
    from: f32,
    to: f32,
    epoch: u64,
    animated: bool,
}

impl Default for DockVisibility {
    fn default() -> Self {
        Self {
            visible: true,
            from: 1.0,
            to: 1.0,
            epoch: 0,
            animated: false,
        }
    }
}

pub struct DockApp {
    state: Entity<DockState>,
    metrics: DockMetrics,
    monitor: MonitorInfo,
    monitor_selection: MonitorSelection,
    applied_app_count: usize,
    _state_subscription: Subscription,
    _appearance_subscription: Subscription,
    _auto_hide_task: Option<Task<()>>,
    visibility: DockVisibility,
    reveal_until: Option<Instant>,
    trigger_since: Option<Instant>,
    hovered: Option<usize>,
    pressed: Option<usize>,
    tooltip_visible: bool,
    tooltip_index: Option<usize>,
    tooltip_epoch: u64,
    tooltip_task: Option<Task<()>>,
    notice: Option<Notice>,
    tile_motions: Vec<TileMotion>,
    next_motion_id: u64,
    context_menu: Option<usize>,
    tile_drag: Option<TileDragState>,
    external_drag: Option<ExternalDragState>,
    escape_down: bool,
    _drop_poll_task: Option<Task<()>>,
}

impl DockApp {
    pub fn new(
        state: Entity<DockState>,
        metrics: DockMetrics,
        monitor: MonitorInfo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let app_count = state.read(cx).app_count();
        let monitor_selection = state.read(cx).config().monitor;
        let state_subscription = cx.observe_in(&state, window, |this, _state, window, cx| {
            this.sync_layout(window, cx);
            cx.notify();
        });
        let appearance_subscription = observe_appearance(window);
        let mut tile_motions = Vec::with_capacity(app_count.max(1));
        for _ in 0..app_count.max(1) {
            tile_motions.push(TileMotion {
                id: tile_motions.len() as u64 + 1,
                ..TileMotion::default()
            });
        }
        let auto_hide_task = cx.spawn(async move |this, cx| {
            loop {
                let Ok((monitor_handle, monitor_rect)) = this.read_with(cx, |this, _| {
                    (this.monitor.handle, this.monitor.monitor_rect)
                }) else {
                    break;
                };
                let snapshot = cx
                    .background_spawn(async move {
                        process_windows::auto_hide_snapshot(monitor_handle, monitor_rect)
                    })
                    .await;
                let updated = this.update(cx, |this, cx| {
                    this.handle_auto_hide_snapshot(&snapshot, cx);
                });
                if updated.is_err() {
                    break;
                }
                cx.background_executor()
                    .timer(duration::auto_hide_poll())
                    .await;
            }
        });
        let mut pointer_down = false;
        let drop_poll_task = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(duration::drag_poll()).await;
                let pointer_pressed = {
                    let down = window::pointer_button_down();
                    let pressed = down && !pointer_down;
                    pointer_down = down;
                    pressed
                };
                let updated = this.update_in(cx, |this, window, cx| {
                    let events = window::take_external_drag_events();
                    if !events.is_empty() {
                        this.handle_external_drag_events(events, window, cx);
                    }
                    let escape = window::escape_pressed();
                    this.handle_escape(escape, window, cx);
                    if pointer_pressed
                        && this.context_menu.is_some()
                        && !window::cursor_over_input_window()
                    {
                        this.close_context_menu(window, cx);
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        });
        Self {
            state,
            metrics,
            monitor,
            monitor_selection,
            applied_app_count: app_count,
            _state_subscription: state_subscription,
            _appearance_subscription: appearance_subscription,
            _auto_hide_task: Some(auto_hide_task),
            visibility: DockVisibility::default(),
            reveal_until: None,
            trigger_since: None,
            hovered: None,
            pressed: None,
            tooltip_visible: false,
            tooltip_index: None,
            tooltip_epoch: 0,
            tooltip_task: None,
            notice: None,
            tile_motions,
            next_motion_id: app_count.max(1) as u64 + 1,
            context_menu: None,
            tile_drag: None,
            external_drag: None,
            escape_down: false,
            _drop_poll_task: Some(drop_poll_task),
        }
    }

    fn handle_auto_hide_snapshot(
        &mut self,
        snapshot: &process_windows::AutoHideSnapshot,
        cx: &mut Context<Self>,
    ) {
        let (behavior, in_trigger_zone, hide_timeout_ms, hover_trigger_ms) = {
            let state = self.state.read(cx);
            let config = state.config();
            let behavior = process_windows::dock_behavior(snapshot.top_window.as_ref(), config);
            let in_trigger_zone = behavior == DockBehavior::Hover
                && snapshot.cursor.is_some_and(|cursor| {
                    process_windows::in_trigger_zone(
                        cursor,
                        self.monitor.monitor_rect,
                        config.trigger_zone,
                    )
                });
            (
                behavior,
                in_trigger_zone,
                config.hide_timeout_ms,
                config.hover_trigger_ms,
            )
        };
        let now = Instant::now();
        let triggered = hover_trigger_elapsed(
            in_trigger_zone,
            &mut self.trigger_since,
            Duration::from_millis(u64::from(hover_trigger_ms)),
            now,
        );
        let interacting = self.has_dock_interaction();
        let visible = resolve_dock_visibility(
            behavior,
            triggered,
            interacting,
            &mut self.reveal_until,
            now,
            Duration::from_millis(u64::from(hide_timeout_ms)),
        );
        self.set_visible(visible, cx);
    }

    fn has_dock_interaction(&self) -> bool {
        self.hovered.is_some()
            || self.pressed.is_some()
            || self.context_menu.is_some()
            || self.tile_drag.is_some()
            || self.external_drag.is_some()
    }

    fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visibility.visible == visible {
            return;
        }
        let next = if visible { 1.0 } else { 0.0 };
        let animated = window::system_animations_enabled();
        self.visibility = DockVisibility {
            visible,
            from: if animated { self.visibility.to } else { next },
            to: next,
            epoch: self.visibility.epoch.saturating_add(1),
            animated,
        };
        if !visible {
            self.hide_tooltip();
            let hovered = self.hovered.take();
            let pressed = self.pressed.take();
            if let Some(index) = hovered {
                self.retarget(index);
            }
            if let Some(index) = pressed
                && hovered != Some(index)
            {
                self.retarget(index);
            }
        }
        if let Err(error) = window::set_input_visible(visible) {
            tracing::warn!(%error, "could not update dock input window visibility");
        }
        cx.notify();
    }

    fn sync_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (app_count, monitor_selection) = {
            let state = self.state.read(cx);
            (state.app_count(), state.config().monitor)
        };
        let monitor_changed = self.monitor_selection != monitor_selection;
        if app_count == self.applied_app_count && !monitor_changed {
            return;
        }
        self.applied_app_count = app_count;
        if monitor_changed {
            self.monitor_selection = monitor_selection;
            if let Some(monitor) = resolve_monitor_selection(monitor_selection) {
                self.monitor = monitor;
            }
        }
        let had_menu = self.context_menu.is_some();
        self.reset_interactions(app_count);
        if had_menu {
            let _ = window::capture_input_mouse(false);
        }

        let layout = self.metrics.layout(app_count, self.monitor.dock_screen());
        let scale_factor = self.monitor.scale_factor;
        window.resize(layout.window_size);
        let origin = layout.origin;
        let region = self.metrics.hit_region(layout.pill_height, scale_factor);
        cx.foreground_executor()
            .spawn(async move {
                if let Err(error) =
                    window::move_window(WINDOW_TITLE, origin.x, origin.y, scale_factor)
                {
                    tracing::error!(%error, "could not reposition dock window");
                }
                if let Err(error) = window::sync_input_region(WINDOW_TITLE, region, None) {
                    tracing::error!(%error, "could not sync dock click-through region");
                }
            })
            .detach();
    }

    fn reset_interactions(&mut self, app_count: usize) {
        self.hovered = None;
        self.pressed = None;
        self.tooltip_visible = false;
        self.tooltip_index = None;
        self.tooltip_task = None;
        self.notice = None;
        self.context_menu = None;
        self.tile_drag = None;
        self.external_drag = None;
        self.tile_motions.clear();
        for _ in 0..app_count.max(1) {
            let id = self.next_motion_id;
            self.next_motion_id = self.next_motion_id.saturating_add(1);
            self.tile_motions.push(TileMotion {
                id,
                ..TileMotion::default()
            });
        }
    }

    fn target_scale(&self, index: usize) -> f32 {
        if self.pressed == Some(index) {
            scale::pressed()
        } else if self.hovered == Some(index) {
            scale::hover()
        } else {
            scale::rest()
        }
    }

    fn retarget(&mut self, index: usize) {
        let target = self.target_scale(index);
        let Some(motion) = self.tile_motions.get(index).copied() else {
            return;
        };
        if (motion.to - target).abs() <= f32::EPSILON {
            return;
        }
        let id = self.next_motion_id;
        self.next_motion_id = self.next_motion_id.saturating_add(1);
        let pressed_transition = (target - scale::pressed()).abs() <= f32::EPSILON
            || (motion.to - scale::pressed()).abs() <= f32::EPSILON;
        let duration = if pressed_transition {
            duration::tile_press()
        } else {
            duration::tile_hover()
        };
        if let Some(slot) = self.tile_motions.get_mut(index) {
            *slot = TileMotion {
                from: motion.to,
                to: target,
                duration,
                id,
            };
        }
    }

    fn hide_tooltip(&mut self) {
        self.tooltip_visible = false;
        self.tooltip_index = None;
        self.tooltip_task = None;
    }

    fn tile_hover(&mut self, index: usize, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            if self.hovered == Some(index) {
                return;
            }
            let previous = self.hovered.replace(index);
            let pressed = self.pressed.take();
            if let Some(pressed) = pressed {
                self.retarget(pressed);
            }
            if let Some(previous) = previous {
                self.retarget(previous);
            }
            self.retarget(index);
            self.hide_tooltip();
            self.start_tooltip_timer(index, cx);
        } else {
            if self.hovered != Some(index) {
                return;
            }
            self.hovered = None;
            self.hide_tooltip();
            self.retarget(index);
        }
        cx.notify();
    }

    fn start_tooltip_timer(&mut self, index: usize, cx: &mut Context<Self>) {
        self.tooltip_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(duration::tooltip_delay())
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.hovered == Some(index) && this.pressed.is_none() {
                    this.tooltip_visible = true;
                    this.tooltip_index = Some(index);
                    this.tooltip_epoch = this.tooltip_epoch.saturating_add(1);
                    cx.notify();
                }
            });
        }));
    }

    fn tile_press(&mut self, index: usize, pressed: bool, cx: &mut Context<Self>) {
        let next = if pressed { Some(index) } else { None };
        if self.pressed == next {
            return;
        }
        self.pressed = next;
        if pressed {
            self.hide_tooltip();
        }
        self.retarget(index);
        cx.notify();
    }

    fn tile_click(&mut self, index: usize, cx: &mut Context<Self>) {
        self.hide_tooltip();
        let entry_name = self
            .state
            .read(cx)
            .entries()
            .get(index)
            .map(|entry| entry.name.clone());
        match self.state.read(cx).open_app(index) {
            OpenApp::NoEntry => {}
            OpenApp::Launched | OpenApp::Activated | OpenApp::Minimized => {
                self.notice = None;
            }
            OpenApp::Missing(message) => {
                self.notice = Some(Notice { index, message });
            }
            OpenApp::Failed(error) => {
                tracing::error!(%error, "could not launch dock app");
                let name = entry_name.unwrap_or_else(|| SharedString::from("App"));
                self.notice = Some(Notice {
                    index,
                    message: format!("{name} could not be opened. Check config.json.").into(),
                });
            }
        }
        cx.notify();
    }
}

impl DockApp {
    fn insert_index_at(&self, y: f32, app_count: usize) -> usize {
        insert_index_for_y(Pixels::from(y), self.metrics, app_count)
    }

    fn handle_external_drag_events(
        &mut self,
        events: Vec<ExternalDragEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut changed = false;
        for event in events {
            match event {
                ExternalDragEvent::Entered { paths, x: _, y } => {
                    if self.context_menu.is_some() {
                        self.close_context_menu(window, cx);
                    }
                    let supported = paths
                        .iter()
                        .any(|path| crate::config::is_supported_app_path(path));
                    if supported {
                        let app_count = self.state.read(cx).app_count();
                        let insert_index = self.insert_index_at(y, app_count);
                        self.external_drag = Some(ExternalDragState { insert_index });
                    } else {
                        self.external_drag = None;
                    }
                    changed = true;
                }
                ExternalDragEvent::Over { x: _, y } => {
                    if self.external_drag.is_some() {
                        let app_count = self.state.read(cx).app_count();
                        let insert_index = self.insert_index_at(y, app_count);
                        let next = ExternalDragState { insert_index };
                        if self.external_drag != Some(next) {
                            self.external_drag = Some(next);
                            changed = true;
                        }
                    }
                }
                ExternalDragEvent::Left => {
                    if self.external_drag.take().is_some() {
                        changed = true;
                    }
                }
                ExternalDragEvent::Dropped { paths, x: _, y } => {
                    let app_count = self.state.read(cx).app_count();
                    let mut slot = self.insert_index_at(y, app_count);
                    self.external_drag = None;
                    self.state.update(cx, |state, cx| {
                        let mut added = false;
                        for path in &paths {
                            if state.add_app_at(path, slot) == AddAppOutcome::Added {
                                slot = slot.saturating_add(1);
                                added = true;
                            }
                        }
                        if added {
                            state.refresh_visuals(cx);
                            cx.notify();
                        }
                    });
                    changed = true;
                }
            }
        }
        if changed {
            cx.notify();
        }
    }

    fn handle_escape(&mut self, escape_down: bool, window: &mut Window, cx: &mut Context<Self>) {
        let pressed = escape_down && !self.escape_down;
        self.escape_down = escape_down;
        if pressed && self.context_menu.is_some() {
            self.close_context_menu(window, cx);
        }
    }

    fn menu_placement(&self, index: usize, app_count: usize) -> (Pixels, Pixels, Pixels, Pixels) {
        let rem = tokens::rem_size();
        let (width, height) = menu_size(rem);
        let layout = self.metrics.layout(app_count, self.monitor.dock_screen());
        let left = self.metrics.overlay_left();
        let desired = f32::from(self.metrics.overlay_top(index));
        let max_top = (f32::from(layout.window_size.height) - f32::from(height)).max(0.0);
        let top = Pixels::from(desired.clamp(0.0, max_top));
        (left, top, width, height)
    }

    fn open_context_menu(&mut self, index: usize, _window: &mut Window, cx: &mut Context<Self>) {
        self.hide_tooltip();
        let pressed = self.pressed.take();
        if let Some(pressed) = pressed {
            self.retarget(pressed);
        }
        self.context_menu = Some(index);
        let app_count = self.state.read(cx).app_count();
        let layout = self.metrics.layout(app_count, self.monitor.dock_screen());
        let (left, top, width, height) = self.menu_placement(index, app_count);
        let scale_factor = self.monitor.scale_factor;
        let region = self.metrics.hit_region(layout.pill_height, scale_factor);
        let overlay = OverlayRegion {
            logical_left: f32::from(left),
            logical_top: f32::from(top),
            logical_right: f32::from(left + width),
            logical_bottom: f32::from(top + height),
        };
        if let Err(error) = window::sync_input_region(WINDOW_TITLE, region, Some(overlay)) {
            tracing::error!(%error, "could not expand dock input region for context menu");
        }
        if let Err(error) = window::capture_input_mouse(true) {
            tracing::warn!(%error, "could not capture mouse for context menu");
        }
        cx.notify();
    }

    fn close_context_menu(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.context_menu.take().is_none() {
            return;
        }
        let _ = window::capture_input_mouse(false);
        let app_count = self.state.read(cx).app_count();
        let layout = self.metrics.layout(app_count, self.monitor.dock_screen());
        let region = self
            .metrics
            .hit_region(layout.pill_height, self.monitor.scale_factor);
        if let Err(error) = window::sync_input_region(WINDOW_TITLE, region, None) {
            tracing::error!(%error, "could not restore dock input region");
        }
        cx.notify();
    }

    fn context_menu_action(
        &mut self,
        action: ContextMenuAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.context_menu else {
            return;
        };
        self.close_context_menu(window, cx);
        match action {
            ContextMenuAction::Open => self.tile_click(index, cx),
            ContextMenuAction::OpenFileLocation => {
                let path = self
                    .state
                    .read(cx)
                    .entries()
                    .get(index)
                    .map(|entry| entry.source_path().to_path_buf());
                if let Some(path) = path
                    && let Err(error) = launch::open_file_location(&path)
                {
                    tracing::error!(%error, "could not open file location");
                    self.notice = Some(Notice {
                        index,
                        message: SharedString::from("Could not open file location."),
                    });
                }
            }
            ContextMenuAction::Remove => {
                self.state.update(cx, |state, cx| {
                    if state.remove_app(index) {
                        cx.notify();
                    }
                });
                self.notice = None;
            }
        }
        cx.notify();
    }

    fn tile_drag_move(&mut self, event: &DragMoveEvent<TileDrag>, cx: &mut Context<Self>) {
        let from = event.drag(cx).from;
        let app_count = self.state.read(cx).app_count();
        let insert_index = insert_index_for_y(event.event.position.y, self.metrics, app_count);
        let next = TileDragState { from, insert_index };
        if self.tile_drag != Some(next) {
            self.tile_drag = Some(next);
            self.hide_tooltip();
            cx.notify();
        }
    }

    fn tile_drop(&mut self, drag: TileDrag, cx: &mut Context<Self>) {
        let from = drag.from;
        let drag_state = self.tile_drag.take().unwrap_or(TileDragState {
            from,
            insert_index: from,
        });
        let app_count = self.state.read(cx).app_count();
        if app_count == 0 {
            return;
        }
        let target = moved_index(from, drag_state.insert_index).min(app_count - 1);
        let reordered = self.state.update(cx, |state, cx| {
            let changed = state.reorder_app(from, target);
            if changed {
                cx.notify();
            }
            changed
        });
        self.reset_after_drop(reordered.then_some((from, target)));
        cx.notify();
    }

    fn reset_after_drop(&mut self, reorder: Option<(usize, usize)>) {
        self.tile_drag = None;
        self.hide_tooltip();
        reset_dropped_tile_state(
            &mut self.hovered,
            &mut self.pressed,
            &mut self.tile_motions,
            reorder,
        );
        for index in 0..self.tile_motions.len() {
            self.retarget(index);
        }
    }

    fn render_context_menu(
        &self,
        index: usize,
        app_count: usize,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.state.read(cx).entries().get(index).is_some().then(|| {
            let (left, top, _, _) = self.menu_placement(index, app_count);
            let on_action = cx.processor(
                |this: &mut DockApp,
                 action: ContextMenuAction,
                 window: &mut Window,
                 cx: &mut Context<DockApp>| {
                    this.context_menu_action(action, window, cx);
                },
            );
            let dismiss = cx.processor(
                |this: &mut DockApp, (), window: &mut Window, cx: &mut Context<DockApp>| {
                    this.close_context_menu(window, cx);
                },
            );
            let menu =
                ContextMenu::new(on_action).on_dismiss(move |window, cx| dismiss((), window, cx));
            div()
                .absolute()
                .left(left)
                .top(top)
                .child(menu)
                .into_any_element()
        })
    }

    fn render_tiles(&self, entries: &[EntryView], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let tile_count = entries.len().max(1);
        let mut tiles = Vec::with_capacity(tile_count);
        for index in 0..tile_count {
            let (id, label, kind, indicator, icon, main_color) =
                if let Some(entry) = entries.get(index) {
                    let indicator = match entry.running {
                        AppRunningState::NotRunning => TileIndicator::None,
                        AppRunningState::Running { .. } => TileIndicator::Running,
                        AppRunningState::Focused { .. } => TileIndicator::Focused,
                    };
                    (
                        entry.id.clone(),
                        entry.name.clone(),
                        TileKind::App {
                            missing: entry.is_missing,
                        },
                        indicator,
                        entry.icon.clone(),
                        entry.main_color,
                    )
                } else {
                    (
                        SharedString::from("dock-empty-tile"),
                        SharedString::from("Drop an app here"),
                        TileKind::Empty,
                        TileIndicator::None,
                        None,
                        None,
                    )
                };
            let motion = self.tile_motions.get(index).copied().unwrap_or_default();
            let is_app = entries.get(index).is_some();
            let mut tile = DockTile::new(id, label, kind)
                .indicator(indicator)
                .icon(icon)
                .main_color(main_color)
                .hovered(self.hovered == Some(index))
                .pressed(self.pressed == Some(index))
                .dragging(self.tile_drag.is_some_and(|drag| drag.from == index))
                .motion(motion)
                .on_hover(cx.listener(move |this, hovered: &bool, _window, cx| {
                    this.tile_hover(index, *hovered, cx);
                }))
                .on_mouse_down(
                    cx.listener(move |this, _event: &MouseDownEvent, _window, cx| {
                        this.tile_press(index, true, cx);
                    }),
                )
                .on_right_mouse_down(cx.listener(
                    move |this, _event: &MouseDownEvent, window, cx| {
                        this.open_context_menu(index, window, cx);
                    },
                ))
                .on_mouse_up(
                    cx.listener(move |this, _event: &MouseUpEvent, _window, cx| {
                        this.tile_press(index, false, cx);
                    }),
                )
                .on_click(cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                    this.tile_click(index, cx);
                }));
            if is_app {
                tile = tile.drag_from(index);
            }
            tiles.push(tile.into_any_element());
        }
        tiles
    }

    fn render_pill(
        layout: DockLayout,
        tiles: Vec<AnyElement>,
        drop_ring: bool,
        insert_index: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Div {
        let app_tokens = *cx.global::<AppTokens>();
        let ring_color = cx.theme().ring;
        let border_color = cx.theme().border;
        let list = div()
            .id("dock-apps")
            .relative()
            .w_full()
            .h(layout.list_height)
            .flex()
            .flex_col()
            .items_center()
            .gap(space::sm())
            .when(
                layout.scrollable,
                gpui_kit::StatefulInteractiveElement::overflow_y_scroll,
            )
            .on_drag_move::<TileDrag>(cx.listener(
                move |this, event: &DragMoveEvent<TileDrag>, _window, cx| {
                    this.tile_drag_move(event, cx);
                },
            ))
            .on_drop::<TileDrag>(cx.listener(move |this, drag: &TileDrag, _window, cx| {
                this.tile_drop(*drag, cx);
            }))
            .children(tiles);
        let list = match insert_index {
            Some(slot) => {
                let rem = tokens::rem_size();
                let slot_index = u16::try_from(slot).map_or(f32::from(u16::MAX), f32::from);
                let center = (space::tile() + space::sm()).to_pixels(rem) * slot_index
                    - space::sm().to_pixels(rem) * 0.5;
                let top = (center - border_width::ring() * 0.5).max(Pixels::from(0.0));
                list.child(
                    div()
                        .absolute()
                        .left(Pixels::from(0.0))
                        .top(top)
                        .w_full()
                        .h(border_width::ring())
                        .rounded(radius::full())
                        .bg(ring_color),
                )
            }
            None => list,
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .p(space::sm())
            .rounded(radius::dock())
            .bg(cx.theme().background)
            .shadow(shadow::lg(app_tokens.shadow_color))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(radius::dock())
                    .border_1()
                    .border_color(border_color),
            )
            .when(drop_ring, |element| {
                element.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(radius::dock())
                        .border(border_width::ring())
                        .border_color(ring_color),
                )
            })
            .child(
                div()
                    .absolute()
                    .top(border_width::hairline())
                    .left(space::sm())
                    .right(space::sm())
                    .h(border_width::hairline())
                    .rounded(radius::full())
                    .bg(app_tokens.glass_highlight),
            )
            .child(list)
    }

    fn overlay(&self, index: usize, centered: bool, child: impl IntoElement) -> Div {
        let overlay = div()
            .absolute()
            .left(self.metrics.overlay_left())
            .top(self.metrics.overlay_top(index))
            .child(child);
        if centered {
            overlay.h(self.metrics.tile()).flex().items_center()
        } else {
            overlay
        }
    }

    fn tooltip_message(&self, entries: &[EntryView]) -> Option<(usize, SharedString)> {
        if !self.tooltip_visible {
            return None;
        }
        self.tooltip_index.and_then(|index| {
            if let Some(entry) = entries.get(index) {
                Some((index, entry.name.clone()))
            } else if entries.is_empty() && index == 0 {
                Some((index, SharedString::from("Drop an app here")))
            } else {
                None
            }
        })
    }
}

impl Render for DockApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.tile_drag.is_some() && !cx.has_active_drag() {
            self.reset_after_drop(None);
        }
        let entries: Vec<_> = self
            .state
            .read(cx)
            .entries()
            .iter()
            .map(|entry| EntryView {
                id: entry.id.clone(),
                name: entry.name.clone(),
                is_missing: entry.is_missing,
                icon: entry.icon.clone(),
                main_color: entry.main_color,
                running: entry.running,
            })
            .collect();
        let config_error = self.state.read(cx).config_error();
        let app_count = entries.len();
        let layout = self.metrics.layout(app_count, self.monitor.dock_screen());
        let tiles = self.render_tiles(&entries, cx);
        let drop_ring = self.external_drag.is_some();
        let insert_index = self
            .external_drag
            .map(|drag| drag.insert_index)
            .or_else(|| self.tile_drag.map(|drag| drag.insert_index));
        let pill = Self::render_pill(layout, tiles, drop_ring, insert_index, cx);

        let mut dock = div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .child(div().w(space::shadow_margin()))
            .child(
                div()
                    .relative()
                    .w(self.metrics.dock_width())
                    .h(layout.pill_height)
                    .child(pill),
            );

        let tooltip_message = if self.context_menu.is_some() || self.external_drag.is_some() {
            None
        } else {
            self.tooltip_message(&entries)
        };
        if let Some((index, message)) = tooltip_message {
            let tooltip = tooltip_box(message, cx).with_animation(
                ElementId::NamedInteger("dock-tooltip".into(), self.tooltip_epoch),
                Animation::new(duration::tooltip()).with_easing(easing::ease_out),
                gpui_kit::Styled::opacity,
            );
            dock = dock.child(self.overlay(index, true, tooltip));
        }

        if let Some(notice) = &self.notice {
            let index = notice.index;
            let notice = notice_box(notice.message.clone(), cx);
            dock = dock.child(self.overlay(index, false, notice));
        }

        if let Some(message) = config_error {
            let notice = notice_box(message, cx);
            dock = dock.child(self.overlay(0, false, notice));
        }

        if let Some(index) = self.context_menu
            && let Some(menu) = self.render_context_menu(index, app_count, cx)
        {
            dock = dock.child(menu);
        }

        let visibility = self.visibility;
        let slide = self.metrics.slide_distance();
        if visibility.animated && (visibility.from - visibility.to).abs() > f32::EPSILON {
            let from = visibility.from;
            let to = visibility.to;
            dock.with_animation(
                ElementId::NamedInteger("dock-visibility".into(), visibility.epoch),
                Animation::new(duration::dock()).with_easing(easing::ease_out),
                move |element, delta| {
                    let fraction = (from + (to - from) * delta).clamp(0.0, 1.0);
                    element
                        .opacity(fraction)
                        .left(slide_offset(slide, fraction))
                },
            )
            .into_any_element()
        } else {
            dock.opacity(visibility.to)
                .left(slide_offset(slide, visibility.to))
                .into_any_element()
        }
    }
}

fn hover_trigger_elapsed(
    in_trigger_zone: bool,
    trigger_since: &mut Option<Instant>,
    delay: Duration,
    now: Instant,
) -> bool {
    if !in_trigger_zone {
        *trigger_since = None;
        return false;
    }
    let since = *trigger_since.get_or_insert(now);
    now.saturating_duration_since(since) >= delay
}

fn resolve_dock_visibility(
    behavior: DockBehavior,
    triggered: bool,
    interacting: bool,
    reveal_until: &mut Option<Instant>,
    now: Instant,
    hide_timeout: Duration,
) -> bool {
    match behavior {
        DockBehavior::Visible => {
            *reveal_until = None;
            true
        }
        DockBehavior::Hidden => {
            *reveal_until = None;
            false
        }
        DockBehavior::Hover => {
            if triggered || interacting {
                *reveal_until = Some(now + hide_timeout);
                true
            } else {
                let visible = reveal_until.is_some_and(|deadline| now < deadline);
                if !visible {
                    *reveal_until = None;
                }
                visible
            }
        }
    }
}

fn slide_offset(slide: Pixels, visible_fraction: f32) -> Pixels {
    Pixels::from(-f32::from(slide) * (1.0 - visible_fraction))
}

fn resolve_monitor_selection(selection: MonitorSelection) -> Option<MonitorInfo> {
    monitor::active_monitors()
        .ok()
        .and_then(|monitors| monitor::resolve_monitor(selection, &monitors))
        .or_else(|| monitor::primary_monitor().ok())
}

fn insert_index_for_y(y: Pixels, metrics: DockMetrics, app_count: usize) -> usize {
    let step = metrics.tile() + metrics.gap();
    let mut insert = 0;
    while insert < app_count {
        let index = u16::try_from(insert).map_or(f32::from(u16::MAX), f32::from);
        let center = metrics.list_top() + step * index + metrics.tile() * 0.5;
        if y > center {
            insert += 1;
        } else {
            break;
        }
    }
    insert
}

fn moved_index(from: usize, insert_slot: usize) -> usize {
    if insert_slot > from {
        insert_slot.saturating_sub(1)
    } else {
        insert_slot
    }
}

fn reset_dropped_tile_state(
    hovered: &mut Option<usize>,
    pressed: &mut Option<usize>,
    motions: &mut Vec<TileMotion>,
    reorder: Option<(usize, usize)>,
) {
    *hovered = None;
    *pressed = None;
    if let Some((from, to)) = reorder
        && from != to
        && let Some(motion) = motions.get(from).copied()
    {
        motions.remove(from);
        let target = to.min(motions.len());
        motions.insert(target, motion);
    }
}

fn tooltip_box(message: SharedString, cx: &mut Context<DockApp>) -> Div {
    let app_tokens = *cx.global::<AppTokens>();
    let background = cx.theme().popover;
    let foreground = cx.theme().popover_foreground;
    let border = cx.theme().border;
    div()
        .max_w(space::tooltip_max_width())
        .pl(space::md())
        .pr(space::md())
        .py(space::tooltip_padding_y())
        .rounded(radius::md())
        .border_1()
        .border_color(border)
        .bg(background)
        .text_color(foreground)
        .text_size(font_size::xs())
        .line_height(font_size::line_xs())
        .font_weight(font_weight::medium())
        .truncate()
        .shadow(shadow::md(app_tokens.shadow_color))
        .child(message)
}

fn notice_box(message: SharedString, cx: &mut Context<DockApp>) -> Div {
    let app_tokens = *cx.global::<AppTokens>();
    let background = cx.theme().popover;
    let border = cx.theme().danger;
    div()
        .w(space::tooltip_max_width())
        .pl(space::md())
        .pr(space::md())
        .py(space::tooltip_padding_y())
        .rounded(radius::md())
        .border_1()
        .border_color(border)
        .bg(background)
        .text_color(border)
        .text_size(font_size::xs())
        .line_height(font_size::line_xs())
        .font_weight(font_weight::medium())
        .shadow(shadow::md(app_tokens.shadow_color))
        .child(message)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn insert_index_follows_tile_centers() {
        let metrics = DockMetrics::from_tokens();
        assert_eq!(insert_index_for_y(Pixels::from(0.0), metrics, 3), 0);
        assert_eq!(insert_index_for_y(Pixels::from(64.0), metrics, 3), 0);
        assert_eq!(insert_index_for_y(Pixels::from(65.0), metrics, 3), 1);
        assert_eq!(insert_index_for_y(Pixels::from(121.0), metrics, 3), 2);
        assert_eq!(insert_index_for_y(Pixels::from(200.0), metrics, 3), 3);
        assert_eq!(insert_index_for_y(Pixels::from(50.0), metrics, 0), 0);
    }

    #[test]
    fn moved_index_adjusts_after_removal() {
        assert_eq!(moved_index(0, 2), 1);
        assert_eq!(moved_index(2, 0), 0);
        assert_eq!(moved_index(1, 1), 1);
    }

    #[test]
    fn hover_trigger_waits_for_configured_delay() {
        let now = Instant::now();
        let mut trigger_since = None;
        let delay = Duration::from_millis(200);

        assert!(!hover_trigger_elapsed(true, &mut trigger_since, delay, now));
        assert!(!hover_trigger_elapsed(
            true,
            &mut trigger_since,
            delay,
            now + Duration::from_millis(199)
        ));
        assert!(hover_trigger_elapsed(
            true,
            &mut trigger_since,
            delay,
            now + Duration::from_millis(200)
        ));
    }

    #[test]
    fn hover_trigger_resets_after_cursor_leaves_zone() {
        let now = Instant::now();
        let mut trigger_since = None;
        let delay = Duration::from_millis(200);

        assert!(!hover_trigger_elapsed(true, &mut trigger_since, delay, now));
        assert!(!hover_trigger_elapsed(
            false,
            &mut trigger_since,
            delay,
            now + Duration::from_millis(150)
        ));
        assert!(!hover_trigger_elapsed(
            true,
            &mut trigger_since,
            delay,
            now + Duration::from_millis(150)
        ));
        assert!(!hover_trigger_elapsed(
            true,
            &mut trigger_since,
            delay,
            now + Duration::from_millis(349)
        ));
        assert!(hover_trigger_elapsed(
            true,
            &mut trigger_since,
            delay,
            now + Duration::from_millis(350)
        ));
    }

    #[test]
    fn zero_hover_trigger_reveals_immediately() {
        let now = Instant::now();
        let mut trigger_since = None;

        assert!(hover_trigger_elapsed(
            true,
            &mut trigger_since,
            Duration::ZERO,
            now
        ));
    }

    #[test]
    fn reveal_grace_holds_visibility_until_timeout() {
        let now = Instant::now();
        let mut reveal_until = None;
        let timeout = Duration::from_secs(1);

        assert!(resolve_dock_visibility(
            DockBehavior::Hover,
            true,
            false,
            &mut reveal_until,
            now,
            timeout
        ));
        assert!(resolve_dock_visibility(
            DockBehavior::Hover,
            false,
            false,
            &mut reveal_until,
            now + Duration::from_millis(999),
            timeout
        ));
        assert!(!resolve_dock_visibility(
            DockBehavior::Hover,
            false,
            false,
            &mut reveal_until,
            now + Duration::from_millis(1001),
            timeout
        ));
        assert_eq!(reveal_until, None);
    }

    #[test]
    fn configured_hide_timeout_controls_reveal_grace() {
        let now = Instant::now();
        let mut reveal_until = None;
        let timeout = Duration::from_millis(2500);

        assert!(resolve_dock_visibility(
            DockBehavior::Hover,
            true,
            false,
            &mut reveal_until,
            now,
            timeout
        ));
        assert!(resolve_dock_visibility(
            DockBehavior::Hover,
            false,
            false,
            &mut reveal_until,
            now + Duration::from_millis(2499),
            timeout
        ));
        assert!(!resolve_dock_visibility(
            DockBehavior::Hover,
            false,
            false,
            &mut reveal_until,
            now + Duration::from_millis(2501),
            timeout
        ));
        assert_eq!(reveal_until, None);
    }

    #[test]
    fn dock_interaction_extends_reveal_grace() {
        let now = Instant::now();
        let mut reveal_until = None;
        let timeout = Duration::from_secs(1);

        assert!(resolve_dock_visibility(
            DockBehavior::Hover,
            true,
            false,
            &mut reveal_until,
            now,
            timeout
        ));
        assert!(resolve_dock_visibility(
            DockBehavior::Hover,
            false,
            true,
            &mut reveal_until,
            now + Duration::from_millis(500),
            timeout
        ));
        assert!(resolve_dock_visibility(
            DockBehavior::Hover,
            false,
            false,
            &mut reveal_until,
            now + Duration::from_millis(1400),
            timeout
        ));
        assert!(!resolve_dock_visibility(
            DockBehavior::Hover,
            false,
            false,
            &mut reveal_until,
            now + Duration::from_millis(1501),
            timeout
        ));
    }

    #[test]
    fn visible_and_hidden_behaviors_ignore_reveal_grace() {
        let now = Instant::now();
        let mut reveal_until = Some(now + duration::reveal_timeout());
        let timeout = duration::reveal_timeout();

        assert!(resolve_dock_visibility(
            DockBehavior::Visible,
            false,
            false,
            &mut reveal_until,
            now,
            timeout
        ));
        assert_eq!(reveal_until, None);
        assert!(!resolve_dock_visibility(
            DockBehavior::Hidden,
            true,
            true,
            &mut reveal_until,
            now,
            timeout
        ));
        assert_eq!(reveal_until, None);
    }

    #[test]
    fn drop_resets_slot_interactions_and_moves_motion_with_tile() {
        let motion = |id| TileMotion {
            id,
            ..TileMotion::default()
        };
        let mut hovered = Some(0);
        let mut pressed = Some(1);
        let mut motions = vec![motion(1), motion(2), motion(3)];

        reset_dropped_tile_state(&mut hovered, &mut pressed, &mut motions, Some((0, 2)));

        assert_eq!(hovered, None);
        assert_eq!(pressed, None);
        let ids: Vec<_> = motions.iter().map(|motion| motion.id).collect();
        assert_eq!(ids, [2, 3, 1]);

        let mut hovered = Some(2);
        let mut pressed = Some(0);
        let mut motions = vec![motion(4), motion(5), motion(6)];
        reset_dropped_tile_state(&mut hovered, &mut pressed, &mut motions, Some((2, 0)));
        assert_eq!(hovered, None);
        assert_eq!(pressed, None);
        let ids: Vec<_> = motions.iter().map(|motion| motion.id).collect();
        assert_eq!(ids, [6, 4, 5]);

        let mut hovered = Some(1);
        let mut pressed = Some(1);
        let mut motions = vec![motion(7), motion(8)];
        reset_dropped_tile_state(&mut hovered, &mut pressed, &mut motions, None);
        assert_eq!(hovered, None);
        assert_eq!(pressed, None);
        let ids: Vec<_> = motions.iter().map(|motion| motion.id).collect();
        assert_eq!(ids, [7, 8]);
    }
}
