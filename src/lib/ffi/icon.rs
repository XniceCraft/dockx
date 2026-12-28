use std::ffi::{OsStr, c_void};
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use image::RgbaImage;
use thiserror::Error;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, GetDC, GetDIBits, GetObjectW,
    HBITMAP, HDC, HGDIOBJ, ReleaseDC,
};
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::core::{Owned, PCWSTR};

use crate::ffi::com::ComGuard;

const ICON_REQUEST_SIZE: i32 = 128;

#[derive(Debug, Error)]
pub enum IconError {
    #[error("could not initialize COM for icon extraction")]
    Com(#[source] windows::core::Error),
    #[error("could not create a shell item for {path}")]
    ShellItem {
        path: PathBuf,
        #[source]
        source: windows::core::Error,
    },
    #[error("could not extract an icon bitmap for {path}")]
    Image {
        path: PathBuf,
        #[source]
        source: windows::core::Error,
    },
    #[error("extracted icon bitmap is invalid")]
    InvalidBitmap,
    #[error("could not read extracted icon bitmap dimensions")]
    BitmapInfo,
    #[error("could not read extracted icon pixels")]
    Pixels,
    #[error("could not acquire a screen device context")]
    DeviceContext,
}

pub fn extract_icon(path: &Path) -> Result<RgbaImage, IconError> {
    let _com = ComGuard::new().map_err(IconError::Com)?;
    let wide_path = wide_null(path.as_os_str());
    let factory = shell_item_image_factory(&wide_path).map_err(|source| IconError::ShellItem {
        path: path.to_path_buf(),
        source,
    })?;
    let bitmap = shell_icon_bitmap(&factory).map_err(|source| IconError::Image {
        path: path.to_path_buf(),
        source,
    })?;
    let bitmap = owned_bitmap(bitmap);
    let (width, height) = bitmap_dimensions(&bitmap)?;
    let hdc = screen_device_context()?;
    let pixels = read_icon_pixels(hdc, &bitmap, width, height);
    release_device_context(hdc);
    let pixels = pixels?;
    rgba_image(width, height, pixels)
}

fn wide_null(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

#[expect(
    unsafe_code,
    reason = "SHCreateItemFromParsingName creates the shell item used for high-resolution icon extraction"
)]
fn shell_item_image_factory(wide_path: &[u16]) -> windows::core::Result<IShellItemImageFactory> {
    // SAFETY: wide_path is a null-terminated UTF-16 path that outlives the call, and a null bind context is valid.
    unsafe { SHCreateItemFromParsingName(PCWSTR::from_raw(wide_path.as_ptr()), None::<&IBindCtx>) }
}

#[expect(
    unsafe_code,
    reason = "IShellItemImageFactory::GetImage returns the shell icon bitmap at the requested size"
)]
fn shell_icon_bitmap(factory: &IShellItemImageFactory) -> windows::core::Result<HBITMAP> {
    let size = SIZE {
        cx: ICON_REQUEST_SIZE,
        cy: ICON_REQUEST_SIZE,
    };
    // SAFETY: factory is a live COM interface and size contains positive icon dimensions.
    unsafe { factory.GetImage(size, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK) }
}

#[expect(
    unsafe_code,
    reason = "Owned<HBITMAP> guarantees the extracted icon bitmap is freed with DeleteObject on every exit path"
)]
fn owned_bitmap(bitmap: HBITMAP) -> Owned<HBITMAP> {
    // SAFETY: bitmap was returned by IShellItemImageFactory::GetImage and is not owned elsewhere.
    unsafe { Owned::new(bitmap) }
}

#[expect(
    unsafe_code,
    reason = "GetObjectW reads the dimensions of the extracted icon bitmap"
)]
fn bitmap_dimensions(bitmap: &HBITMAP) -> Result<(i32, i32), IconError> {
    let mut info = BITMAP::default();
    let size = i32::try_from(size_of::<BITMAP>()).map_err(|_| IconError::BitmapInfo)?;
    // SAFETY: info is a writable BITMAP buffer of the reported size and bitmap is a live HBITMAP.
    let read = unsafe {
        GetObjectW(
            HGDIOBJ::from(*bitmap),
            size,
            Some((&raw mut info).cast::<c_void>()),
        )
    };
    if read == 0 || info.bmWidth <= 0 || info.bmHeight <= 0 {
        Err(IconError::BitmapInfo)
    } else {
        Ok((info.bmWidth, info.bmHeight))
    }
}

#[expect(
    unsafe_code,
    reason = "GetDC(None) acquires the screen device context needed by GetDIBits"
)]
fn screen_device_context() -> Result<HDC, IconError> {
    // SAFETY: a null window handle requests the screen DC, which is released by release_device_context.
    let hdc = unsafe { GetDC(None) };
    if hdc.is_invalid() {
        Err(IconError::DeviceContext)
    } else {
        Ok(hdc)
    }
}

#[expect(
    unsafe_code,
    reason = "ReleaseDC releases the screen device context acquired by GetDC"
)]
fn release_device_context(hdc: HDC) {
    // SAFETY: hdc was returned by screen_device_context and has not been released.
    let _ = unsafe { ReleaseDC(None, hdc) };
}

#[expect(
    unsafe_code,
    reason = "GetDIBits copies the extracted bitmap pixels into a 32-bit top-down RGBA buffer"
)]
fn read_icon_pixels(
    hdc: HDC,
    bitmap: &HBITMAP,
    width: i32,
    height: i32,
) -> Result<Vec<u8>, IconError> {
    let width_u32 = u32::try_from(width).map_err(|_| IconError::InvalidBitmap)?;
    let height_u32 = u32::try_from(height).map_err(|_| IconError::InvalidBitmap)?;
    let pixel_count = usize::try_from(width_u32)
        .ok()
        .and_then(|width| {
            usize::try_from(height_u32)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .ok_or(IconError::InvalidBitmap)?;
    let byte_len = pixel_count.checked_mul(4).ok_or(IconError::InvalidBitmap)?;
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(size_of::<BITMAPINFOHEADER>())
                .map_err(|_| IconError::InvalidBitmap)?,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0_u8; byte_len];
    // SAFETY: pixels is a writable buffer sized for the top-down 32-bit bitmap described by info, and bitmap is live.
    let lines = unsafe {
        GetDIBits(
            hdc,
            *bitmap,
            0,
            height_u32,
            Some(pixels.as_mut_ptr().cast::<c_void>()),
            &raw mut info,
            DIB_RGB_COLORS,
        )
    };
    if lines == 0 {
        Err(IconError::Pixels)
    } else {
        Ok(pixels)
    }
}

fn rgba_image(width: i32, height: i32, mut pixels: Vec<u8>) -> Result<RgbaImage, IconError> {
    let mut has_alpha = false;
    let (chunks, _) = pixels.as_chunks_mut::<4>();
    for pixel in &mut *chunks {
        pixel.swap(0, 2);
        has_alpha |= pixel[3] != 0;
    }
    if !has_alpha {
        for pixel in &mut *chunks {
            pixel[3] = u8::MAX;
        }
    }
    let width = u32::try_from(width).map_err(|_| IconError::InvalidBitmap)?;
    let height = u32::try_from(height).map_err(|_| IconError::InvalidBitmap)?;
    RgbaImage::from_raw(width, height, pixels).ok_or(IconError::InvalidBitmap)
}
