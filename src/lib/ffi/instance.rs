use thiserror::Error;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::w;

const MUTEX_NAME: windows::core::PCWSTR = w!("Local\\dockx-gpui-single-instance");

#[derive(Debug, Error)]
pub enum InstanceError {
    #[error("another dockx-gpui instance is already running")]
    AlreadyRunning,
    #[error("could not create the single-instance mutex")]
    Create(#[source] windows::core::Error),
}

pub struct InstanceGuard {
    handle: HANDLE,
}

impl InstanceGuard {
    pub fn acquire() -> Result<Self, InstanceError> {
        let handle = create_mutex()?;
        if last_error() == ERROR_ALREADY_EXISTS {
            close_handle(handle);
            return Err(InstanceError::AlreadyRunning);
        }
        Ok(Self { handle })
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        close_handle(self.handle);
    }
}

#[expect(
    unsafe_code,
    reason = "CreateMutexW creates the named single-instance mutex handle"
)]
fn create_mutex() -> Result<HANDLE, InstanceError> {
    // SAFETY: null attributes requests default security, initial ownership is false, and MUTEX_NAME is a static null-terminated wide string.
    unsafe { CreateMutexW(None, false, MUTEX_NAME) }.map_err(InstanceError::Create)
}

#[expect(
    unsafe_code,
    reason = "GetLastError reads the CreateMutexW result to detect an existing instance"
)]
fn last_error() -> windows::Win32::Foundation::WIN32_ERROR {
    // SAFETY: GetLastError takes no arguments and has no preconditions.
    unsafe { windows::Win32::Foundation::GetLastError() }
}

#[expect(
    unsafe_code,
    reason = "CloseHandle releases the single-instance mutex handle exactly once"
)]
fn close_handle(handle: HANDLE) {
    // SAFETY: handle was created by CreateMutexW and is closed once either before returning AlreadyRunning or in Drop.
    let _ = unsafe { CloseHandle(handle) };
}
