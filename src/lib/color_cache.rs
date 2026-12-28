use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use thiserror::Error;

use crate::types::color_cache::{CachedColor, ColorCache};

pub const COLORS_FILE_NAME: &str = "colors.json";

#[derive(Debug, Error)]
pub enum ColorCacheError {
    #[error("could not find the running executable")]
    Executable(#[source] std::io::Error),
    #[error("the running executable has no parent directory")]
    ExecutableDirectory,
    #[error("could not read color cache {path}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("could not write color cache {path}")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("color cache {path} is not valid JSON")]
    Decode {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("could not encode color cache")]
    Encode(#[source] serde_json::Error),
}

impl ColorCache {
    pub fn get(&self, path: &Path, modified: SystemTime) -> Option<Option<[u8; 3]>> {
        let (modified_secs, modified_nanos) = timestamp(modified);
        self.entries
            .get(&cache_key(path))
            .filter(|entry| {
                entry.modified_secs == modified_secs && entry.modified_nanos == modified_nanos
            })
            .map(|entry| entry.rgb)
    }

    pub fn insert(&mut self, path: &Path, modified: SystemTime, rgb: Option<[u8; 3]>) {
        let (modified_secs, modified_nanos) = timestamp(modified);
        self.entries.insert(
            cache_key(path),
            CachedColor {
                modified_secs,
                modified_nanos,
                rgb,
            },
        );
    }
}

pub fn colors_path() -> Result<PathBuf, ColorCacheError> {
    let executable = std::env::current_exe().map_err(ColorCacheError::Executable)?;
    let directory = executable
        .parent()
        .ok_or(ColorCacheError::ExecutableDirectory)?;
    Ok(directory.join(COLORS_FILE_NAME))
}

pub fn load(path: &Path) -> Result<ColorCache, ColorCacheError> {
    match fs::read_to_string(path) {
        Ok(contents) => serde_json::from_str(&contents).map_err(|source| ColorCacheError::Decode {
            path: path.to_path_buf(),
            source,
        }),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(ColorCache::default()),
        Err(source) => Err(ColorCacheError::Read {
            path: path.to_path_buf(),
            source,
        }),
    }
}

pub fn load_or_empty(path: &Path) -> ColorCache {
    match load(path) {
        Ok(cache) => cache,
        Err(error) => {
            tracing::warn!(%error, "ignoring unreadable color cache");
            ColorCache::default()
        }
    }
}

pub fn save(path: &Path, cache: &ColorCache) -> Result<(), ColorCacheError> {
    let encoded = serde_json::to_string_pretty(cache).map_err(ColorCacheError::Encode)?;
    fs::write(path, format!("{encoded}\n")).map_err(|source| ColorCacheError::Write {
        path: path.to_path_buf(),
        source,
    })
}

fn cache_key(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn timestamp(modified: SystemTime) -> (u64, u32) {
    match modified.duration_since(UNIX_EPOCH) {
        Ok(duration) => (duration.as_secs(), duration.subsec_nanos()),
        Err(_) => (0, 0),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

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
    fn cached_color_hits_with_same_path_and_mtime() {
        let path = Path::new(r"C:\Apps\Example.exe");
        let modified = UNIX_EPOCH + Duration::from_secs(100);
        let mut cache = ColorCache::default();
        cache.insert(path, modified, Some([10, 20, 30]));

        assert_eq!(cache.get(path, modified), Some(Some([10, 20, 30])));
    }

    #[test]
    fn cached_color_misses_when_mtime_changes() {
        let path = Path::new(r"C:\Apps\Example.exe");
        let modified = UNIX_EPOCH + Duration::from_secs(100);
        let changed = modified + Duration::from_secs(1);
        let mut cache = ColorCache::default();
        cache.insert(path, modified, Some([10, 20, 30]));

        assert_eq!(cache.get(path, changed), None);
    }

    #[test]
    fn missing_cache_file_loads_empty() {
        let file = TempFile::new("missing");
        assert_eq!(load_or_empty(file.path()), ColorCache::default());
    }

    #[test]
    fn cache_roundtrips_through_disk() {
        let file = TempFile::new("roundtrip");
        let path = Path::new(r"C:\Apps\Example.exe");
        let modified = UNIX_EPOCH + Duration::from_secs(42);
        let mut cache = ColorCache::default();
        cache.insert(path, modified, Some([1, 2, 3]));
        cache.insert(Path::new(r"C:\Apps\Neutral.exe"), modified, None);
        let Ok(()) = save(file.path(), &cache) else {
            panic!("cache could not be saved");
        };

        let Ok(loaded) = load(file.path()) else {
            panic!("cache could not be loaded");
        };
        assert_eq!(loaded.get(path, modified), Some(Some([1, 2, 3])));
        assert_eq!(
            loaded.get(Path::new(r"C:\Apps\Neutral.exe"), modified),
            Some(None)
        );
    }

    #[test]
    fn corrupt_cache_is_treated_as_empty_and_overwritten() {
        let file = TempFile::new("corrupt");
        let invalid = r#"{ "entries": "#;
        if let Err(error) = fs::write(file.path(), invalid) {
            panic!("could not prepare corrupt cache: {error}");
        }

        let path = Path::new(r"C:\Apps\Example.exe");
        let modified = UNIX_EPOCH + Duration::from_secs(7);
        let mut cache = load_or_empty(file.path());
        assert_eq!(cache, ColorCache::default());
        cache.insert(path, modified, Some([9, 8, 7]));
        let Ok(()) = save(file.path(), &cache) else {
            panic!("recovered cache could not be saved");
        };

        let Ok(reloaded) = load(file.path()) else {
            panic!("overwritten cache could not be loaded");
        };
        assert_eq!(reloaded.get(path, modified), Some(Some([9, 8, 7])));
    }
}
