use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use thiserror::Error;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::PCWSTR;

#[derive(Debug, Error)]
pub enum LaunchError {
    #[error("ShellExecuteW failed with code {code} while starting {path}")]
    ShellExecute { path: PathBuf, code: isize },
}

pub fn launch(
    target: &Path,
    arguments: &str,
    working_directory: Option<&Path>,
) -> Result<(), LaunchError> {
    let target_wide = wide_null(target.as_os_str());
    let arguments_wide = wide_null(OsStr::new(arguments));
    let directory_wide = working_directory.map(|directory| wide_null(directory.as_os_str()));
    let directory_pointer = directory_wide
        .as_ref()
        .map_or_else(PCWSTR::null, |wide| PCWSTR::from_raw(wide.as_ptr()));

    let result = shell_execute(
        &target_wide,
        &arguments_wide,
        directory_pointer,
        SW_SHOWNORMAL,
    );
    let code = result.0 as isize;
    if code <= 32 {
        Err(LaunchError::ShellExecute {
            path: target.to_path_buf(),
            code,
        })
    } else {
        Ok(())
    }
}

pub fn open_file_location(path: &Path) -> Result<(), LaunchError> {
    let explorer = wide_null(OsStr::new("explorer.exe"));
    let arguments = wide_null(OsStr::new(&format!(
        "/select,\"{}\"",
        path.to_string_lossy()
    )));
    let result = shell_execute(&explorer, &arguments, PCWSTR::null(), SW_SHOWNORMAL);
    let code = result.0 as isize;
    if code <= 32 {
        Err(LaunchError::ShellExecute {
            path: path.to_path_buf(),
            code,
        })
    } else {
        Ok(())
    }
}

fn wide_null(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

#[expect(
    unsafe_code,
    reason = "ShellExecuteW starts the resolved executable or shortcut through the Windows shell"
)]
fn shell_execute(
    target: &[u16],
    arguments: &[u16],
    working_directory: PCWSTR,
    show_command: windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD,
) -> windows::Win32::Foundation::HINSTANCE {
    // SAFETY: all buffers are null-terminated UTF-16 strings that outlive the call; no window handle is required.
    unsafe {
        ShellExecuteW(
            None,
            PCWSTR::null(),
            PCWSTR::from_raw(target.as_ptr()),
            PCWSTR::from_raw(arguments.as_ptr()),
            working_directory,
            show_command,
        )
    }
}
