use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use thiserror::Error;
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{Interface, PCWSTR};

use crate::ffi::com::ComGuard;

const WIDE_BUFFER_LEN: usize = 32_768;

#[derive(Debug, Error)]
pub enum ShortcutError {
    #[error("shortcut target could not be resolved")]
    Com(#[source] windows::core::Error),
    #[error("shortcut has no target path")]
    MissingTarget,
    #[error("unsupported file type: {0}")]
    UnsupportedExtension(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedShortcut {
    pub target: PathBuf,
    pub arguments: String,
    pub working_directory: Option<PathBuf>,
}

pub fn resolve(path: &Path) -> Result<ResolvedShortcut, ShortcutError> {
    match extension(path).as_deref() {
        Some(extension) if extension.eq_ignore_ascii_case("lnk") => resolve_lnk(path),
        Some(extension) if extension.eq_ignore_ascii_case("exe") => Ok(ResolvedShortcut {
            target: path.to_path_buf(),
            arguments: String::new(),
            working_directory: path.parent().map(Path::to_path_buf),
        }),
        Some(extension) => Err(ShortcutError::UnsupportedExtension(extension.to_owned())),
        None => Err(ShortcutError::UnsupportedExtension(String::new())),
    }
}

fn extension(path: &Path) -> Option<String> {
    path.extension().and_then(OsStr::to_str).map(str::to_owned)
}

fn resolve_lnk(path: &Path) -> Result<ResolvedShortcut, ShortcutError> {
    let _com = ComGuard::new().map_err(ShortcutError::Com)?;
    let wide_path = wide_null(path.as_os_str());
    let shell_link: IShellLinkW = create_shell_link()?;
    let persist_file: IPersistFile = shell_link.cast().map_err(ShortcutError::Com)?;
    load_shortcut(&persist_file, &wide_path)?;

    let target = read_target(&shell_link)?;
    let arguments = read_arguments(&shell_link)?;
    let working_directory = read_working_directory(&shell_link)?;
    Ok(ResolvedShortcut {
        target: PathBuf::from(target),
        arguments,
        working_directory: working_directory
            .filter(|directory| !directory.is_empty())
            .map(PathBuf::from),
    })
}

#[expect(
    unsafe_code,
    reason = "CoCreateInstance creates the ShellLink COM object"
)]
fn create_shell_link() -> Result<IShellLinkW, ShortcutError> {
    // SAFETY: ShellLink is a registered COM class and the returned interface is typed as IShellLinkW.
    unsafe {
        CoCreateInstance(
            &ShellLink,
            None::<&windows::core::IUnknown>,
            CLSCTX_INPROC_SERVER,
        )
    }
    .map_err(ShortcutError::Com)
}

#[expect(
    unsafe_code,
    reason = "IPersistFile::Load opens the shortcut file through COM"
)]
fn load_shortcut(persist_file: &IPersistFile, wide_path: &[u16]) -> Result<(), ShortcutError> {
    // SAFETY: wide_path is a null-terminated UTF-16 path and the persist file interface is live.
    unsafe { persist_file.Load(PCWSTR(wide_path.as_ptr()), STGM_READ) }.map_err(ShortcutError::Com)
}

#[expect(
    unsafe_code,
    reason = "IShellLinkW::GetPath reads the shortcut target into a caller buffer"
)]
fn read_target(shell_link: &IShellLinkW) -> Result<String, ShortcutError> {
    let mut buffer = vec![0_u16; WIDE_BUFFER_LEN];
    let mut find_data = WIN32_FIND_DATAW::default();
    // SAFETY: buffer and find_data are valid writable buffers for the duration of the call.
    unsafe { shell_link.GetPath(&mut buffer, &raw mut find_data, 0) }
        .map_err(ShortcutError::Com)?;
    let target = wide_to_string(&buffer);
    if target.is_empty() {
        Err(ShortcutError::MissingTarget)
    } else {
        Ok(target)
    }
}

#[expect(
    unsafe_code,
    reason = "IShellLinkW::GetArguments reads the shortcut arguments into a caller buffer"
)]
fn read_arguments(shell_link: &IShellLinkW) -> Result<String, ShortcutError> {
    let mut buffer = vec![0_u16; WIDE_BUFFER_LEN];
    // SAFETY: buffer is a valid writable output buffer for the duration of the call.
    unsafe { shell_link.GetArguments(&mut buffer) }.map_err(ShortcutError::Com)?;
    Ok(wide_to_string(&buffer))
}

#[expect(
    unsafe_code,
    reason = "IShellLinkW::GetWorkingDirectory reads the shortcut working directory into a caller buffer"
)]
fn read_working_directory(shell_link: &IShellLinkW) -> Result<Option<String>, ShortcutError> {
    let mut buffer = vec![0_u16; WIDE_BUFFER_LEN];
    // SAFETY: buffer is a valid writable output buffer for the duration of the call.
    unsafe { shell_link.GetWorkingDirectory(&mut buffer) }.map_err(ShortcutError::Com)?;
    let directory = wide_to_string(&buffer);
    if directory.is_empty() {
        Ok(None)
    } else {
        Ok(Some(directory))
    }
}

fn wide_null(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

fn wide_to_string(wide: &[u16]) -> String {
    let length = wide
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..length])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_direct_executable() {
        let path = Path::new(r"C:\Apps\Example.exe");
        let Ok(resolved) = resolve(path) else {
            panic!("direct executable did not resolve");
        };

        assert_eq!(resolved.target, path);
        assert_eq!(resolved.arguments, "");
        assert_eq!(resolved.working_directory, Some(PathBuf::from(r"C:\Apps")));
    }

    #[test]
    fn rejects_unsupported_extension() {
        assert!(matches!(
            resolve(Path::new(r"C:\Apps\notes.txt")),
            Err(ShortcutError::UnsupportedExtension(_))
        ));
    }
}
