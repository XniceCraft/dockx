use std::ffi::c_void;
use std::mem::size_of;

use gpui_kit::{Bounds, Pixels, point, size};
use thiserror::Error;
use windows::Win32::Foundation::{LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MONITORINFOEXW, MonitorFromPoint,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{MONITORINFOF_PRIMARY, USER_DEFAULT_SCREEN_DPI};
use windows::core::{BOOL, Error};

use crate::layout::DockScreen;
use crate::types::config::MonitorSelection;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl PixelRect {
    pub fn width(self) -> i32 {
        self.right.saturating_sub(self.left)
    }

    pub fn height(self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }

    pub fn covers(self, other: Self) -> bool {
        self.left <= other.left
            && self.top <= other.top
            && self.right >= other.right
            && self.bottom >= other.bottom
    }

    pub fn to_logical(self, scale_factor: f32) -> Bounds<Pixels> {
        let scale = if scale_factor > 0.0 {
            f64::from(scale_factor)
        } else {
            1.0
        };
        let origin = point(
            Pixels::from(f64::from(self.left) / scale),
            Pixels::from(f64::from(self.top) / scale),
        );
        let bounds_size = size(
            Pixels::from(f64::from(self.width()) / scale),
            Pixels::from(f64::from(self.height()) / scale),
        );
        Bounds::new(origin, bounds_size)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelPoint {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MonitorInfo {
    pub handle: isize,
    pub device_name: String,
    pub monitor_rect: PixelRect,
    pub work_rect: PixelRect,
    pub is_primary: bool,
    pub scale_factor: f32,
}

impl MonitorInfo {
    pub fn dock_screen(&self) -> DockScreen {
        DockScreen {
            monitor: self.monitor_rect.to_logical(self.scale_factor),
            work: self.work_rect.to_logical(self.scale_factor),
        }
    }
}

#[derive(Debug, Error)]
pub enum MonitorError {
    #[error("could not enumerate active display monitors")]
    Enumerate(#[source] Error),
    #[error("could not read display monitor information")]
    Info(#[source] Error),
    #[error("no active display monitor was found")]
    Empty,
}

pub fn active_monitors() -> Result<Vec<MonitorInfo>, MonitorError> {
    let mut handles = Vec::<isize>::new();
    let data = LPARAM(std::ptr::from_mut(&mut handles).cast::<c_void>() as isize);
    let ok = enumerate_monitors(data);
    if !ok.as_bool() {
        return Err(MonitorError::Enumerate(Error::from_thread()));
    }
    let mut monitors = Vec::with_capacity(handles.len());
    for handle in handles {
        if let Ok(info) = monitor_info(handle) {
            monitors.push(info);
        }
    }
    if monitors.is_empty() {
        Err(MonitorError::Empty)
    } else {
        Ok(monitors)
    }
}

pub fn primary_monitor() -> Result<MonitorInfo, MonitorError> {
    let origin = POINT { x: 0, y: 0 };
    let handle = primary_monitor_handle(origin);
    if handle.is_invalid() {
        return Err(MonitorError::Info(Error::from_thread()));
    }
    monitor_info(handle.0 as isize)
}

pub fn monitor_info(handle: isize) -> Result<MonitorInfo, MonitorError> {
    let monitor = HMONITOR(handle as *mut c_void);
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = u32::try_from(size_of::<MONITORINFOEXW>()).unwrap_or(u32::MAX);
    if !query_monitor_info(monitor, &raw mut info.monitorInfo) {
        return Err(MonitorError::Info(Error::from_thread()));
    }
    let monitor_rect = PixelRect {
        left: info.monitorInfo.rcMonitor.left,
        top: info.monitorInfo.rcMonitor.top,
        right: info.monitorInfo.rcMonitor.right,
        bottom: info.monitorInfo.rcMonitor.bottom,
    };
    let work_rect = PixelRect {
        left: info.monitorInfo.rcWork.left,
        top: info.monitorInfo.rcWork.top,
        right: info.monitorInfo.rcWork.right,
        bottom: info.monitorInfo.rcWork.bottom,
    };
    Ok(MonitorInfo {
        handle,
        device_name: wide_string(&info.szDevice),
        monitor_rect,
        work_rect,
        is_primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        scale_factor: monitor_scale_factor(monitor),
    })
}

pub fn resolve_monitor(
    selection: MonitorSelection,
    monitors: &[MonitorInfo],
) -> Option<MonitorInfo> {
    let primary = monitors
        .iter()
        .find(|monitor| monitor.is_primary)
        .or_else(|| monitors.first());
    match selection {
        MonitorSelection::Primary => primary.cloned(),
        MonitorSelection::Index(index) => usize::try_from(index)
            .ok()
            .and_then(|index| index.checked_sub(1))
            .and_then(|index| monitors.get(index))
            .or(primary)
            .cloned(),
    }
}

#[expect(
    unsafe_code,
    reason = "EnumDisplayMonitors enumerates active monitors through a synchronous callback"
)]
fn enumerate_monitors(data: LPARAM) -> BOOL {
    // SAFETY: data holds a valid pointer to the handles vector for the duration of the synchronous enumeration and the callback only writes to it.
    unsafe { EnumDisplayMonitors(None, None, Some(enum_monitor_proc), data) }
}

#[expect(
    unsafe_code,
    reason = "EnumDisplayMonitors requires an unsafe extern callback that collects monitor handles"
)]
unsafe extern "system" fn enum_monitor_proc(
    monitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    // SAFETY: data is the valid handles vector pointer passed by enumerate_monitors and lives for the synchronous callback.
    let handles = unsafe { &mut *(data.0 as *mut Vec<isize>) };
    handles.push(monitor.0 as isize);
    BOOL(1)
}

#[expect(
    unsafe_code,
    reason = "GetMonitorInfoW fills the monitor rectangle, work area, flags and device name"
)]
fn query_monitor_info(monitor: HMONITOR, info: *mut MONITORINFO) -> bool {
    // SAFETY: monitor is a handle from EnumDisplayMonitors and info points to a zeroed MONITORINFOEXW with cbSize set to its size.
    unsafe { GetMonitorInfoW(monitor, info) }.as_bool()
}

#[expect(
    unsafe_code,
    reason = "MonitorFromPoint resolves the primary monitor handle for fallback selection"
)]
fn primary_monitor_handle(origin: POINT) -> HMONITOR {
    // SAFETY: origin is a valid POINT value and MONITOR_DEFAULTTOPRIMARY always requests the primary monitor.
    unsafe { MonitorFromPoint(origin, MONITOR_DEFAULTTOPRIMARY) }
}

#[expect(
    unsafe_code,
    reason = "GetDpiForMonitor reads the effective DPI used to convert monitor rects to logical pixels"
)]
fn monitor_scale_factor(monitor: HMONITOR) -> f32 {
    let mut dpi_x = 0_u32;
    let mut dpi_y = 0_u32;
    // SAFETY: monitor is a live HMONITOR and both dpi outputs are valid writable u32 values.
    let result =
        unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut dpi_x, &raw mut dpi_y) };
    if result.is_err() || dpi_x == 0 {
        return 1.0;
    }
    let dpi = u16::try_from(dpi_x).unwrap_or(1);
    let default_dpi = u16::try_from(USER_DEFAULT_SCREEN_DPI).unwrap_or(96);
    f32::from(dpi) / f32::from(default_dpi)
}

fn wide_string(wide: &[u16]) -> String {
    let length = wide
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..length])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(handle: isize, is_primary: bool) -> MonitorInfo {
        MonitorInfo {
            handle,
            device_name: format!(r"\\.\DISPLAY{handle}"),
            monitor_rect: PixelRect {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            work_rect: PixelRect {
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
    fn primary_selection_uses_primary_monitor() {
        let monitors = [monitor(1, false), monitor(2, true)];
        let selected = resolve_monitor(MonitorSelection::Primary, &monitors);
        assert_eq!(selected.map(|monitor| monitor.handle), Some(2));
    }

    #[test]
    fn index_selection_is_one_based() {
        let monitors = [monitor(1, true), monitor(2, false)];
        let selected = resolve_monitor(MonitorSelection::Index(2), &monitors);
        assert_eq!(selected.map(|monitor| monitor.handle), Some(2));
    }

    #[test]
    fn out_of_range_index_falls_back_to_primary() {
        let monitors = [monitor(1, false), monitor(2, true)];
        let selected = resolve_monitor(MonitorSelection::Index(9), &monitors);
        assert_eq!(selected.map(|monitor| monitor.handle), Some(2));
    }

    #[test]
    fn physical_rect_converts_to_logical_monitor_bounds() {
        let rect = PixelRect {
            left: 1920,
            top: 0,
            right: 3840,
            bottom: 1440,
        };
        let bounds = rect.to_logical(1.5);
        assert_eq!(f32::from(bounds.origin.x), 1280.0);
        assert_eq!(f32::from(bounds.size.width), 1280.0);
        assert_eq!(f32::from(bounds.size.height), 960.0);
    }

    #[test]
    fn physical_rect_converts_negative_origin_to_logical_monitor_bounds() {
        let rect = PixelRect {
            left: -3840,
            top: -2160,
            right: 3840,
            bottom: 2160,
        };
        let bounds = rect.to_logical(1.5);
        assert_eq!(f32::from(bounds.origin.x), -2560.0);
        assert_eq!(f32::from(bounds.origin.y), -1440.0);
        assert_eq!(f32::from(bounds.size.width), 5120.0);
        assert_eq!(f32::from(bounds.size.height), 2880.0);
    }

    #[test]
    fn physical_rect_covers_smaller_rect() {
        let monitor_rect = PixelRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let window_rect = PixelRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        assert!(window_rect.covers(monitor_rect));
    }
}
