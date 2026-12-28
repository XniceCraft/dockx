use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::types::config::DockConfig;

pub const CONFIG_FILE_NAME: &str = "config.json";
const SHORTCUTS_DIR_NAME: &str = "shortcuts";

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("could not find the running executable")]
    Executable(#[source] std::io::Error),
    #[error("the running executable has no parent directory")]
    ExecutableDirectory,
    #[error("could not read config file {path}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("could not write config file {path}")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("config file {path} is not valid JSON or has an invalid field")]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("could not encode dock config")]
    Encode(#[source] serde_json::Error),
}

fn executable_dir() -> Result<PathBuf, ConfigError> {
    let executable = std::env::current_exe().map_err(ConfigError::Executable)?;
    executable
        .parent()
        .map(Path::to_path_buf)
        .ok_or(ConfigError::ExecutableDirectory)
}

pub fn config_path() -> Result<PathBuf, ConfigError> {
    Ok(executable_dir()?.join(CONFIG_FILE_NAME))
}

pub fn shortcuts_dir() -> Result<PathBuf, ConfigError> {
    Ok(executable_dir()?.join(SHORTCUTS_DIR_NAME))
}

pub fn is_supported_app_path(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("exe") || extension.eq_ignore_ascii_case("lnk")
        })
}

pub fn is_exe_path(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
}

pub fn load_or_create(path: &Path) -> Result<DockConfig, ConfigError> {
    match fs::read_to_string(path) {
        Ok(contents) => parse_config(path, &contents),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let config = DockConfig::default();
            write_config(path, &config)?;
            Ok(config)
        }
        Err(source) => Err(ConfigError::Read {
            path: path.to_path_buf(),
            source,
        }),
    }
}

pub fn parse_config(path: &Path, contents: &str) -> Result<DockConfig, ConfigError> {
    serde_json::from_str(contents).map_err(|source| ConfigError::Parse {
        path: path.to_path_buf(),
        source,
    })
}

pub fn write_config(path: &Path, config: &DockConfig) -> Result<(), ConfigError> {
    let encoded = serde_json::to_string_pretty(config).map_err(ConfigError::Encode)?;
    fs::write(path, format!("{encoded}\n")).map_err(|source| ConfigError::Write {
        path: path.to_path_buf(),
        source,
    })
}

pub fn save_config(config: &DockConfig) -> Result<(), ConfigError> {
    let path = config_path()?;
    write_config(&path, config)
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;
    use crate::types::config::{AppEntry, MonitorSelection};

    struct TempFile(PathBuf);

    impl TempFile {
        fn new(label: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |duration| duration.as_nanos());
            Self(
                std::env::temp_dir()
                    .join(format!("dockx-{label}-{}-{nanos}.json", std::process::id())),
            )
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn accepts_only_exe_and_lnk_extensions() {
        assert!(is_supported_app_path(Path::new(r"C:\Apps\firefox.exe")));
        assert!(is_supported_app_path(Path::new(r"C:\Apps\Editor.LNK")));
        assert!(!is_supported_app_path(Path::new(r"C:\Apps\notes.txt")));
        assert!(!is_supported_app_path(Path::new(r"C:\Apps\folder")));
    }

    #[test]
    fn excluded_app_accepts_only_exe_paths() {
        assert!(is_exe_path(Path::new(r"C:\Apps\Steam.exe")));
        assert!(is_exe_path(Path::new(r"C:\Apps\GAME.EXE")));
        assert!(!is_exe_path(Path::new(r"C:\Apps\Editor.lnk")));
        assert!(!is_exe_path(Path::new(r"C:\Apps\notes.txt")));
        assert!(!is_exe_path(Path::new(r"C:\Apps\folder")));
    }

    #[test]
    fn creates_default_config_when_file_is_missing() {
        let file = TempFile::new("missing");
        let Ok(config) = load_or_create(file.path()) else {
            panic!("missing config was not created");
        };

        assert_eq!(config, DockConfig::default());
        assert_eq!(config.apps.len(), 0);
        let Ok(contents) = fs::read_to_string(file.path()) else {
            panic!("created config could not be read");
        };
        let Ok(written) = serde_json::from_str::<DockConfig>(&contents) else {
            panic!("created config is not valid");
        };
        assert_eq!(written, DockConfig::default());
    }

    #[test]
    fn reads_minimal_config_from_file() {
        let file = TempFile::new("minimal");
        let json = r#"{
            "version": 1,
            "monitor": "primary",
            "startAtLogin": true,
            "apps": [
                { "name": "Firefox", "path": "C:\\Program Files\\Mozilla Firefox\\firefox.exe" }
            ]
        }"#;
        if let Err(error) = fs::write(file.path(), json) {
            panic!("could not prepare config: {error}");
        }

        let Ok(config) = load_or_create(file.path()) else {
            panic!("minimal config did not load");
        };
        assert_eq!(config.monitor, MonitorSelection::Primary);
        assert_eq!(
            config.apps,
            vec![AppEntry {
                name: "Firefox".into(),
                path: PathBuf::from(r"C:\Program Files\Mozilla Firefox\firefox.exe"),
            }]
        );
    }

    #[test]
    fn keeps_invalid_json_file_untouched() {
        let file = TempFile::new("invalid");
        let invalid = r#"{ "apps": [ { "name": "Broken""#;
        if let Err(error) = fs::write(file.path(), invalid) {
            panic!("could not prepare invalid config: {error}");
        }

        assert!(load_or_create(file.path()).is_err());

        let Ok(contents) = fs::read_to_string(file.path()) else {
            panic!("invalid config could not be read back");
        };
        assert_eq!(contents, invalid);
    }

    #[test]
    fn keeps_invalid_schema_file_untouched() {
        let file = TempFile::new("schema");
        let invalid = r#"{
            "monitor": 0,
            "apps": []
        }"#;
        if let Err(error) = fs::write(file.path(), invalid) {
            panic!("could not prepare invalid schema: {error}");
        }

        assert!(load_or_create(file.path()).is_err());

        let Ok(contents) = fs::read_to_string(file.path()) else {
            panic!("invalid schema config could not be read back");
        };
        assert_eq!(contents, invalid);
    }
}
