use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, Global, Hsla, RenderImage, SharedString, Task};
use image::{Frame, RgbaImage};

use crate::color;
use crate::color_cache;
use crate::config::{self, ConfigError};
use crate::ffi::icon;
use crate::ffi::launch::{self, LaunchError};
use crate::ffi::process_windows::{self, AppWindow, WindowSnapshot};
use crate::ffi::shortcut::{self, ResolvedShortcut, ShortcutError};
use crate::theme::tokens::duration;
use crate::types::color_cache::ColorCache;
use crate::types::config::{AppEntry, DockConfig};
use crate::types::dock::AppRunningState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddAppOutcome {
    Added,
    Duplicate,
    Unsupported,
    Failed,
}

pub enum OpenApp {
    NoEntry,
    Launched,
    Activated,
    Minimized,
    Missing(SharedString),
    Failed(LaunchError),
}

#[derive(Debug, Clone)]
pub struct DockEntry {
    pub id: SharedString,
    pub name: SharedString,
    pub is_missing: bool,
    pub icon: Option<Arc<RenderImage>>,
    pub main_color: Option<Hsla>,
    pub running: AppRunningState,
    source_path: PathBuf,
    executable: Option<String>,
    shortcut: Option<ResolvedShortcut>,
    missing_message: Option<SharedString>,
}

impl DockEntry {
    pub fn missing_message(&self) -> Option<SharedString> {
        self.missing_message.clone()
    }

    pub fn source_path(&self) -> &Path {
        &self.source_path
    }
}

pub struct DockState {
    config: DockConfig,
    entries: Vec<DockEntry>,
    config_error: Option<SharedString>,
    visual_task: Option<Task<()>>,
    running_task: Option<Task<()>>,
    #[cfg(test)]
    config_path_override: Option<PathBuf>,
    #[cfg(test)]
    shortcuts_dir_override: Option<PathBuf>,
}

#[derive(Clone)]
pub struct DockStateGlobal(pub Entity<DockState>);

impl Global for DockStateGlobal {}

impl DockState {
    pub fn load(cx: &mut Context<Self>) -> Self {
        let mut state = Self {
            config: DockConfig::default(),
            entries: Vec::new(),
            config_error: None,
            visual_task: None,
            running_task: None,
            #[cfg(test)]
            config_path_override: None,
            #[cfg(test)]
            shortcuts_dir_override: None,
        };
        state.reload();
        state.spawn_visual_load(cx);
        state.spawn_running_poll(cx);
        state
    }

    pub fn reload(&mut self) {
        let loaded = config::config_path()
            .and_then(|path| config::load_or_create(&path).map(|config| (path, config)));
        match loaded {
            Ok((path, config)) => {
                tracing::info!(?path, apps = config.apps.len(), "loaded dock config");
                self.config = config;
                self.entries = self.config.apps.iter().map(resolve_entry).collect();
                self.config_error = None;
            }
            Err(error) => {
                tracing::error!(%error, "could not load dock config");
                self.config_error = Some(config_error_message(&error));
            }
        }
    }

    fn spawn_visual_load(&mut self, cx: &mut Context<Self>) {
        let jobs: Vec<(SharedString, PathBuf)> = self
            .entries
            .iter()
            .filter(|entry| !entry.is_missing)
            .map(|entry| (entry.id.clone(), entry.source_path.clone()))
            .collect();
        if jobs.is_empty() {
            return;
        }
        let _ = self.visual_task.take();
        self.visual_task = Some(cx.spawn(async move |this, cx| {
            let visuals = cx.background_spawn(async move { load_visuals(jobs) }).await;
            let _ = this.update(cx, |state, cx| {
                for visual in visuals {
                    if let Some(entry) =
                        state.entries.iter_mut().find(|entry| entry.id == visual.id)
                    {
                        entry.icon = visual.icon;
                        entry.main_color = visual.main_color;
                    }
                }
                cx.notify();
            });
        }));
    }

    pub(crate) fn refresh_visuals(&mut self, cx: &mut Context<Self>) {
        self.spawn_visual_load(cx);
    }

    fn spawn_running_poll(&mut self, cx: &mut Context<Self>) {
        let _ = self.running_task.take();
        self.running_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(duration::running_poll())
                    .await;
                let snapshot = cx
                    .background_spawn(async { process_windows::snapshot() })
                    .await;
                let updated = this.update(cx, |state, cx| {
                    if state.apply_window_snapshot(&snapshot) {
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        }));
    }

    fn apply_window_snapshot(&mut self, snapshot: &WindowSnapshot) -> bool {
        let mut changed = false;
        for entry in &mut self.entries {
            let next = resolve_running_state(
                entry.executable.as_deref(),
                &snapshot.windows,
                snapshot.foreground,
            );
            if entry.running != next {
                entry.running = next;
                changed = true;
            }
        }
        changed
    }

    pub fn entries(&self) -> &[DockEntry] {
        &self.entries
    }

    pub fn app_count(&self) -> usize {
        self.entries.len()
    }

    pub fn config_error(&self) -> Option<SharedString> {
        self.config_error.clone()
    }

    pub fn config(&self) -> &DockConfig {
        &self.config
    }

    pub fn add_app_at(&mut self, path: &Path, insert_index: usize) -> AddAppOutcome {
        if self.config_error.is_some() {
            return AddAppOutcome::Failed;
        }
        if !config::is_supported_app_path(path) {
            return AddAppOutcome::Unsupported;
        }
        if self.contains_app(path) {
            return AddAppOutcome::Duplicate;
        }

        let copied = if is_lnk_path(path) {
            let directory = {
                #[cfg(test)]
                {
                    self.shortcuts_dir_override
                        .clone()
                        .map_or_else(config::shortcuts_dir, Ok)
                }
                #[cfg(not(test))]
                {
                    config::shortcuts_dir()
                }
            };
            let directory = match directory {
                Ok(directory) => directory,
                Err(error) => {
                    tracing::error!(%error, "could not resolve shortcuts directory");
                    return AddAppOutcome::Failed;
                }
            };
            match copy_shortcut_to(path, &directory) {
                Ok(copied) => Some(copied),
                Err(error) => {
                    tracing::error!(%error, path = %path.display(), "could not copy shortcut");
                    return AddAppOutcome::Failed;
                }
            }
        } else {
            None
        };
        let stored_path = copied.clone().unwrap_or_else(|| path.to_path_buf());
        let index = insert_index.min(self.config.apps.len());
        let entry = AppEntry {
            name: display_name(path),
            path: stored_path.clone(),
        };
        self.config.apps.insert(index, entry);
        let resolved = resolve_entry(&self.config.apps[index]);
        self.entries.insert(index, resolved);
        if let Err(error) = self.persist() {
            self.config.apps.remove(index);
            self.entries.remove(index);
            if let Some(copied) = copied {
                let _ = fs::remove_file(copied);
            }
            tracing::error!(%error, "could not save dock config");
            self.config_error = Some(config_error_message(&error));
            return AddAppOutcome::Failed;
        }
        AddAppOutcome::Added
    }

    pub fn reorder_app(&mut self, from_index: usize, to_index: usize) -> bool {
        if self.config_error.is_some() || from_index >= self.config.apps.len() {
            return false;
        }
        let target = to_index.min(self.config.apps.len() - 1);
        if from_index == target {
            return false;
        }
        let entry = self.config.apps.remove(from_index);
        self.config.apps.insert(target, entry);
        let resolved = self.entries.remove(from_index);
        self.entries.insert(target, resolved);
        if let Err(error) = self.persist() {
            let entry = self.config.apps.remove(target);
            self.config.apps.insert(from_index, entry);
            let resolved = self.entries.remove(target);
            self.entries.insert(from_index, resolved);
            tracing::error!(%error, "could not save dock config");
            self.config_error = Some(config_error_message(&error));
            return false;
        }
        true
    }

    pub fn remove_app(&mut self, index: usize) -> bool {
        if self.config_error.is_some() || index >= self.config.apps.len() {
            return false;
        }
        let entry = self.config.apps.remove(index);
        let resolved = self.entries.remove(index);
        if let Err(error) = self.persist() {
            self.config.apps.insert(index, entry);
            self.entries.insert(index, resolved);
            tracing::error!(%error, "could not save dock config");
            self.config_error = Some(config_error_message(&error));
            return false;
        }
        true
    }

    pub fn apply_settings(&mut self, settings: &DockConfig) -> bool {
        if self.config_error.is_some() {
            return false;
        }
        let previous = self.config.clone();
        self.config.monitor = settings.monitor;
        self.config.start_at_login = settings.start_at_login;
        self.config.trigger_zone = settings.trigger_zone;
        self.config.desktop_behavior = settings.desktop_behavior;
        self.config.app_open_behavior = settings.app_open_behavior;
        self.config.app_maximized_behavior = settings.app_maximized_behavior;
        self.config.fullscreen_behavior = settings.fullscreen_behavior;
        self.config.hide_timeout_ms = settings.hide_timeout_ms;
        self.config.hover_trigger_ms = settings.hover_trigger_ms;
        self.config
            .excluded_apps
            .clone_from(&settings.excluded_apps);
        if let Err(error) = self.persist() {
            self.config = previous;
            tracing::error!(%error, "could not save dock settings");
            self.config_error = Some(config_error_message(&error));
            return false;
        }
        true
    }

    fn persist(&self) -> Result<(), ConfigError> {
        #[cfg(test)]
        if let Some(path) = &self.config_path_override {
            return config::write_config(path, &self.config);
        }
        config::save_config(&self.config)
    }

    fn contains_app(&self, path: &Path) -> bool {
        let candidate = normalized_path(path);
        let candidate_target = resolved_target(path).map(|target| normalized_path(&target));
        self.config.apps.iter().enumerate().any(|(index, app)| {
            if normalized_path(&app.path) == candidate {
                return true;
            }
            let Some(target) = candidate_target.as_deref() else {
                return false;
            };
            self.entries
                .get(index)
                .and_then(|entry| entry.shortcut.as_ref())
                .is_some_and(|shortcut| normalized_path(&shortcut.target) == target)
        })
    }

    pub fn open_app(&self, index: usize) -> OpenApp {
        let Some(entry) = self.entries.get(index) else {
            return OpenApp::NoEntry;
        };
        if let Some(message) = entry.missing_message() {
            return OpenApp::Missing(message);
        }
        match entry.running {
            AppRunningState::Focused { hwnd } => {
                process_windows::minimize_window(hwnd);
                return OpenApp::Minimized;
            }
            AppRunningState::Running { hwnd } => {
                process_windows::focus_or_restore_window(hwnd);
                return OpenApp::Activated;
            }
            AppRunningState::NotRunning => {}
        }
        let Some(shortcut) = &entry.shortcut else {
            return OpenApp::NoEntry;
        };
        match launch::launch(
            &shortcut.target,
            &shortcut.arguments,
            shortcut.working_directory.as_deref(),
        ) {
            Ok(()) => OpenApp::Launched,
            Err(error) => OpenApp::Failed(error),
        }
    }
}

pub(crate) fn resolve_running_state(
    executable: Option<&str>,
    windows: &[AppWindow],
    foreground: Option<isize>,
) -> AppRunningState {
    let Some(executable) = executable else {
        return AppRunningState::NotRunning;
    };
    let Some(window) = windows
        .iter()
        .find(|window| window.executable == executable)
    else {
        return AppRunningState::NotRunning;
    };
    if foreground == Some(window.hwnd) {
        AppRunningState::Focused { hwnd: window.hwnd }
    } else {
        AppRunningState::Running { hwnd: window.hwnd }
    }
}

struct LoadedVisual {
    id: SharedString,
    icon: Option<Arc<RenderImage>>,
    main_color: Option<Hsla>,
}

pub(crate) fn normalized_path(path: &Path) -> String {
    let resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let text = resolved.to_string_lossy().replace('/', "\\").to_lowercase();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
}

fn is_lnk_path(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
}

fn copy_shortcut_to(source: &Path, directory: &Path) -> std::io::Result<PathBuf> {
    fs::create_dir_all(directory)?;
    let file_name = source.file_name().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "shortcut path has no file name",
        )
    })?;
    let mut destination = directory.join(file_name);
    if destination.exists() {
        let stem = source
            .file_stem()
            .and_then(OsStr::to_str)
            .unwrap_or("shortcut");
        let extension = source.extension().and_then(OsStr::to_str).unwrap_or("lnk");
        for suffix in 2_u32.. {
            destination = directory.join(format!("{stem} ({suffix}).{extension}"));
            if !destination.exists() {
                break;
            }
        }
    }
    fs::copy(source, &destination)?;
    Ok(destination)
}

fn resolved_target(path: &Path) -> Option<PathBuf> {
    let extension = path.extension().and_then(OsStr::to_str)?;
    if extension.eq_ignore_ascii_case("exe") {
        return Some(path.to_path_buf());
    }
    if extension.eq_ignore_ascii_case("lnk") && path.exists() {
        return shortcut::resolve(path).ok().map(|resolved| resolved.target);
    }
    None
}

pub(crate) fn display_name(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
    let mut characters = stem.chars();
    let Some(first) = characters.next() else {
        return "App".to_owned();
    };
    let mut name = first.to_uppercase().collect::<String>();
    name.push_str(characters.as_str());
    name
}

fn load_visuals(jobs: Vec<(SharedString, PathBuf)>) -> Vec<LoadedVisual> {
    let cache_path = color_cache::colors_path();
    let mut cache = cache_path.as_ref().map_or_else(
        |_| ColorCache::default(),
        |path| color_cache::load_or_empty(path),
    );
    let mut dirty = false;
    let mut visuals = Vec::with_capacity(jobs.len());
    for (id, path) in jobs {
        let Some(rgba) = extract_icon(&path) else {
            visuals.push(LoadedVisual {
                id,
                icon: None,
                main_color: None,
            });
            continue;
        };
        let modified = fs::metadata(&path)
            .and_then(|metadata| metadata.modified())
            .ok();
        let color_rgb = match modified {
            Some(modified) => {
                if let Some(cached) = cache.get(&path, modified) {
                    cached
                } else {
                    let computed = color::main_color_rgb(&rgba);
                    cache.insert(&path, modified, computed);
                    dirty = true;
                    computed
                }
            }
            None => color::main_color_rgb(&rgba),
        };
        visuals.push(LoadedVisual {
            id,
            icon: Some(render_image(rgba)),
            main_color: color_rgb.map(color::rgb_to_hsla),
        });
    }
    if dirty
        && let Ok(path) = cache_path
        && let Err(error) = color_cache::save(&path, &cache)
    {
        tracing::warn!(%error, "could not save color cache");
    }
    visuals
}

fn extract_icon(path: &Path) -> Option<RgbaImage> {
    match icon::extract_icon(path) {
        Ok(image) => Some(image),
        Err(error) => {
            tracing::warn!(%error, path = %path.display(), "could not extract app icon");
            None
        }
    }
}

pub(crate) fn load_app_icon(path: &Path) -> Option<Arc<RenderImage>> {
    extract_icon(path).map(render_image)
}

fn render_image(mut rgba: RgbaImage) -> Arc<RenderImage> {
    let (pixels, _) = rgba.as_chunks_mut::<4>();
    for pixel in pixels {
        pixel.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![Frame::new(rgba)]))
}

fn resolve_entry(entry: &AppEntry) -> DockEntry {
    let name: SharedString = entry.name.clone().into();
    let path = entry.path.clone();
    let id: SharedString = format!("dock-tile:{}:{}", entry.name, path.display()).into();
    if !path.exists() {
        let message = format!("{name} cannot open: {} is missing", path.display());
        return missing_entry(id, name.clone(), path, message);
    }

    match shortcut::resolve(&path) {
        Ok(resolved) => {
            if resolved.target.exists() {
                let executable = Some(process_windows::normalize_executable_path(&resolved.target));
                DockEntry {
                    id,
                    name,
                    is_missing: false,
                    icon: None,
                    main_color: None,
                    running: AppRunningState::NotRunning,
                    source_path: path,
                    executable,
                    shortcut: Some(resolved),
                    missing_message: None,
                }
            } else {
                let missing_path: PathBuf = resolved.target.clone();
                DockEntry {
                    id,
                    name: name.clone(),
                    is_missing: true,
                    icon: None,
                    main_color: None,
                    running: AppRunningState::NotRunning,
                    source_path: path,
                    executable: None,
                    shortcut: None,
                    missing_message: Some(
                        format!("{name} cannot open: {} is missing", missing_path.display()).into(),
                    ),
                }
            }
        }
        Err(error) => {
            let reason = match error {
                ShortcutError::UnsupportedExtension(extension) if extension.is_empty() => {
                    format!(
                        "{name} cannot open: {} has no supported file type",
                        path.display()
                    )
                }
                ShortcutError::UnsupportedExtension(extension) => {
                    format!("{name} cannot open: .{extension} is not supported, use .exe or .lnk")
                }
                ShortcutError::MissingTarget => {
                    format!(
                        "{name} cannot open: {} has no shortcut target",
                        path.display()
                    )
                }
                ShortcutError::Com(_) => {
                    format!(
                        "{name} cannot open: {} could not be resolved",
                        path.display()
                    )
                }
            };
            missing_entry(id, name, path, reason)
        }
    }
}

fn missing_entry(
    id: SharedString,
    name: SharedString,
    source_path: PathBuf,
    message: String,
) -> DockEntry {
    DockEntry {
        id,
        name,
        is_missing: true,
        icon: None,
        main_color: None,
        running: AppRunningState::NotRunning,
        source_path,
        executable: None,
        shortcut: None,
        missing_message: Some(message.into()),
    }
}

fn config_error_message(error: &ConfigError) -> SharedString {
    match error {
        ConfigError::Parse { .. } => {
            "config.json is invalid. Fix the file and restart the dock.".into()
        }
        ConfigError::Read { .. } => {
            "config.json could not be read. Check file permissions and restart.".into()
        }
        ConfigError::Write { .. } | ConfigError::Encode(_) => {
            "config.json could not be created. Check the app folder.".into()
        }
        ConfigError::Executable(_) | ConfigError::ExecutableDirectory => {
            "config.json location could not be found.".into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::config::{DockBehavior, ExcludedApp, MonitorSelection, TriggerZone};

    fn window(hwnd: isize, executable: &str) -> AppWindow {
        AppWindow {
            hwnd,
            executable: executable.to_owned(),
        }
    }

    struct TempConfig(PathBuf, PathBuf);

    impl TempConfig {
        fn new(label: &str) -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |duration| duration.as_nanos());
            let base = format!("dockx-state-{label}-{}-{nanos}", std::process::id());
            Self(
                std::env::temp_dir().join(format!("{base}.json")),
                std::env::temp_dir().join(format!("{base}-shortcuts")),
            )
        }

        fn state(&self) -> DockState {
            DockState {
                config: DockConfig::default(),
                entries: Vec::new(),
                config_error: None,
                visual_task: None,
                running_task: None,
                config_path_override: Some(self.0.clone()),
                shortcuts_dir_override: Some(self.1.clone()),
            }
        }
    }

    impl Drop for TempConfig {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
            let _ = fs::remove_dir_all(&self.1);
        }
    }

    #[test]
    fn adds_exe_and_lnk_apps_with_derived_names() {
        let file = TempConfig::new("add");
        let mut state = file.state();
        let source_dir = file.0.with_extension("source");
        if let Err(error) = fs::create_dir_all(&source_dir) {
            panic!("could not create source directory: {error}");
        }
        let source_shortcut = source_dir.join("Editor.lnk");
        if let Err(error) = fs::write(&source_shortcut, b"shortcut") {
            panic!("could not create source shortcut: {error}");
        }

        assert_eq!(
            state.add_app_at(Path::new(r"C:\Apps\firefox.exe"), 0),
            AddAppOutcome::Added
        );
        assert_eq!(state.add_app_at(&source_shortcut, 1), AddAppOutcome::Added);
        assert_eq!(state.config.apps.len(), 2);
        assert_eq!(state.config.apps[0].name, "Firefox");
        assert_eq!(state.config.apps[1].name, "Editor");
        assert_eq!(state.entries.len(), 2);
        let copied = state.config.apps[1].path.clone();
        assert!(copied.starts_with(&file.1));
        assert_eq!(copied.file_name(), Some(OsStr::new("Editor.lnk")));
        assert!(copied.exists());
        let _ = fs::remove_file(&source_shortcut);
        assert!(copied.exists());

        let saved = fs::read_to_string(&file.0).unwrap_or_default();
        assert!(saved.contains(r"C:\\Apps\\firefox.exe"));
        assert!(saved.contains(&copied.to_string_lossy().replace('\\', r"\\")));
        assert!(!saved.contains("Apps\\\\Editor.lnk"));
        let _ = fs::remove_dir_all(&source_dir);
    }

    #[test]
    fn adding_duplicate_is_ignored_case_insensitively() {
        let file = TempConfig::new("duplicate");
        let mut state = file.state();
        assert_eq!(
            state.add_app_at(Path::new(r"C:\Apps\Firefox.exe"), 0),
            AddAppOutcome::Added
        );
        assert_eq!(
            state.add_app_at(Path::new(r"c:\apps\FIREFOX.EXE"), 0),
            AddAppOutcome::Duplicate
        );
        assert_eq!(state.config.apps.len(), 1);
        assert_eq!(state.entries.len(), 1);
    }

    #[test]
    fn rejects_unsupported_extension() {
        let file = TempConfig::new("unsupported");
        let mut state = file.state();
        assert_eq!(
            state.add_app_at(Path::new(r"C:\Apps\notes.txt"), 0),
            AddAppOutcome::Unsupported
        );
        assert_eq!(
            state.add_app_at(Path::new(r"C:\Apps\noext"), 0),
            AddAppOutcome::Unsupported
        );
        assert_eq!(state.config.apps.len(), 0);
    }

    #[test]
    fn reorders_apps_and_saves_immediately() {
        let file = TempConfig::new("reorder");
        let mut state = file.state();
        assert_eq!(
            state.add_app_at(Path::new(r"C:\Apps\alpha.exe"), 0),
            AddAppOutcome::Added
        );
        assert_eq!(
            state.add_app_at(Path::new(r"C:\Apps\beta.exe"), 1),
            AddAppOutcome::Added
        );
        assert_eq!(
            state.add_app_at(Path::new(r"C:\Apps\gamma.exe"), 2),
            AddAppOutcome::Added
        );

        assert!(state.reorder_app(0, 2));
        let names: Vec<_> = state
            .config
            .apps
            .iter()
            .map(|app| app.name.as_str())
            .collect();
        assert_eq!(names, ["Beta", "Gamma", "Alpha"]);
        let entry_names: Vec<_> = state
            .entries
            .iter()
            .map(|entry| entry.name.as_ref())
            .collect();
        assert_eq!(entry_names, ["Beta", "Gamma", "Alpha"]);

        let Ok(saved) = fs::read_to_string(&file.0) else {
            panic!("saved config could not be read");
        };
        let Ok(config) = serde_json::from_str::<DockConfig>(&saved) else {
            panic!("saved config is not valid");
        };
        assert_eq!(config.apps[0].name, "Beta");
        assert!(!state.reorder_app(5, 0));
    }

    #[test]
    fn removes_app_and_saves_immediately() {
        let file = TempConfig::new("remove");
        let mut state = file.state();
        assert_eq!(
            state.add_app_at(Path::new(r"C:\Apps\alpha.exe"), 0),
            AddAppOutcome::Added
        );
        assert_eq!(
            state.add_app_at(Path::new(r"C:\Apps\beta.exe"), 1),
            AddAppOutcome::Added
        );

        assert!(state.remove_app(0));
        assert_eq!(state.config.apps.len(), 1);
        assert_eq!(state.config.apps[0].name, "Beta");
        assert_eq!(state.entries.len(), 1);
        let Ok(saved) = fs::read_to_string(&file.0) else {
            panic!("saved config could not be read");
        };
        let Ok(config) = serde_json::from_str::<DockConfig>(&saved) else {
            panic!("saved config is not valid");
        };
        assert_eq!(config.apps.len(), 1);
        assert!(!state.remove_app(9));
    }

    #[test]
    fn apply_settings_updates_behavior_and_persists() {
        let file = TempConfig::new("settings");
        let mut state = file.state();
        assert_eq!(
            state.add_app_at(Path::new(r"C:\Apps\firefox.exe"), 0),
            AddAppOutcome::Added
        );
        let mut draft = state.config.clone();
        draft.monitor = MonitorSelection::Index(2);
        draft.start_at_login = true;
        draft.trigger_zone = TriggerZone::Large;
        draft.desktop_behavior = DockBehavior::Hidden;
        draft.app_open_behavior = DockBehavior::Hover;
        draft.app_maximized_behavior = DockBehavior::Visible;
        draft.fullscreen_behavior = DockBehavior::Hover;
        draft.hide_timeout_ms = 2500;
        draft.hover_trigger_ms = 300;
        draft.excluded_apps = vec![ExcludedApp {
            name: "Steam".to_owned(),
            path: PathBuf::from(r"C:\Steam\steam.exe"),
        }];

        assert!(state.apply_settings(&draft));
        assert_eq!(state.config.monitor, MonitorSelection::Index(2));
        assert!(state.config.start_at_login);
        assert_eq!(state.config.trigger_zone, TriggerZone::Large);
        assert_eq!(state.config.desktop_behavior, DockBehavior::Hidden);
        assert_eq!(state.config.app_open_behavior, DockBehavior::Hover);
        assert_eq!(state.config.app_maximized_behavior, DockBehavior::Visible);
        assert_eq!(state.config.fullscreen_behavior, DockBehavior::Hover);
        assert_eq!(state.config.hide_timeout_ms, 2500);
        assert_eq!(state.config.hover_trigger_ms, 300);
        assert_eq!(state.config.excluded_apps, draft.excluded_apps);
        assert_eq!(state.config.apps.len(), 1);
        assert!(state.config_error.is_none());

        let Ok(saved) = fs::read_to_string(&file.0) else {
            panic!("saved config could not be read");
        };
        let Ok(config) = serde_json::from_str::<DockConfig>(&saved) else {
            panic!("saved config is not valid");
        };
        assert_eq!(config.monitor, MonitorSelection::Index(2));
        assert!(config.start_at_login);
        assert_eq!(config.trigger_zone, TriggerZone::Large);
        assert_eq!(config.desktop_behavior, DockBehavior::Hidden);
        assert_eq!(config.app_open_behavior, DockBehavior::Hover);
        assert_eq!(config.app_maximized_behavior, DockBehavior::Visible);
        assert_eq!(config.fullscreen_behavior, DockBehavior::Hover);
        assert_eq!(config.hide_timeout_ms, 2500);
        assert_eq!(config.hover_trigger_ms, 300);
        assert_eq!(config.excluded_apps.len(), 1);
        assert_eq!(config.apps.len(), 1);
    }

    #[test]
    fn apply_settings_rolls_back_when_persist_fails() {
        let file = TempConfig::new("settings-fail");
        let mut state = file.state();
        let missing_dir = file
            .0
            .with_file_name(format!("dockx-missing-{}.json", std::process::id()))
            .join("config.json");
        state.config_path_override = Some(missing_dir);
        let mut draft = state.config.clone();
        draft.monitor = MonitorSelection::Index(2);
        draft.start_at_login = true;

        assert!(!state.apply_settings(&draft));
        assert_eq!(state.config.monitor, MonitorSelection::Primary);
        assert!(!state.config.start_at_login);
        assert!(state.config_error.is_some());
    }

    #[test]
    fn missing_executable_is_not_running() {
        let windows = [window(10, r"c:\apps\firefox.exe")];
        assert_eq!(
            resolve_running_state(None, &windows, Some(10)),
            AppRunningState::NotRunning
        );
    }

    #[test]
    fn unmatched_executable_is_not_running() {
        let windows = [window(10, r"c:\apps\firefox.exe")];
        assert_eq!(
            resolve_running_state(Some(r"c:\apps\editor.exe"), &windows, Some(10)),
            AppRunningState::NotRunning
        );
    }

    #[test]
    fn running_app_uses_first_window_in_z_order() {
        let windows = [
            window(20, r"c:\apps\editor.exe"),
            window(11, r"c:\apps\firefox.exe"),
            window(10, r"c:\apps\firefox.exe"),
        ];
        assert_eq!(
            resolve_running_state(Some(r"c:\apps\firefox.exe"), &windows, Some(20)),
            AppRunningState::Running { hwnd: 11 }
        );
    }

    #[test]
    fn app_owning_foreground_window_is_focused() {
        let windows = [
            window(11, r"c:\apps\firefox.exe"),
            window(10, r"c:\apps\firefox.exe"),
        ];
        assert_eq!(
            resolve_running_state(Some(r"c:\apps\firefox.exe"), &windows, Some(11)),
            AppRunningState::Focused { hwnd: 11 }
        );
    }
}
