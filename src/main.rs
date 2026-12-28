#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::cell::RefCell;
use std::rc::Rc;

use anyhow::Result;
use dockx::app::{DockApp, WINDOW_TITLE};
use dockx::assets::Assets;
use dockx::ffi::instance::{InstanceError, InstanceGuard};
use dockx::ffi::{monitor, startup, window};
use dockx::layout::DockMetrics;
use dockx::pages::settings::{SETTINGS_WINDOW_TITLE, SettingsPage};
use dockx::providers::dock_state::{DockState, DockStateGlobal};
use dockx::theme::tokens::{duration, layout_size};
use dockx::theme::{self, Mode};
use dockx::tray::{TrayAction, TrayGuard};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyWindowHandle, App, Bounds, Pixels, TitlebarOptions, WindowBackgroundAppearance,
    WindowBounds, WindowKind, WindowOptions, point, size, transparent_black,
};

fn main() {
    tracing_subscriber::fmt().init();

    let _instance = match InstanceGuard::acquire() {
        Ok(guard) => guard,
        Err(InstanceError::AlreadyRunning) => return,
        Err(error) => {
            tracing::error!(%error, "could not acquire single-instance lock");
            return;
        }
    };

    gpui_kit::application().with_assets(Assets).run(|cx| {
        if let Err(error) = start(cx) {
            tracing::error!(%error, "dock startup failed");
            cx.quit();
        }
    });
}

fn start(cx: &mut App) -> Result<()> {
    gpui_kit::init(cx);
    Assets::load_fonts(cx)?;
    theme::apply::apply(Mode::from(cx.window_appearance()), cx);

    let metrics = DockMetrics::from_tokens();
    let state = cx.new(DockState::load);
    cx.set_global::<DockStateGlobal>(DockStateGlobal(state.clone()));
    let config = state.read(cx).config().clone();
    if state.read(cx).config_error().is_none()
        && let Ok(executable) = std::env::current_exe()
        && let Err(error) = startup::sync_start_at_login(config.start_at_login, &executable)
    {
        tracing::warn!(%error, "could not sync start-at-login setting");
    }

    let monitors = monitor::active_monitors().unwrap_or_else(|error| {
        tracing::warn!(%error, "could not enumerate display monitors");
        Vec::new()
    });
    let selected = monitor::resolve_monitor(config.monitor, &monitors)
        .or_else(|| monitor::primary_monitor().ok())
        .ok_or_else(|| anyhow::anyhow!("no active display monitor found"))?;
    let screen = selected.dock_screen();
    let app_count = state.read(cx).app_count();
    let layout = metrics.layout(app_count, screen);

    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(layout.bounds())),
        titlebar: Some(TitlebarOptions {
            title: Some(WINDOW_TITLE.into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };

    gpui_kit::open_window(options, cx, move |window, cx| {
        let region = metrics.hit_region(layout.pill_height, selected.scale_factor);
        if let Err(error) = window::enable_click_through(WINDOW_TITLE, region) {
            tracing::error!(%error, "could not enable dock click-through");
        }
        let dock = cx.new(|cx| DockApp::new(state.clone(), metrics, selected.clone(), window, cx));
        window.defer(cx, |window, cx| {
            gpui_kit::base::Root::update(window, cx, |root, _window, cx| {
                root.style().background = Some(transparent_black().into());
                cx.notify();
            });
        });
        dock
    })
    .detach_and_log_err(cx);

    spawn_tray(cx);
    Ok(())
}

fn spawn_tray(cx: &mut App) {
    let tray = match TrayGuard::new() {
        Ok(tray) => tray,
        Err(error) => {
            tracing::warn!(%error, "could not create system tray icon");
            return;
        }
    };
    let settings_window = Rc::new(RefCell::new(None::<AnyWindowHandle>));
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(duration::tray_poll()).await;
            let actions = tray.poll_actions();
            for action in actions {
                match action {
                    TrayAction::Settings => {
                        let slot = settings_window.clone();
                        cx.update(|cx| open_settings_window(cx, &slot));
                    }
                    TrayAction::Exit => {
                        drop(tray);
                        cx.update(|cx| cx.quit());
                        return;
                    }
                }
            }
        }
    })
    .detach();
}

fn open_settings_window(cx: &mut App, slot: &Rc<RefCell<Option<AnyWindowHandle>>>) {
    let existing = *slot.borrow();
    if let Some(handle) = existing {
        let activated = handle.update(cx, |_, window, cx| {
            window.activate_window();
            cx.activate(true);
        });
        if activated.is_ok() {
            return;
        }
        slot.borrow_mut().take();
    }
    let bounds = settings_window_bounds();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(SETTINGS_WINDOW_TITLE.into()),
            appears_transparent: false,
            traffic_light_position: None,
        }),
        focus: true,
        show: true,
        kind: WindowKind::Normal,
        is_movable: true,
        is_resizable: true,
        is_minimizable: true,
        window_background: WindowBackgroundAppearance::Opaque,
        window_min_size: Some(size(
            layout_size::settings_min_width(),
            layout_size::settings_min_height(),
        )),
        ..Default::default()
    };
    let handle_slot = Rc::clone(slot);
    gpui_kit::open_window(options, cx, move |settings_window, cx| {
        handle_slot
            .borrow_mut()
            .replace(settings_window.window_handle());
        if let Err(error) = window::set_window_icon(SETTINGS_WINDOW_TITLE) {
            tracing::warn!(%error, "could not set settings window icon");
        }
        cx.new(|cx| SettingsPage::new(settings_window, cx))
    })
    .detach_and_log_err(cx);
}

fn settings_window_bounds() -> Bounds<Pixels> {
    let desired_width = layout_size::settings_window_width();
    let fallback = Bounds::new(
        point(Pixels::from(0.0), Pixels::from(0.0)),
        size(desired_width, layout_size::settings_min_height()),
    );
    let Ok(monitor) = monitor::primary_monitor() else {
        return fallback;
    };
    let work = monitor.dock_screen().work;
    let work_width = f32::from(work.size.width);
    let work_height = f32::from(work.size.height);
    let width = f32::from(desired_width).min(work_width);
    let height = f32::from(layout_size::settings_min_height()).min(work_height);
    let x = f32::from(work.origin.x) + (work_width - width) / 2.0;
    let y = f32::from(work.origin.y) + (work_height - height) / 2.0;
    Bounds::new(
        point(Pixels::from(x), Pixels::from(y)),
        size(Pixels::from(width), Pixels::from(height)),
    )
}
