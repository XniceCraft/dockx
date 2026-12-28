use std::cell::Cell;
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::path::PathBuf;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Mutex, OnceLock};

use gpui_kit::Pixels;
use thiserror::Error;
use windows::Win32::Foundation::{
    COLORREF, E_NOINTERFACE, E_POINTER, HWND, LPARAM, LRESULT, POINT, POINTL, RECT, S_OK, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DWMNCRENDERINGPOLICY, DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
    DWMWA_NCRENDERING_POLICY, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, GetWindowRgn,
    PtInRegion, RGN_OR, ScreenToClient, SetWindowRgn, ValidateRect,
};
use windows::Win32::System::Com::{
    DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL,
};
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Vtbl,
    RegisterDragDrop, ReleaseStgMedium,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
    VK_ESCAPE, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::Shell::{DefSubclassProc, DragQueryFileW, HDROP, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconFromResourceEx, CreateWindowExW, FindWindowW, GWL_EXSTYLE, GetSystemMetrics,
    GetWindowLongPtrW, GetWindowRect, HICON, HTCLIENT, HTTRANSPARENT, ICON_BIG, ICON_SMALL,
    LR_DEFAULTCOLOR, LWA_ALPHA, MA_NOACTIVATE, SM_CXICON, SM_CXSMICON, SPI_GETCLIENTAREAANIMATION,
    SW_HIDE, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SYSTEM_METRICS_INDEX, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendMessageW,
    SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, ShowWindow, SystemParametersInfoW,
    WINDOW_EX_STYLE, WM_ERASEBKGND, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDBLCLK, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEHWHEEL, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCHITTEST, WM_NCMOUSELEAVE, WM_PAINT, WM_RBUTTONDBLCLK, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_SETICON, WM_XBUTTONDBLCLK, WM_XBUTTONDOWN, WM_XBUTTONUP, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP, WindowFromPoint,
};
use windows::core::{BOOL, GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface, PCWSTR, w};

use crate::ffi::process_windows;

const INPUT_SUBCLASS_ID: usize = 0x444f_434b;
const VISUAL_SUBCLASS_ID: usize = 0x444f_434c;
const WM_MOUSELEAVE: u32 = 0x02a3;
const DOCK_ICON_PNG: &[u8] = include_bytes!("../../../assets/icons/dock-icon.png");

static TARGET_HWND: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static INPUT_HWND: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static DRAG_EVENTS: OnceLock<Mutex<Vec<ExternalDragEvent>>> = OnceLock::new();

const DRAGQUERY_FILE_COUNT: u32 = u32::MAX;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverlayRegion {
    pub logical_left: f32,
    pub logical_top: f32,
    pub logical_right: f32,
    pub logical_bottom: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExternalDragEvent {
    Entered { paths: Vec<PathBuf>, x: f32, y: f32 },
    Over { x: f32, y: f32 },
    Left,
    Dropped { paths: Vec<PathBuf>, x: f32, y: f32 },
}

pub fn take_external_drag_events() -> Vec<ExternalDragEvent> {
    DRAG_EVENTS
        .get()
        .and_then(|events| {
            events
                .lock()
                .ok()
                .map(|mut events| std::mem::take(&mut *events))
        })
        .unwrap_or_default()
}

fn push_external_drag_event(event: ExternalDragEvent) {
    let events = DRAG_EVENTS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut events) = events.lock() {
        events.push(event);
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitRegion {
    pub logical_window_width: f32,
    pub logical_window_height: f32,
    pub logical_pill_left: f32,
    pub logical_pill_top: f32,
    pub logical_pill_right: f32,
    pub logical_pill_bottom: f32,
    pub corner_radius: f32,
    pub scale_factor: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum WindowIconError {
    #[error("could not decode the embedded dock icon")]
    Decode,
    #[error("could not encode the dock window icon")]
    Encode,
    #[error("could not create the dock window icon")]
    Create,
}

#[derive(Debug, Error)]
pub enum WindowError {
    #[error("dock window was not found")]
    WindowNotFound(#[source] windows::core::Error),
    #[error("failed to apply dock visual window styles")]
    VisualStyle(#[source] windows::core::Error),
    #[error("dock window style bits are out of range")]
    StyleRange,
    #[error("could not resolve the dock client origin")]
    ClientOrigin,
    #[error("could not create the dock input window")]
    InputWindow(#[source] windows::core::Error),
    #[error("could not shape the dock input window")]
    Shape,
    #[error("could not subclass the dock input window")]
    Subclass,
    #[error("could not subclass the dock visual window")]
    VisualSubclass,
    #[error("could not move the dock window")]
    Move(#[source] windows::core::Error),
    #[error("the dock input window has not been created")]
    InputNotCreated,
    #[error("could not set the dock window icon")]
    Icon(#[source] WindowIconError),
}

pub fn enable_click_through(title: &str, region: HitRegion) -> Result<(), WindowError> {
    let visual = find_window(title)?;
    make_visual_click_through(visual)?;

    let origin = client_origin(visual)?;
    let width = scaled_px(region.logical_window_width, region.scale_factor);
    let height = scaled_px(region.logical_window_height, region.scale_factor);
    let input = create_input_window(visual, origin, width, height)?;

    shape_input_window(
        input,
        scaled_px(region.logical_pill_left, region.scale_factor),
        scaled_px(region.logical_pill_top, region.scale_factor),
        scaled_px(region.logical_pill_right, region.scale_factor),
        scaled_px(region.logical_pill_bottom, region.scale_factor),
        scaled_px(region.corner_radius, region.scale_factor),
        None,
    )?;
    subclass_visual_window(visual)?;
    subclass_input_window(input)?;
    TARGET_HWND.store(visual.0, Ordering::Relaxed);
    INPUT_HWND.store(input.0, Ordering::Relaxed);
    if let Err(error) = register_drop_target(input, region.scale_factor) {
        tracing::warn!(%error, "could not register dock drop target");
    }
    set_input_window_visible(input, true);
    Ok(())
}

pub fn set_input_visible(visible: bool) -> Result<(), WindowError> {
    let input = HWND(INPUT_HWND.load(Ordering::Relaxed));
    if input.is_invalid() {
        return Err(WindowError::InputNotCreated);
    }
    set_input_window_visible(input, visible);
    Ok(())
}

pub fn system_animations_enabled() -> bool {
    let mut enabled = BOOL(0);
    let result = query_client_area_animation(&raw mut enabled);
    result.is_ok() && enabled.as_bool()
}

pub fn move_window(
    title: &str,
    x: Pixels,
    y: Pixels,
    scale_factor: f32,
) -> Result<(), WindowError> {
    let visual = find_window(title)?;
    reposition_window(
        visual,
        scaled_px(f32::from(x), scale_factor),
        scaled_px(f32::from(y), scale_factor),
    )
}

pub fn set_window_icon(title: &str) -> Result<(), WindowError> {
    let visual = find_window(title)?;
    let icons = window_icon_handles().map_err(WindowError::Icon)?;
    apply_window_icons(visual, icons);
    Ok(())
}

pub fn sync_input_region(
    title: &str,
    region: HitRegion,
    overlay: Option<OverlayRegion>,
) -> Result<(), WindowError> {
    let visual = find_window(title)?;
    let input = HWND(INPUT_HWND.load(Ordering::Relaxed));
    if input.is_invalid() {
        return Err(WindowError::InputNotCreated);
    }

    let origin = client_origin(visual)?;
    let width = scaled_px(region.logical_window_width, region.scale_factor);
    let height = scaled_px(region.logical_window_height, region.scale_factor);
    resize_input_window(input, origin, width, height)?;
    let overlay = overlay.map(|overlay| {
        (
            scaled_px(overlay.logical_left, region.scale_factor),
            scaled_px(overlay.logical_top, region.scale_factor),
            scaled_px(overlay.logical_right, region.scale_factor),
            scaled_px(overlay.logical_bottom, region.scale_factor),
        )
    });
    shape_input_window(
        input,
        scaled_px(region.logical_pill_left, region.scale_factor),
        scaled_px(region.logical_pill_top, region.scale_factor),
        scaled_px(region.logical_pill_right, region.scale_factor),
        scaled_px(region.logical_pill_bottom, region.scale_factor),
        scaled_px(region.corner_radius, region.scale_factor),
        overlay,
    )?;
    TARGET_HWND.store(visual.0, Ordering::Relaxed);
    Ok(())
}

pub fn capture_input_mouse(captured: bool) -> Result<(), WindowError> {
    let input = HWND(INPUT_HWND.load(Ordering::Relaxed));
    if input.is_invalid() {
        return Err(WindowError::InputNotCreated);
    }
    if captured {
        let _ = set_mouse_capture(input);
    } else {
        release_mouse_capture();
    }
    Ok(())
}

pub fn escape_pressed() -> bool {
    async_key_down(VK_ESCAPE.0)
}

pub(crate) fn pointer_button_down() -> bool {
    async_key_down(VK_LBUTTON.0) || async_key_down(VK_RBUTTON.0) || async_key_down(VK_MBUTTON.0)
}

#[expect(
    unsafe_code,
    reason = "GetAsyncKeyState reads the Escape key while the dock cannot take keyboard focus"
)]
fn async_key_down(virtual_key: u16) -> bool {
    // SAFETY: VK_ESCAPE is a valid virtual key code and GetAsyncKeyState takes no pointers.
    let state = unsafe { GetAsyncKeyState(i32::from(virtual_key)) };
    (state.cast_unsigned() & 0x8000) != 0
}

#[expect(
    unsafe_code,
    reason = "SetCapture routes mouse input to the dock input window during drags and context menus"
)]
fn set_mouse_capture(hwnd: HWND) -> HWND {
    // SAFETY: hwnd is the live shaped input window owned by the dock.
    unsafe { SetCapture(hwnd) }
}

#[expect(
    unsafe_code,
    reason = "ReleaseCapture releases mouse capture held by the dock input window"
)]
fn release_mouse_capture() {
    // SAFETY: capture was acquired by this thread on the dock input window.
    let _ = unsafe { ReleaseCapture() };
}

#[expect(
    unsafe_code,
    reason = "RegisterDragDrop registers the shaped input window as an OLE file drop target"
)]
fn register_drop_target(hwnd: HWND, scale_factor: f32) -> windows::core::Result<()> {
    let target = create_drop_target(hwnd, scale_factor);
    // SAFETY: hwnd is the live input window and target is a live COM object retained for the process lifetime.
    unsafe { RegisterDragDrop(hwnd, &target) }
}

#[repr(C)]
struct DropTargetObject {
    vtable: *const IDropTarget_Vtbl,
    hwnd: HWND,
    scale_factor: f32,
    can_drop: Cell<bool>,
}

impl DropTargetObject {
    fn logical_position(&self, point: POINTL) -> (f32, f32) {
        let client = screen_to_client(self.hwnd, point.x, point.y).unwrap_or((point.x, point.y));
        (
            f32::from(Pixels::from(f64::from(client.0))) / self.scale_factor,
            f32::from(Pixels::from(f64::from(client.1))) / self.scale_factor,
        )
    }

    fn drag_enter(&self, raw_data: *mut c_void, pt: POINTL, effect: *mut DROPEFFECT) {
        let Some(data) = data_object(raw_data) else {
            set_drop_effect(effect, DROPEFFECT_NONE);
            return;
        };
        let paths = drop_paths(&data);
        let supported = paths
            .iter()
            .any(|path| crate::config::is_supported_app_path(path));
        self.can_drop.set(supported);
        if supported {
            let (x, y) = self.logical_position(pt);
            set_drop_effect(effect, DROPEFFECT_COPY);
            push_external_drag_event(ExternalDragEvent::Entered { paths, x, y });
        } else {
            set_drop_effect(effect, DROPEFFECT_NONE);
        }
    }

    fn drag_over(&self, pt: POINTL, effect: *mut DROPEFFECT) {
        if !self.can_drop.get() {
            set_drop_effect(effect, DROPEFFECT_NONE);
            return;
        }
        let (x, y) = self.logical_position(pt);
        set_drop_effect(effect, DROPEFFECT_COPY);
        push_external_drag_event(ExternalDragEvent::Over { x, y });
    }

    fn drag_leave(&self) {
        self.can_drop.set(false);
        push_external_drag_event(ExternalDragEvent::Left);
    }

    fn drop_files(&self, raw_data: *mut c_void, pt: POINTL, effect: *mut DROPEFFECT) {
        if !self.can_drop.get() {
            set_drop_effect(effect, DROPEFFECT_NONE);
            return;
        }
        let Some(data) = data_object(raw_data) else {
            set_drop_effect(effect, DROPEFFECT_NONE);
            return;
        };
        let paths = drop_paths(&data);
        let (x, y) = self.logical_position(pt);
        self.can_drop.set(false);
        set_drop_effect(effect, DROPEFFECT_COPY);
        push_external_drag_event(ExternalDragEvent::Dropped { paths, x, y });
    }
}

static DROP_TARGET_VTABLE: IDropTarget_Vtbl = IDropTarget_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: drop_target_query_interface,
        AddRef: drop_target_add_ref,
        Release: drop_target_release,
    },
    DragEnter: drop_target_drag_enter,
    DragOver: drop_target_drag_over,
    DragLeave: drop_target_drag_leave,
    Drop: drop_target_drop,
};

#[expect(
    unsafe_code,
    reason = "wraps the boxed COM object pointer as an IDropTarget interface"
)]
fn create_drop_target(hwnd: HWND, scale_factor: f32) -> IDropTarget {
    let object = Box::new(DropTargetObject {
        vtable: &raw const DROP_TARGET_VTABLE,
        hwnd,
        scale_factor,
        can_drop: Cell::new(false),
    });
    let raw = Box::into_raw(object);
    // SAFETY: raw is a non-null object pointer whose first field is the IDropTarget vtable; the object is leaked for the process lifetime.
    unsafe { <IDropTarget as Interface>::from_raw(raw.cast::<c_void>()) }
}

#[expect(
    unsafe_code,
    reason = "dereferences the COM this pointer as the leaked DockDropTarget object"
)]
fn with_drop_target<R>(this: *mut c_void, run: impl FnOnce(&DropTargetObject) -> R) -> Option<R> {
    // SAFETY: COM passes back the object pointer created by create_drop_target, which stays alive for the process lifetime.
    let object = unsafe { this.cast::<DropTargetObject>().as_ref() };
    object.map(run)
}

#[expect(
    unsafe_code,
    reason = "borrows the IDataObject pointer supplied by the shell for one callback"
)]
fn data_object(raw: *mut c_void) -> Option<ManuallyDrop<IDataObject>> {
    if raw.is_null() {
        return None;
    }
    // SAFETY: raw is a non-null borrowed IDataObject interface pointer valid for the callback; ManuallyDrop avoids releasing it.
    Some(unsafe { ManuallyDrop::new(IDataObject::from_raw(raw)) })
}

#[expect(
    unsafe_code,
    reason = "compares the GUID pointer supplied by COM QueryInterface"
)]
fn iid_matches(iid: *const GUID, expected: &GUID) -> bool {
    // SAFETY: COM passes a valid borrowed GUID pointer to QueryInterface and it outlives this call.
    let iid = unsafe { iid.as_ref() };
    iid == Some(expected)
}

#[expect(
    unsafe_code,
    reason = "writes the interface pointer out-parameter of COM QueryInterface"
)]
fn set_interface_pointer(interface: *mut *mut c_void, value: *mut c_void) {
    // SAFETY: COM passes a valid writable out-pointer to QueryInterface.
    unsafe {
        *interface = value;
    }
}

#[expect(unsafe_code, reason = "COM IDropTarget QueryInterface vtable entry")]
unsafe extern "system" fn drop_target_query_interface(
    this: *mut c_void,
    iid: *const GUID,
    interface: *mut *mut c_void,
) -> HRESULT {
    if interface.is_null() {
        return E_POINTER;
    }
    if iid_matches(iid, &<IDropTarget as Interface>::IID)
        || iid_matches(iid, &<IUnknown as Interface>::IID)
    {
        set_interface_pointer(interface, this);
        S_OK
    } else {
        set_interface_pointer(interface, std::ptr::null_mut());
        E_NOINTERFACE
    }
}

#[expect(
    unsafe_code,
    reason = "COM IDropTarget AddRef vtable entry must use the system ABI"
)]
unsafe extern "system" fn drop_target_add_ref(_this: *mut c_void) -> u32 {
    2
}

#[expect(
    unsafe_code,
    reason = "COM IDropTarget Release vtable entry must use the system ABI"
)]
unsafe extern "system" fn drop_target_release(_this: *mut c_void) -> u32 {
    1
}

#[expect(
    unsafe_code,
    reason = "COM IDropTarget DragEnter vtable entry must use the system ABI"
)]
unsafe extern "system" fn drop_target_drag_enter(
    this: *mut c_void,
    pdataobj: *mut c_void,
    _grfkeystate: MODIFIERKEYS_FLAGS,
    pt: POINTL,
    pdweffect: *mut DROPEFFECT,
) -> HRESULT {
    let Some(()) = with_drop_target(this, |object| object.drag_enter(pdataobj, pt, pdweffect))
    else {
        return E_POINTER;
    };
    S_OK
}

#[expect(
    unsafe_code,
    reason = "COM IDropTarget DragOver vtable entry must use the system ABI"
)]
unsafe extern "system" fn drop_target_drag_over(
    this: *mut c_void,
    _grfkeystate: MODIFIERKEYS_FLAGS,
    pt: POINTL,
    pdweffect: *mut DROPEFFECT,
) -> HRESULT {
    let Some(()) = with_drop_target(this, |object| object.drag_over(pt, pdweffect)) else {
        return E_POINTER;
    };
    S_OK
}

#[expect(
    unsafe_code,
    reason = "COM IDropTarget DragLeave vtable entry must use the system ABI"
)]
unsafe extern "system" fn drop_target_drag_leave(this: *mut c_void) -> HRESULT {
    let Some(()) = with_drop_target(this, DropTargetObject::drag_leave) else {
        return E_POINTER;
    };
    S_OK
}

#[expect(
    unsafe_code,
    reason = "COM IDropTarget Drop vtable entry must use the system ABI"
)]
unsafe extern "system" fn drop_target_drop(
    this: *mut c_void,
    pdataobj: *mut c_void,
    _grfkeystate: MODIFIERKEYS_FLAGS,
    pt: POINTL,
    pdweffect: *mut DROPEFFECT,
) -> HRESULT {
    let Some(()) = with_drop_target(this, |object| object.drop_files(pdataobj, pt, pdweffect))
    else {
        return E_POINTER;
    };
    S_OK
}

#[expect(
    unsafe_code,
    reason = "IDropTarget effect out-pointer is written with the supported drop effect"
)]
fn set_drop_effect(effect: *mut DROPEFFECT, value: DROPEFFECT) {
    // SAFETY: the shell provides a valid writable DROPEFFECT pointer for the callback duration.
    unsafe {
        *effect = value;
    }
}

fn drop_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn drop_paths(data: &IDataObject) -> Vec<PathBuf> {
    let format = drop_format();
    let Ok(mut medium) = data_object_medium(data, &format) else {
        return Vec::new();
    };
    let paths = match medium_hdrop(&medium) {
        Some(hdrop) => hdrop_paths(hdrop),
        None => Vec::new(),
    };
    release_medium(&mut medium);
    paths
}

#[expect(
    unsafe_code,
    reason = "IDataObject::GetData reads the CF_HDROP payload of the dropped files"
)]
fn data_object_medium(data: &IDataObject, format: &FORMATETC) -> windows::core::Result<STGMEDIUM> {
    // SAFETY: format is a valid CF_HDROP FORMATETC and data is a live IDataObject for the callback duration.
    unsafe { data.GetData(std::ptr::from_ref(format)) }
}

#[expect(
    unsafe_code,
    reason = "STGMEDIUM stores the CF_HDROP handle in its hGlobal union member"
)]
fn medium_hdrop(medium: &STGMEDIUM) -> Option<HDROP> {
    // SAFETY: the medium was returned by IDataObject::GetData for CF_HDROP and is released after reading.
    let handle = unsafe { medium.u.hGlobal };
    if handle.is_invalid() {
        None
    } else {
        Some(HDROP(handle.0))
    }
}

#[expect(
    unsafe_code,
    reason = "ReleaseStgMedium frees the COM storage medium returned by IDataObject::GetData"
)]
fn release_medium(medium: &mut STGMEDIUM) {
    // SAFETY: medium is a valid STGMEDIUM returned by GetData and released exactly once here.
    unsafe { ReleaseStgMedium(std::ptr::from_mut(medium)) };
}

#[expect(
    unsafe_code,
    reason = "DragQueryFileW counts the files in an HDROP drop handle"
)]
fn hdrop_file_count(hdrop: HDROP) -> u32 {
    // SAFETY: hdrop is a live HDROP handle owned by the current drop medium; null buffer requests the count.
    unsafe { DragQueryFileW(hdrop, DRAGQUERY_FILE_COUNT, None) }
}

#[expect(
    unsafe_code,
    reason = "DragQueryFileW reads a dropped file path length from an HDROP handle"
)]
fn hdrop_file_length(hdrop: HDROP, index: u32) -> u32 {
    // SAFETY: index is less than the live hdrop file count; null buffer requests the path length.
    unsafe { DragQueryFileW(hdrop, index, None) }
}

#[expect(
    unsafe_code,
    reason = "DragQueryFileW writes a dropped file path into a caller UTF-16 buffer"
)]
fn hdrop_file_name(hdrop: HDROP, index: u32, buffer: &mut [u16]) -> u32 {
    // SAFETY: buffer is a writable UTF-16 slice of at least the requested path length plus terminator.
    unsafe { DragQueryFileW(hdrop, index, Some(buffer)) }
}

fn hdrop_paths(hdrop: HDROP) -> Vec<PathBuf> {
    let count = hdrop_file_count(hdrop);
    let mut paths = Vec::with_capacity(count as usize);
    for index in 0..count {
        let length = hdrop_file_length(hdrop, index) as usize;
        let mut buffer = vec![0_u16; length + 1];
        if hdrop_file_name(hdrop, index, &mut buffer) == 0 {
            continue;
        }
        paths.push(PathBuf::from(String::from_utf16_lossy(&buffer[..length])));
    }
    paths
}

#[expect(
    unsafe_code,
    reason = "ScreenToClient maps an OLE drop point to input-window client coordinates"
)]
fn screen_to_client(hwnd: HWND, x: i32, y: i32) -> Option<(i32, i32)> {
    let mut point = POINT { x, y };
    // SAFETY: hwnd is the live input window and point is a valid writable stack POINT.
    let converted = unsafe { ScreenToClient(hwnd, &raw mut point) };
    if converted.as_bool() {
        Some((point.x, point.y))
    } else {
        None
    }
}

fn scaled_px(logical: f32, scale: f32) -> i32 {
    Pixels::from(logical * scale).round().to_i32()
}

#[expect(
    unsafe_code,
    reason = "SetWindowPos repositions the dock window when its height changes"
)]
fn reposition_window(hwnd: HWND, x: i32, y: i32) -> Result<(), WindowError> {
    // SAFETY: hwnd is the live GPUI dock window; SWP_NOSIZE keeps its current size and SWP_NOACTIVATE avoids stealing focus.
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
    }
    .map_err(WindowError::Move)
}

#[expect(
    unsafe_code,
    reason = "SetWindowPos keeps the click-through input window aligned with the dock window"
)]
fn resize_input_window(
    hwnd: HWND,
    origin: POINT,
    width: i32,
    height: i32,
) -> Result<(), WindowError> {
    // SAFETY: hwnd is the live input window and the origin and size are positive scaled dimensions.
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            origin.x,
            origin.y,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
    }
    .map_err(WindowError::Move)
}

#[expect(
    unsafe_code,
    reason = "FindWindowW locates the GPUI window by its title at the Win32 boundary"
)]
fn find_window(title: &str) -> Result<HWND, WindowError> {
    let wide_title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: wide_title is a null-terminated UTF-16 buffer that outlives the call, and a null class name searches all top-level windows.
    unsafe { FindWindowW(PCWSTR::null(), PCWSTR::from_raw(wide_title.as_ptr())) }
        .map_err(WindowError::WindowNotFound)
}

#[derive(Debug, Clone, Copy)]
struct WindowIconHandles {
    big: isize,
    small: isize,
}

fn window_icon_handles() -> Result<WindowIconHandles, WindowIconError> {
    static HANDLES: OnceLock<Result<WindowIconHandles, WindowIconError>> = OnceLock::new();
    match HANDLES.get_or_init(load_window_icons) {
        Ok(handles) => Ok(*handles),
        Err(error) => Err(*error),
    }
}

fn load_window_icons() -> Result<WindowIconHandles, WindowIconError> {
    let source = image::load_from_memory(DOCK_ICON_PNG).map_err(|_| WindowIconError::Decode)?;
    let big = create_window_icon(&source, system_metric(SM_CXICON))?;
    let small = create_window_icon(&source, system_metric(SM_CXSMICON))?;
    Ok(WindowIconHandles { big, small })
}

fn create_window_icon(source: &image::DynamicImage, size: i32) -> Result<isize, WindowIconError> {
    let dimension = u32::try_from(size).map_err(|_| WindowIconError::Create)?;
    if dimension == 0 {
        return Err(WindowIconError::Create);
    }
    let resized = source.resize_exact(dimension, dimension, image::imageops::FilterType::Lanczos3);
    let mut png = Vec::new();
    resized
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|_| WindowIconError::Encode)?;
    let icon = create_icon_from_png(&png, size)?;
    Ok(icon.0 as isize)
}

#[expect(
    unsafe_code,
    reason = "GetSystemMetrics reads the configured window icon dimensions"
)]
fn system_metric(metric: SYSTEM_METRICS_INDEX) -> i32 {
    // SAFETY: GetSystemMetrics takes a valid metric index and has no pointer preconditions.
    unsafe { GetSystemMetrics(metric) }
}

#[expect(
    unsafe_code,
    reason = "CreateIconFromResourceEx creates an HICON from a PNG icon image"
)]
fn create_icon_from_png(bytes: &[u8], size: i32) -> Result<HICON, WindowIconError> {
    // SAFETY: bytes contains a valid PNG icon image and size is a positive pixel dimension; the returned HICON is cached for the process lifetime.
    unsafe { CreateIconFromResourceEx(bytes, true, 0x0003_0000, size, size, LR_DEFAULTCOLOR) }
        .map_err(|_| WindowIconError::Create)
}

#[expect(
    unsafe_code,
    reason = "SendMessageW assigns the prepared HICON handles to the settings window"
)]
fn apply_window_icons(window: HWND, icons: WindowIconHandles) {
    // SAFETY: window is the live GPUI settings window and icons.big is a live HICON cached for the process lifetime.
    let _ = unsafe {
        SendMessageW(
            window,
            WM_SETICON,
            Some(WPARAM(ICON_BIG as usize)),
            Some(LPARAM(icons.big)),
        )
    };
    // SAFETY: window is the live GPUI settings window and icons.small is a live HICON cached for the process lifetime.
    let _ = unsafe {
        SendMessageW(
            window,
            WM_SETICON,
            Some(WPARAM(ICON_SMALL as usize)),
            Some(LPARAM(icons.small)),
        )
    };
}

#[expect(
    unsafe_code,
    reason = "Win32 extended styles make the visual GPUI window ignore pointer hit testing"
)]
fn make_visual_click_through(hwnd: HWND) -> Result<(), WindowError> {
    // SAFETY: hwnd is the live GPUI window found by title.
    let current = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
    let bits = u32::try_from(current).unwrap_or(0);
    let updated = WINDOW_EX_STYLE(bits) | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE;
    let style = isize::try_from(updated.0).map_err(|_| WindowError::StyleRange)?;
    // SAFETY: hwnd is the live GPUI window and style is a valid extended window style value.
    let _ = unsafe { SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style) };
    // SAFETY: hwnd is the live layered window handle; LWA_ALPHA with 255 preserves the DirectComposition content alpha.
    unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA) }
        .map_err(WindowError::VisualStyle)?;
    // SAFETY: hwnd is the live GPUI window; the call applies the new extended styles without moving, resizing or reordering it.
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )
    }
    .map_err(WindowError::VisualStyle)?;
    hide_dwm_border(hwnd);
    Ok(())
}

#[expect(
    unsafe_code,
    reason = "DwmSetWindowAttribute removes the DWM border and disables non-client frame rendering restored after the visual window style update"
)]
fn hide_dwm_border(hwnd: HWND) {
    let color = DWMWA_COLOR_NONE;
    let color_ptr = std::ptr::from_ref(&color).cast::<c_void>();
    let color_size = u32::try_from(std::mem::size_of_val(&color)).unwrap_or(u32::MAX);
    // SAFETY: hwnd is the live GPUI visual window and color is a valid DWMWA_COLOR_NONE value with matching size for DWMWA_BORDER_COLOR.
    let _ = unsafe { DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, color_ptr, color_size) };
    let policy: DWMNCRENDERINGPOLICY = DWMNCRP_DISABLED;
    let policy_ptr = std::ptr::from_ref(&policy).cast::<c_void>();
    let policy_size = u32::try_from(std::mem::size_of_val(&policy)).unwrap_or(u32::MAX);
    // SAFETY: hwnd is the live GPUI visual window and policy is a valid DWMNCRP_DISABLED value with matching size for DWMWA_NCRENDERING_POLICY.
    let _ =
        unsafe { DwmSetWindowAttribute(hwnd, DWMWA_NCRENDERING_POLICY, policy_ptr, policy_size) };
}

#[expect(
    unsafe_code,
    reason = "ClientToScreen maps the GPUI client origin into screen coordinates"
)]
fn client_origin(hwnd: HWND) -> Result<POINT, WindowError> {
    let mut origin = POINT::default();
    // SAFETY: origin is a valid stack POINT and hwnd is the live GPUI window.
    let converted = unsafe { ClientToScreen(hwnd, &raw mut origin) };
    if converted.as_bool() {
        Ok(origin)
    } else {
        Err(WindowError::ClientOrigin)
    }
}

#[expect(
    unsafe_code,
    reason = "CreateWindowExW creates the shaped input-only window owned by the dock window"
)]
fn create_input_window(
    owner: HWND,
    origin: POINT,
    width: i32,
    height: i32,
) -> Result<HWND, WindowError> {
    // SAFETY: null pointers are valid optional arguments, STATIC is a system class, and owner is the live GPUI window; the window is created hidden.
    unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
            w!("STATIC"),
            w!("dockx-input"),
            WS_POPUP,
            origin.x,
            origin.y,
            width,
            height,
            Some(owner),
            None,
            None,
            None,
        )
    }
    .map_err(WindowError::InputWindow)
}

#[expect(
    unsafe_code,
    reason = "CreateRoundRectRgn, CreateRectRgn, CombineRgn and SetWindowRgn shape the input window to the pill and optional menu"
)]
fn shape_input_window(
    hwnd: HWND,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    radius: i32,
    overlay: Option<(i32, i32, i32, i32)>,
) -> Result<(), WindowError> {
    let diameter = radius.saturating_mul(2);
    // SAFETY: CreateRoundRectRgn allocates a GDI region from integer coordinates; the region stays owned until SetWindowRgn takes it.
    let region = unsafe { CreateRoundRectRgn(left, top, right, bottom, diameter, diameter) };
    if region.is_invalid() {
        return Err(WindowError::Shape);
    }
    let region = match overlay {
        Some((overlay_left, overlay_top, overlay_right, overlay_bottom)) => {
            // SAFETY: CreateRectRgn allocates a GDI region from integer coordinates.
            let extra =
                unsafe { CreateRectRgn(overlay_left, overlay_top, overlay_right, overlay_bottom) };
            // SAFETY: CreateRectRgn allocates an empty destination GDI region.
            let combined = unsafe { CreateRectRgn(0, 0, 0, 0) };
            if extra.is_invalid() || combined.is_invalid() {
                // SAFETY: region is an owned GDI region not handed to the system.
                let _ = unsafe { DeleteObject(region.into()) };
                return Err(WindowError::Shape);
            }
            // SAFETY: combined is a valid destination region and region plus extra are valid source regions.
            let result = unsafe { CombineRgn(Some(combined), Some(region), Some(extra), RGN_OR) };
            // SAFETY: region and extra are temporary GDI regions owned by this call.
            let _ = unsafe { DeleteObject(region.into()) };
            // SAFETY: extra is a temporary GDI region owned by this call.
            let _ = unsafe { DeleteObject(extra.into()) };
            if result.0 == 0 {
                // SAFETY: combined is an owned GDI region not handed to the system.
                let _ = unsafe { DeleteObject(combined.into()) };
                return Err(WindowError::Shape);
            }
            combined
        }
        None => region,
    };
    // SAFETY: hwnd is the live input window and region is a valid HRGN that the system takes ownership of on success.
    let applied = unsafe { SetWindowRgn(hwnd, Some(region), false) };
    if applied == 0 {
        Err(WindowError::Shape)
    } else {
        Ok(())
    }
}

#[expect(
    unsafe_code,
    reason = "SetWindowSubclass installs the input window message forwarder"
)]
fn subclass_input_window(hwnd: HWND) -> Result<(), WindowError> {
    // SAFETY: hwnd is the live input window and input_window_proc has the SUBCLASSPROC ABI and lives for the process lifetime.
    let installed =
        unsafe { SetWindowSubclass(hwnd, Some(input_window_proc), INPUT_SUBCLASS_ID, 0) };
    if installed.as_bool() {
        Ok(())
    } else {
        Err(WindowError::Subclass)
    }
}

#[expect(
    unsafe_code,
    reason = "SetWindowSubclass installs the visual window mouse-leave filter"
)]
fn subclass_visual_window(hwnd: HWND) -> Result<(), WindowError> {
    // SAFETY: hwnd is the live GPUI visual window and visual_window_proc has the SUBCLASSPROC ABI and lives for the process lifetime.
    let installed =
        unsafe { SetWindowSubclass(hwnd, Some(visual_window_proc), VISUAL_SUBCLASS_ID, 0) };
    if installed.as_bool() {
        Ok(())
    } else {
        Err(WindowError::VisualSubclass)
    }
}

#[expect(
    unsafe_code,
    reason = "ShowWindow hides or shows the input window without activating it"
)]
fn set_input_window_visible(hwnd: HWND, visible: bool) {
    let command = if visible { SW_SHOWNOACTIVATE } else { SW_HIDE };
    // SAFETY: hwnd is the live input window; SW_SHOWNOACTIVATE presents it without stealing focus and SW_HIDE hides it from hit testing.
    let _ = unsafe { ShowWindow(hwnd, command) };
}

#[expect(
    unsafe_code,
    reason = "TrackMouseEvent arms WM_MOUSELEAVE for the shaped dock input window"
)]
fn track_input_mouse(hwnd: HWND) {
    let mut event = TRACKMOUSEEVENT {
        cbSize: u32::try_from(std::mem::size_of::<TRACKMOUSEEVENT>()).unwrap_or(0),
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: u32::MAX,
    };
    // SAFETY: hwnd is the live input window and event is a valid TRACKMOUSEEVENT for the call.
    let _ = unsafe { TrackMouseEvent(&raw mut event) };
}

#[expect(
    unsafe_code,
    reason = "WindowFromPoint resolves which dock window is under the cursor"
)]
fn window_from_point(point: POINT) -> HWND {
    // SAFETY: point is a screen coordinate and WindowFromPoint takes no pointers or invariants.
    unsafe { WindowFromPoint(point) }
}

pub(crate) fn cursor_over_input_window() -> bool {
    let input = HWND(INPUT_HWND.load(Ordering::Relaxed));
    if input.is_invalid() {
        return false;
    }
    let Some(cursor) = process_windows::cursor_position() else {
        return false;
    };
    window_from_point(POINT {
        x: cursor.x,
        y: cursor.y,
    }) == input
}

#[expect(
    unsafe_code,
    reason = "SystemParametersInfoW reads whether Windows client area animations are enabled"
)]
fn query_client_area_animation(enabled: *mut BOOL) -> windows::core::Result<()> {
    // SAFETY: enabled points to a valid writable BOOL on the caller stack and the action expects a BOOL output.
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(enabled.cast::<c_void>()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
}

#[expect(
    unsafe_code,
    reason = "SUBCLASSPROC must be an unsafe extern system function and filters the visual window's mouse-leave tracking and hit testing"
)]
unsafe extern "system" fn visual_window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _uidsubclass: usize,
    _dwrefdata: usize,
) -> LRESULT {
    if msg == WM_NCHITTEST {
        return LRESULT(isize::try_from(HTTRANSPARENT).unwrap_or(-1));
    }
    if matches!(msg, WM_MOUSELEAVE | WM_NCMOUSELEAVE) && cursor_over_input_window() {
        return LRESULT(0);
    }

    // SAFETY: hwnd, msg, wparam and lparam are the message parameters delivered to this subclass, forwarded to the next procedure in the chain.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

fn signed_lparam_word(value: isize) -> i32 {
    let word = value & 0xffff;
    let signed = if word >= 0x8000 {
        word - 0x1_0000
    } else {
        word
    };
    i32::try_from(signed).unwrap_or(0)
}

#[expect(
    unsafe_code,
    reason = "GetWindowRect, CreateRectRgn, GetWindowRgn, PtInRegion and DeleteObject test whether a screen point lies inside the shaped input region"
)]
fn point_in_window_region(hwnd: HWND, x: i32, y: i32) -> bool {
    let mut rect = RECT::default();
    // SAFETY: hwnd is the live input window and rect is a valid writable RECT on the stack.
    if unsafe { GetWindowRect(hwnd, &raw mut rect) }.is_err() {
        return false;
    }
    // SAFETY: CreateRectRgn allocates a temporary GDI region owned by this function.
    let region = unsafe { CreateRectRgn(0, 0, 0, 0) };
    if region.is_invalid() {
        return false;
    }
    // SAFETY: hwnd is the live input window and region is a valid temporary GDI region.
    let kind = unsafe { GetWindowRgn(hwnd, region) };
    let inside = if kind.0 == 0 {
        x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
    } else {
        let relative_x = x.saturating_sub(rect.left);
        let relative_y = y.saturating_sub(rect.top);
        // SAFETY: region is the valid GDI region filled by GetWindowRgn and the coordinates are relative to the window origin.
        unsafe { PtInRegion(region, relative_x, relative_y) }.as_bool()
    };
    // SAFETY: region is an owned temporary GDI region created by CreateRectRgn in this function.
    let _ = unsafe { DeleteObject(region.into()) };
    inside
}

fn hit_test_input_window(hwnd: HWND, lparam: LPARAM) -> LRESULT {
    let x = signed_lparam_word(lparam.0);
    let y = signed_lparam_word(lparam.0 >> 16);
    if point_in_window_region(hwnd, x, y) {
        LRESULT(isize::try_from(HTCLIENT).unwrap_or(1))
    } else {
        LRESULT(isize::try_from(HTTRANSPARENT).unwrap_or(-1))
    }
}

#[expect(
    unsafe_code,
    reason = "SUBCLASSPROC must be an unsafe extern system function and forwards Win32 messages"
)]
unsafe extern "system" fn input_window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _uidsubclass: usize,
    _dwrefdata: usize,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => return hit_test_input_window(hwnd, lparam),
        WM_MOUSEACTIVATE => return LRESULT(isize::try_from(MA_NOACTIVATE).unwrap_or(3)),
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            // SAFETY: hwnd is the live input window whose paint message is being handled; validating clears the update region without painting.
            let _ = unsafe { ValidateRect(Some(hwnd), None) };
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            let target = TARGET_HWND.load(Ordering::Relaxed);
            if !target.is_null() {
                // SAFETY: target is the live GPUI dock window; forwarding WM_MOUSELEAVE lets GPUI clear hover when the pointer leaves the shaped input window.
                let _ = unsafe {
                    SendMessageW(
                        HWND(target),
                        WM_MOUSELEAVE,
                        Some(WPARAM(0)),
                        Some(LPARAM(0)),
                    )
                };
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN
        | WM_RBUTTONUP | WM_RBUTTONDBLCLK | WM_MBUTTONDOWN | WM_MBUTTONUP | WM_MBUTTONDBLCLK
        | WM_XBUTTONDOWN | WM_XBUTTONUP | WM_XBUTTONDBLCLK | WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let target = TARGET_HWND.load(Ordering::Relaxed);
            if target.is_null() {
                return LRESULT(0);
            }
            if msg == WM_MOUSEMOVE && cursor_over_input_window() {
                track_input_mouse(hwnd);
            }
            // SAFETY: target is the live GPUI dock window stored for this process; both windows share the same client origin, so the mouse message parameters are forwarded unchanged.
            return unsafe { SendMessageW(HWND(target), msg, Some(wparam), Some(lparam)) };
        }
        _ => {}
    }

    // SAFETY: hwnd, msg, wparam and lparam are the message parameters delivered to this subclass, forwarded to the next procedure in the chain.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}
