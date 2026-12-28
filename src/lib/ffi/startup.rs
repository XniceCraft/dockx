use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use thiserror::Error;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW,
};
use windows::core::{PCWSTR, w};

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const VALUE_NAME: PCWSTR = w!("dockx-gpui");

#[derive(Debug, Error)]
pub enum StartupError {
    #[error("could not open the Windows startup registry key (error {0})")]
    Open(u32),
    #[error("could not update the Windows startup entry (error {0})")]
    Write(u32),
    #[error("could not remove the Windows startup entry (error {0})")]
    Delete(u32),
}

pub fn sync_start_at_login(enabled: bool, exe_path: &Path) -> Result<(), StartupError> {
    let key = RegistryKey::open()?;
    if enabled {
        let mut wide = Vec::new();
        wide.push(u16::from(b'"'));
        wide.extend(exe_path.as_os_str().encode_wide());
        wide.push(u16::from(b'"'));
        wide.push(0);
        key.set_value(&wide)
    } else {
        key.delete_value()
    }
}

struct RegistryKey(HKEY);

impl RegistryKey {
    fn open() -> Result<Self, StartupError> {
        let mut handle = HKEY(std::ptr::null_mut());
        let code = open_run_key(&raw mut handle);
        if code == ERROR_SUCCESS.0 {
            Ok(Self(handle))
        } else {
            Err(StartupError::Open(code))
        }
    }

    fn set_value(&self, wide: &[u16]) -> Result<(), StartupError> {
        let bytes: Vec<u8> = wide.iter().flat_map(|unit| unit.to_le_bytes()).collect();
        let code = write_run_value(self.0, &bytes);
        if code == ERROR_SUCCESS.0 {
            Ok(())
        } else {
            Err(StartupError::Write(code))
        }
    }

    fn delete_value(&self) -> Result<(), StartupError> {
        let code = remove_run_value(self.0);
        if code == ERROR_SUCCESS.0 || code == ERROR_FILE_NOT_FOUND.0 {
            Ok(())
        } else {
            Err(StartupError::Delete(code))
        }
    }
}

impl Drop for RegistryKey {
    fn drop(&mut self) {
        close_run_key(self.0);
    }
}

#[expect(
    unsafe_code,
    reason = "RegOpenKeyExW opens the current user startup registry key"
)]
fn open_run_key(handle: *mut HKEY) -> u32 {
    // SAFETY: handle is a valid writable HKEY output and RUN_KEY is a static null-terminated wide string under HKEY_CURRENT_USER.
    let code = unsafe {
        RegOpenKeyExW(
            windows::Win32::System::Registry::HKEY_CURRENT_USER,
            RUN_KEY,
            Some(0),
            KEY_SET_VALUE,
            handle,
        )
    };
    code.0
}

#[expect(
    unsafe_code,
    reason = "RegSetValueExW writes the dockx-gpui startup command"
)]
fn write_run_value(key: HKEY, bytes: &[u8]) -> u32 {
    // SAFETY: key is a live registry handle opened with KEY_SET_VALUE, VALUE_NAME is static, and bytes is the UTF-16 value buffer for REG_SZ.
    let code = unsafe { RegSetValueExW(key, VALUE_NAME, None, REG_SZ, Some(bytes)) };
    code.0
}

#[expect(
    unsafe_code,
    reason = "RegDeleteValueW removes the dockx-gpui startup command"
)]
fn remove_run_value(key: HKEY) -> u32 {
    // SAFETY: key is a live registry handle opened with KEY_SET_VALUE and VALUE_NAME is a static null-terminated wide string.
    let code = unsafe { RegDeleteValueW(key, VALUE_NAME) };
    code.0
}

#[expect(
    unsafe_code,
    reason = "RegCloseKey releases the startup registry key handle"
)]
fn close_run_key(key: HKEY) {
    // SAFETY: key was opened by RegistryKey::open and is closed exactly once when the RegistryKey guard drops.
    let _ = unsafe { RegCloseKey(key) };
}
