use std::fmt;
use std::path::PathBuf;

use serde::Deserialize;
use serde::de::{self, Deserializer, Visitor};
use serde::ser::{Serialize, Serializer};

fn default_version() -> u32 {
    1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MonitorSelection {
    #[default]
    Primary,
    Index(u32),
}

impl Serialize for MonitorSelection {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Primary => serializer.serialize_str("primary"),
            Self::Index(index) => serializer.serialize_u32(*index),
        }
    }
}

impl<'de> Deserialize<'de> for MonitorSelection {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MonitorVisitor;

        impl Visitor<'_> for MonitorVisitor {
            type Value = MonitorSelection;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("\"primary\" or a monitor index starting at 1")
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                if value.eq_ignore_ascii_case("primary") {
                    Ok(MonitorSelection::Primary)
                } else {
                    Err(E::invalid_value(de::Unexpected::Str(value), &self))
                }
            }

            fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                let index = u32::try_from(value)
                    .ok()
                    .filter(|index| *index > 0)
                    .ok_or_else(|| E::invalid_value(de::Unexpected::Unsigned(value), &self))?;
                Ok(MonitorSelection::Index(index))
            }

            fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                let index = u32::try_from(value)
                    .ok()
                    .filter(|index| *index > 0)
                    .ok_or_else(|| E::invalid_value(de::Unexpected::Signed(value), &self))?;
                Ok(MonitorSelection::Index(index))
            }
        }

        deserializer.deserialize_any(MonitorVisitor)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DockBehavior {
    #[default]
    Visible,
    Hover,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TriggerZone {
    Small,
    #[default]
    Medium,
    Large,
}

fn default_app_maximized_behavior() -> DockBehavior {
    DockBehavior::Hover
}

fn default_fullscreen_behavior() -> DockBehavior {
    DockBehavior::Hidden
}

fn default_hide_timeout_ms() -> u32 {
    1000
}

fn default_hover_trigger_ms() -> u32 {
    0
}

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, Deserialize)]
pub struct AppEntry {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, Deserialize)]
pub struct ExcludedApp {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(default)]
pub struct DockConfig {
    #[serde(default = "default_version")]
    pub version: u32,
    pub monitor: MonitorSelection,
    #[serde(rename = "startAtLogin", default)]
    pub start_at_login: bool,
    #[serde(rename = "triggerZone", default)]
    pub trigger_zone: TriggerZone,
    #[serde(rename = "desktopBehavior", default)]
    pub desktop_behavior: DockBehavior,
    #[serde(rename = "appOpenBehavior", default)]
    pub app_open_behavior: DockBehavior,
    #[serde(
        rename = "appMaximizedBehavior",
        default = "default_app_maximized_behavior"
    )]
    pub app_maximized_behavior: DockBehavior,
    #[serde(rename = "fullscreenBehavior", default = "default_fullscreen_behavior")]
    pub fullscreen_behavior: DockBehavior,
    #[serde(rename = "hideTimeoutMs", default = "default_hide_timeout_ms")]
    pub hide_timeout_ms: u32,
    #[serde(rename = "hoverTriggerMs", default = "default_hover_trigger_ms")]
    pub hover_trigger_ms: u32,
    #[serde(rename = "excludedApps", default)]
    pub excluded_apps: Vec<ExcludedApp>,
    #[serde(default)]
    pub apps: Vec<AppEntry>,
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            version: default_version(),
            monitor: MonitorSelection::default(),
            start_at_login: false,
            trigger_zone: TriggerZone::default(),
            desktop_behavior: DockBehavior::Visible,
            app_open_behavior: DockBehavior::Visible,
            app_maximized_behavior: default_app_maximized_behavior(),
            fullscreen_behavior: default_fullscreen_behavior(),
            hide_timeout_ms: default_hide_timeout_ms(),
            hover_trigger_ms: default_hover_trigger_ms(),
            excluded_apps: Vec::new(),
            apps: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_minimal_config_with_defaults() {
        let json = r#"{
            "version": 1,
            "monitor": "primary",
            "startAtLogin": true,
            "apps": [
                { "name": "Firefox", "path": "C:\\Program Files\\Mozilla Firefox\\firefox.exe" },
                { "name": "Editor", "path": "C:\\Users\\me\\Desktop\\Editor.lnk" }
            ]
        }"#;

        let Ok(config) = serde_json::from_str::<DockConfig>(json) else {
            panic!("minimal config did not parse");
        };

        assert_eq!(config.version, 1);
        assert_eq!(config.monitor, MonitorSelection::Primary);
        assert!(config.start_at_login);
        assert_eq!(config.trigger_zone, TriggerZone::Medium);
        assert_eq!(config.desktop_behavior, DockBehavior::Visible);
        assert_eq!(config.app_open_behavior, DockBehavior::Visible);
        assert_eq!(config.app_maximized_behavior, DockBehavior::Hover);
        assert_eq!(config.fullscreen_behavior, DockBehavior::Hidden);
        assert_eq!(config.hide_timeout_ms, 1000);
        assert_eq!(config.hover_trigger_ms, 0);
        assert_eq!(config.excluded_apps.len(), 0);
        assert_eq!(config.apps.len(), 2);
        assert_eq!(config.apps[0].name, "Firefox");
        assert_eq!(
            config.apps[1].path,
            PathBuf::from(r"C:\Users\me\Desktop\Editor.lnk")
        );
    }

    #[test]
    fn parses_full_config_and_roundtrips() {
        let json = r#"{
            "version": 1,
            "monitor": 2,
            "startAtLogin": false,
            "triggerZone": "large",
            "desktopBehavior": "hidden",
            "appOpenBehavior": "hover",
            "appMaximizedBehavior": "visible",
            "fullscreenBehavior": "visible",
            "hideTimeoutMs": 2500,
            "hoverTriggerMs": 300,
            "excludedApps": [
                { "name": "Steam", "path": "C:\\Steam\\steam.exe" }
            ],
            "apps": [
                { "name": "Terminal", "path": "C:\\Apps\\Terminal.lnk" }
            ]
        }"#;

        let Ok(config) = serde_json::from_str::<DockConfig>(json) else {
            panic!("full config did not parse");
        };

        assert_eq!(config.monitor, MonitorSelection::Index(2));
        assert!(!config.start_at_login);
        assert_eq!(config.trigger_zone, TriggerZone::Large);
        assert_eq!(config.desktop_behavior, DockBehavior::Hidden);
        assert_eq!(config.app_open_behavior, DockBehavior::Hover);
        assert_eq!(config.app_maximized_behavior, DockBehavior::Visible);
        assert_eq!(config.fullscreen_behavior, DockBehavior::Visible);
        assert_eq!(config.hide_timeout_ms, 2500);
        assert_eq!(config.hover_trigger_ms, 300);
        assert_eq!(config.excluded_apps.len(), 1);
        assert_eq!(config.excluded_apps[0].name, "Steam");
        assert_eq!(config.apps.len(), 1);

        let Ok(encoded) = serde_json::to_string(&config) else {
            panic!("config did not encode");
        };
        assert!(encoded.contains(r#""monitor":2"#));
        assert!(encoded.contains(r#""triggerZone":"large""#));
        assert!(encoded.contains(r#""desktopBehavior":"hidden""#));
        assert!(encoded.contains(r#""appOpenBehavior":"hover""#));
        assert!(encoded.contains(r#""appMaximizedBehavior":"visible""#));
        assert!(encoded.contains(r#""fullscreenBehavior":"visible""#));
        assert!(encoded.contains(r#""hideTimeoutMs":2500"#));
        assert!(encoded.contains(r#""hoverTriggerMs":300"#));

        let Ok(decoded) = serde_json::from_str::<DockConfig>(&encoded) else {
            panic!("encoded config did not parse");
        };
        assert_eq!(decoded, config);
    }

    #[test]
    fn rejects_zero_monitor_index() {
        let json = r#"{ "monitor": 0 }"#;
        assert!(serde_json::from_str::<DockConfig>(json).is_err());
    }
}
