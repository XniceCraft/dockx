use std::ffi::c_void;
use std::mem::size_of;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, POINT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromWindow};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GWL_EXSTYLE, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, IsZoomed, SW_MINIMIZE, SW_RESTORE, SetForegroundWindow, ShowWindow,
    WINDOW_EX_STYLE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, PWSTR};

use crate::ffi::monitor::{PixelPoint, PixelRect};
use crate::theme::tokens;
use crate::types::config::{DockBehavior, DockConfig, TriggerZone};

const PATH_BUFFER_LEN: usize = 32_768;
const CLASS_BUFFER_LEN: usize = 128;
const EDGE_TRIGGER_TOLERANCE: i32 = tokens::EDGE_TRIGGER_WIDTH;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppWindow {
    pub hwnd: isize,
    pub executable: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WindowSnapshot {
    pub windows: Vec<AppWindow>,
    pub foreground: Option<isize>,
}

struct EnumContext {
    windows: Vec<AppWindow>,
    current_pid: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopWindow {
    pub hwnd: isize,
    pub executable: String,
    pub maximized: bool,
    pub fullscreen: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoHideSnapshot {
    pub top_window: Option<TopWindow>,
    pub cursor: Option<PixelPoint>,
}

struct TopWindowContext {
    current_pid: u32,
    dock_monitor: isize,
    monitor_rect: PixelRect,
    found: Option<TopWindow>,
}

pub fn normalize_executable_path(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").to_lowercase()
}

pub fn snapshot() -> WindowSnapshot {
    let mut context = EnumContext {
        windows: Vec::new(),
        current_pid: current_process_id(),
    };
    if let Err(error) = enumerate_windows(&mut context) {
        tracing::warn!(%error, "could not enumerate open windows");
    }
    let foreground = foreground_window().map(|window| window.0 as isize);
    WindowSnapshot {
        windows: context.windows,
        foreground,
    }
}

pub fn focus_or_restore_window(hwnd: isize) {
    let window = HWND(hwnd as *mut c_void);
    if window_is_minimized(window) {
        restore_window(window);
    }
    activate_window(window);
}

pub fn minimize_window(hwnd: isize) {
    let window = HWND(hwnd as *mut c_void);
    minimize_window_handle(window);
}

pub fn auto_hide_snapshot(dock_monitor: isize, monitor_rect: PixelRect) -> AutoHideSnapshot {
    AutoHideSnapshot {
        top_window: top_window_on_monitor(dock_monitor, monitor_rect),
        cursor: cursor_position(),
    }
}

fn is_excluded_window(top_window: Option<&TopWindow>, config: &DockConfig) -> bool {
    top_window.is_some_and(|window| {
        config
            .excluded_apps
            .iter()
            .any(|app| normalize_executable_path(&app.path) == window.executable)
    })
}

pub(crate) fn dock_behavior(top_window: Option<&TopWindow>, config: &DockConfig) -> DockBehavior {
    if is_excluded_window(top_window, config) {
        return DockBehavior::Hidden;
    }
    let Some(window) = top_window else {
        return config.desktop_behavior;
    };
    if window.fullscreen {
        config.fullscreen_behavior
    } else if window.maximized {
        config.app_maximized_behavior
    } else {
        config.app_open_behavior
    }
}

pub(crate) fn in_trigger_zone(
    cursor: PixelPoint,
    monitor_rect: PixelRect,
    zone: TriggerZone,
) -> bool {
    if cursor.x < monitor_rect.left
        || cursor.x > monitor_rect.left.saturating_add(EDGE_TRIGGER_TOLERANCE)
    {
        return false;
    }
    let height = i64::from(monitor_rect.height());
    let band_height = height * i64::from(trigger_zone_percent(zone)) / 100;
    let band_top = i64::from(monitor_rect.top) + (height - band_height) / 2;
    let band_bottom = band_top + band_height;
    let y = i64::from(cursor.y);
    y >= band_top && y <= band_bottom
}

fn trigger_zone_percent(zone: TriggerZone) -> i32 {
    match zone {
        TriggerZone::Small => tokens::trigger_zone::small_percent(),
        TriggerZone::Medium => tokens::trigger_zone::medium_percent(),
        TriggerZone::Large => tokens::trigger_zone::large_percent(),
    }
}

fn top_window_on_monitor(dock_monitor: isize, monitor_rect: PixelRect) -> Option<TopWindow> {
    let mut context = TopWindowContext {
        current_pid: current_process_id(),
        dock_monitor,
        monitor_rect,
        found: None,
    };
    if let Err(error) = enumerate_top_window(&mut context) {
        tracing::warn!(%error, "could not enumerate windows for auto-hide");
    }
    context.found
}

fn inspect_top_window(hwnd: HWND, context: &TopWindowContext) -> Option<TopWindow> {
    if window_is_minimized(hwnd) || is_ignored_window_class(hwnd) {
        return None;
    }
    if window_monitor(hwnd)? != context.dock_monitor {
        return None;
    }
    let executable = window_executable(hwnd, context.current_pid)?;
    Some(TopWindow {
        hwnd: hwnd.0 as isize,
        executable,
        maximized: window_is_maximized(hwnd),
        fullscreen: window_covers_monitor(hwnd, context.monitor_rect),
    })
}

fn inspect_window(hwnd: HWND, current_pid: u32) -> Option<AppWindow> {
    Some(AppWindow {
        hwnd: hwnd.0 as isize,
        executable: window_executable(hwnd, current_pid)?,
    })
}

fn window_executable(hwnd: HWND, current_pid: u32) -> Option<String> {
    if !window_is_visible(hwnd) || is_cloaked(hwnd) {
        return None;
    }
    let style = window_ex_style(hwnd);
    let tool_window = style.0 & WS_EX_TOOLWINDOW.0 != 0;
    let app_window = style.0 & WS_EX_APPWINDOW.0 != 0;
    let owned = owner_window(hwnd).is_some();
    if tool_window || (owned && !app_window) {
        return None;
    }
    let pid = window_process_id(hwnd)?;
    if pid == current_pid {
        return None;
    }
    let path = process_path(pid)?;
    Some(normalize_executable_path(&path))
}

fn process_path(pid: u32) -> Option<PathBuf> {
    let handle = open_process(pid)?;
    let path = query_process_path(handle);
    close_process_handle(handle);
    path
}

#[expect(
    unsafe_code,
    reason = "QueryFullProcessImageNameW reads the executable path of a process handle"
)]
fn query_process_path(handle: HANDLE) -> Option<PathBuf> {
    let mut buffer = vec![0_u16; PATH_BUFFER_LEN];
    let mut length = u32::try_from(buffer.len()).ok()?;
    // SAFETY: handle is a live process handle with query access, buffer is writable for PATH_BUFFER_LEN UTF-16 units, and length initially holds that capacity.
    let query = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR::from_raw(buffer.as_mut_ptr()),
            &raw mut length,
        )
    };
    query.ok()?;
    let length = usize::try_from(length).ok()?;
    let path = String::from_utf16_lossy(buffer.get(..length)?);
    Some(PathBuf::from(path))
}

#[expect(
    unsafe_code,
    reason = "EnumWindows enumerates top-level windows in Z-order"
)]
fn enumerate_windows(context: &mut EnumContext) -> windows::core::Result<()> {
    let lparam = LPARAM(std::ptr::from_mut(context).cast::<c_void>() as isize);
    // SAFETY: the context pointer in lparam stays valid for the synchronous EnumWindows call and the callback only dereferences it during that call.
    unsafe { EnumWindows(Some(enum_windows_proc), lparam) }
}

#[expect(
    unsafe_code,
    reason = "EnumWindows requires an unsafe extern callback that receives the EnumContext pointer through LPARAM"
)]
unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: lparam is the valid pointer to EnumContext passed by enumerate_windows and outlives this synchronous callback.
    let context = unsafe { &mut *(lparam.0 as *mut EnumContext) };
    if let Some(window) = inspect_window(hwnd, context.current_pid) {
        context.windows.push(window);
    }
    BOOL(1)
}

#[expect(
    unsafe_code,
    reason = "EnumWindows enumerates top-level windows in Z-order to find the top window on the dock monitor"
)]
fn enumerate_top_window(context: &mut TopWindowContext) -> windows::core::Result<()> {
    let lparam = LPARAM(std::ptr::from_mut(context).cast::<c_void>() as isize);
    // SAFETY: the context pointer in lparam stays valid for the synchronous EnumWindows call and the callback only dereferences it during that call.
    unsafe { EnumWindows(Some(enum_top_window_proc), lparam) }
}

#[expect(
    unsafe_code,
    reason = "EnumWindows requires an unsafe extern callback that receives the TopWindowContext pointer through LPARAM"
)]
unsafe extern "system" fn enum_top_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: lparam is the valid pointer to TopWindowContext passed by enumerate_top_window and outlives this synchronous callback.
    let context = unsafe { &mut *(lparam.0 as *mut TopWindowContext) };
    if context.found.is_none()
        && let Some(window) = inspect_top_window(hwnd, context)
    {
        context.found = Some(window);
    }
    BOOL(1)
}

#[expect(
    unsafe_code,
    reason = "MonitorFromWindow identifies which monitor owns a top-level window"
)]
fn window_monitor(hwnd: HWND) -> Option<isize> {
    // SAFETY: hwnd is a top-level window handle provided by EnumWindows and MONITOR_DEFAULTTONULL returns an invalid handle instead of a wrong monitor.
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL) };
    (!monitor.is_invalid()).then_some(monitor.0 as isize)
}

#[expect(
    unsafe_code,
    reason = "GetClassNameW reads the window class name to skip desktop, taskbar and dock windows"
)]
fn window_class_name(hwnd: HWND) -> Option<String> {
    let mut buffer = [0_u16; CLASS_BUFFER_LEN];
    // SAFETY: hwnd is a top-level window handle and buffer is a writable array of CLASS_BUFFER_LEN UTF-16 units.
    let length = unsafe { GetClassNameW(hwnd, &mut buffer) };
    let length = usize::try_from(length).ok()?;
    if length == 0 {
        return None;
    }
    Some(String::from_utf16_lossy(buffer.get(..length)?))
}

fn is_ignored_window_class(hwnd: HWND) -> bool {
    window_class_name(hwnd).is_some_and(|class| {
        class.eq_ignore_ascii_case("Progman")
            || class.eq_ignore_ascii_case("WorkerW")
            || class.eq_ignore_ascii_case("Shell_TrayWnd")
            || class.eq_ignore_ascii_case("Shell_SecondaryTrayWnd")
    })
}

#[expect(
    unsafe_code,
    reason = "IsZoomed detects whether the top window on the dock monitor is maximized"
)]
fn window_is_maximized(hwnd: HWND) -> bool {
    // SAFETY: hwnd is a top-level window handle provided by EnumWindows.
    unsafe { IsZoomed(hwnd) }.as_bool()
}

#[expect(
    unsafe_code,
    reason = "GetWindowRect reads the top window bounds to detect full-screen windows"
)]
fn window_rect(hwnd: HWND) -> Option<PixelRect> {
    let mut rect = windows::Win32::Foundation::RECT::default();
    // SAFETY: hwnd is a top-level window handle and rect is a valid writable RECT.
    unsafe { GetWindowRect(hwnd, &raw mut rect) }.ok()?;
    Some(PixelRect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    })
}

fn window_covers_monitor(hwnd: HWND, monitor_rect: PixelRect) -> bool {
    window_rect(hwnd).is_some_and(|rect| rect.covers(monitor_rect))
}

#[expect(
    unsafe_code,
    reason = "GetCursorPos reads the physical cursor position for edge-hover reveal"
)]
pub(crate) fn cursor_position() -> Option<PixelPoint> {
    let mut point = POINT::default();
    // SAFETY: point is a valid writable POINT and GetCursorPos takes no other preconditions.
    unsafe { GetCursorPos(&raw mut point) }.ok()?;
    Some(PixelPoint {
        x: point.x,
        y: point.y,
    })
}

#[expect(
    unsafe_code,
    reason = "GetCurrentProcessId identifies the dock process so its own windows are skipped"
)]
fn current_process_id() -> u32 {
    // SAFETY: GetCurrentProcessId takes no arguments and always returns the calling process id.
    unsafe { GetCurrentProcessId() }
}

#[expect(
    unsafe_code,
    reason = "IsWindowVisible filters out hidden top-level windows"
)]
fn window_is_visible(hwnd: HWND) -> bool {
    // SAFETY: hwnd is a top-level window handle provided by EnumWindows.
    unsafe { IsWindowVisible(hwnd) }.as_bool()
}

#[expect(
    unsafe_code,
    reason = "GetWindowLongPtrW reads the extended window style used to filter tool and app windows"
)]
fn window_ex_style(hwnd: HWND) -> WINDOW_EX_STYLE {
    // SAFETY: hwnd is a top-level window handle provided by EnumWindows and GWL_EXSTYLE is a valid style index.
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
    WINDOW_EX_STYLE(u32::try_from(raw).unwrap_or(0))
}

#[expect(
    unsafe_code,
    reason = "GetWindow with GW_OWNER detects owned windows that are not separate taskbar apps"
)]
fn owner_window(hwnd: HWND) -> Option<HWND> {
    // SAFETY: hwnd is a top-level window handle provided by EnumWindows and GW_OWNER is a valid command.
    let owner = unsafe { GetWindow(hwnd, GW_OWNER) }.ok()?;
    (!owner.is_invalid()).then_some(owner)
}

#[expect(
    unsafe_code,
    reason = "DwmGetWindowAttribute with DWMWA_CLOAKED detects hidden UWP and suspended windows"
)]
fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0_u32;
    let size = u32::try_from(size_of::<u32>()).unwrap_or(0);
    // SAFETY: hwnd is a top-level window handle or the foreground window, cloaked is a writable u32, and size is its byte length.
    let result = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast::<c_void>(),
            size,
        )
    };
    result.is_ok() && cloaked != 0
}

#[expect(
    unsafe_code,
    reason = "GetWindowThreadProcessId resolves the process that owns a top-level window"
)]
fn window_process_id(hwnd: HWND) -> Option<u32> {
    let mut pid = 0_u32;
    // SAFETY: hwnd is a top-level window handle and pid is a writable u32 for the process id.
    let thread_id = unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    (thread_id != 0 && pid != 0).then_some(pid)
}

#[expect(
    unsafe_code,
    reason = "OpenProcess acquires a limited-query handle to read a window's executable path"
)]
fn open_process(pid: u32) -> Option<HANDLE> {
    // SAFETY: pid comes from a live window, no handle inheritance is requested, and PROCESS_QUERY_LIMITED_INFORMATION is the minimal access right needed.
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()
}

#[expect(
    unsafe_code,
    reason = "CloseHandle releases the process handle opened by OpenProcess"
)]
fn close_process_handle(handle: HANDLE) {
    // SAFETY: handle was returned by open_process and is closed exactly once on this path.
    let _ = unsafe { CloseHandle(handle) };
}

#[expect(
    unsafe_code,
    reason = "GetForegroundWindow identifies the focused top-level window"
)]
fn foreground_window() -> Option<HWND> {
    // SAFETY: GetForegroundWindow takes no arguments and returns a handle or null.
    let window = unsafe { GetForegroundWindow() };
    (!window.is_invalid()).then_some(window)
}

#[expect(
    unsafe_code,
    reason = "IsIconic detects whether a target window is minimized before restoring it"
)]
fn window_is_minimized(hwnd: HWND) -> bool {
    // SAFETY: hwnd is a window handle stored by the dock; Win32 returns false for invalid handles.
    unsafe { IsIconic(hwnd) }.as_bool()
}

#[expect(unsafe_code, reason = "ShowWindow restores a minimized target window")]
fn restore_window(hwnd: HWND) {
    // SAFETY: hwnd is a window handle requested by the user; SW_RESTORE activates and restores it, and invalid handles are ignored.
    let _ = unsafe { ShowWindow(hwnd, SW_RESTORE) };
}

#[expect(
    unsafe_code,
    reason = "SetForegroundWindow brings the target window to the foreground"
)]
fn activate_window(hwnd: HWND) {
    // SAFETY: hwnd is a window handle requested by the user; SetForegroundWindow returns false when the system denies focus and cannot cause memory unsafety.
    let _ = unsafe { SetForegroundWindow(hwnd) };
}

#[expect(unsafe_code, reason = "ShowWindow minimizes the focused target window")]
fn minimize_window_handle(hwnd: HWND) {
    // SAFETY: hwnd is the focused window handle from the dock's snapshot; SW_MINIMIZE minimizes it and invalid handles are ignored.
    let _ = unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::types::config::ExcludedApp;

    fn monitor_rect() -> PixelRect {
        PixelRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        }
    }

    fn top_window(executable: &str, maximized: bool, fullscreen: bool) -> TopWindow {
        TopWindow {
            hwnd: 1,
            executable: normalize_executable_path(Path::new(executable)),
            maximized,
            fullscreen,
        }
    }

    #[test]
    fn default_behaviors_match_context() {
        let config = DockConfig::default();
        let open = top_window(r"C:\Apps\Editor.exe", false, false);
        let maximized = top_window(r"C:\Apps\Editor.exe", true, false);
        let fullscreen = top_window(r"C:\Apps\Player.exe", false, true);

        assert_eq!(dock_behavior(None, &config), DockBehavior::Visible);
        assert_eq!(dock_behavior(Some(&open), &config), DockBehavior::Visible);
        assert_eq!(
            dock_behavior(Some(&maximized), &config),
            DockBehavior::Hover
        );
        assert_eq!(
            dock_behavior(Some(&fullscreen), &config),
            DockBehavior::Hidden
        );
    }

    #[test]
    fn configured_behaviors_match_context() {
        let config = DockConfig {
            desktop_behavior: DockBehavior::Hidden,
            app_open_behavior: DockBehavior::Hover,
            app_maximized_behavior: DockBehavior::Visible,
            fullscreen_behavior: DockBehavior::Hover,
            ..DockConfig::default()
        };
        let open = top_window(r"C:\Apps\Editor.exe", false, false);
        let maximized = top_window(r"C:\Apps\Editor.exe", true, false);
        let fullscreen = top_window(r"C:\Apps\Player.exe", false, true);

        assert_eq!(dock_behavior(None, &config), DockBehavior::Hidden);
        assert_eq!(dock_behavior(Some(&open), &config), DockBehavior::Hover);
        assert_eq!(
            dock_behavior(Some(&maximized), &config),
            DockBehavior::Visible
        );
        assert_eq!(
            dock_behavior(Some(&fullscreen), &config),
            DockBehavior::Hover
        );
    }

    #[test]
    fn fullscreen_takes_precedence_over_maximized() {
        let window = top_window(r"C:\Apps\Player.exe", true, true);
        let config = DockConfig {
            app_maximized_behavior: DockBehavior::Visible,
            fullscreen_behavior: DockBehavior::Hidden,
            ..DockConfig::default()
        };
        assert_eq!(dock_behavior(Some(&window), &config), DockBehavior::Hidden);
    }

    #[test]
    fn excluded_app_is_always_hidden() {
        let window = top_window(r"C:\Apps\Steam.exe", false, false);
        let config = DockConfig {
            app_open_behavior: DockBehavior::Visible,
            excluded_apps: vec![ExcludedApp {
                name: "Steam".into(),
                path: PathBuf::from(r"C:\Apps\Steam.exe"),
            }],
            ..DockConfig::default()
        };
        assert_eq!(dock_behavior(Some(&window), &config), DockBehavior::Hidden);
    }

    #[test]
    fn trigger_zone_sizes_are_centered_on_monitor_height() {
        let rect = monitor_rect();
        let small = DockConfig {
            trigger_zone: TriggerZone::Small,
            ..DockConfig::default()
        };
        let medium = DockConfig {
            trigger_zone: TriggerZone::Medium,
            ..small.clone()
        };
        let large = DockConfig {
            trigger_zone: TriggerZone::Large,
            ..small.clone()
        };
        assert!(in_trigger_zone(
            PixelPoint { x: 0, y: 540 },
            rect,
            small.trigger_zone
        ));
        assert!(!in_trigger_zone(
            PixelPoint { x: 0, y: 400 },
            rect,
            small.trigger_zone
        ));
        assert!(in_trigger_zone(
            PixelPoint { x: 0, y: 400 },
            rect,
            medium.trigger_zone
        ));
        assert!(!in_trigger_zone(
            PixelPoint { x: 0, y: 200 },
            rect,
            medium.trigger_zone
        ));
        assert!(in_trigger_zone(
            PixelPoint { x: 0, y: 200 },
            rect,
            large.trigger_zone
        ));
    }

    #[test]
    fn edge_trigger_requires_cursor_at_left_edge_band() {
        let rect = monitor_rect();
        assert!(in_trigger_zone(
            PixelPoint { x: 4, y: 540 },
            rect,
            TriggerZone::Medium
        ));
        assert!(!in_trigger_zone(
            PixelPoint { x: 5, y: 540 },
            rect,
            TriggerZone::Medium
        ));
        assert!(!in_trigger_zone(
            PixelPoint { x: -1, y: 540 },
            rect,
            TriggerZone::Medium
        ));
    }

    #[test]
    fn window_rect_covering_monitor_is_fullscreen() {
        let rect = monitor_rect();
        assert!(rect.covers(rect));
        let partial = PixelRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        assert!(!partial.covers(rect));
    }
}
