use std::borrow::Cow;

use gpui_kit::assets::Assets as KitAssets;
use gpui_kit::{App, AssetSource, SharedString};
use thiserror::Error;

const FONT_PATHS: [&str; 4] = [
    "fonts/Geist-Regular.ttf",
    "fonts/Geist-Medium.ttf",
    "fonts/Geist-SemiBold.ttf",
    "fonts/Geist-Bold.ttf",
];

const GENERIC_APP_ICON: &str = "icons/generic-app.svg";

#[derive(Clone, Copy, Debug, Default)]
pub struct Assets;

#[derive(Debug, Error)]
pub enum AssetsError {
    #[error("missing embedded asset: {0}")]
    Missing(&'static str),
    #[error("failed to register fonts: {0}")]
    RegisterFonts(String),
}

impl Assets {
    pub fn load_fonts(cx: &mut App) -> Result<(), AssetsError> {
        let fonts = FONT_PATHS
            .iter()
            .map(|path| {
                Self.load(path)
                    .map_err(|error| AssetsError::RegisterFonts(error.to_string()))?
                    .ok_or(AssetsError::Missing(path))
            })
            .collect::<Result<Vec<_>, AssetsError>>()?;

        cx.text_system()
            .add_fonts(fonts)
            .map_err(|error| AssetsError::RegisterFonts(error.to_string()))
    }
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        let embedded: Option<&'static [u8]> = match path {
            GENERIC_APP_ICON => Some(include_bytes!("../assets/icons/generic-app.svg")),
            "fonts/Geist-Regular.ttf" => Some(include_bytes!("../assets/fonts/Geist-Regular.ttf")),
            "fonts/Geist-Medium.ttf" => Some(include_bytes!("../assets/fonts/Geist-Medium.ttf")),
            "fonts/Geist-SemiBold.ttf" => {
                Some(include_bytes!("../assets/fonts/Geist-SemiBold.ttf"))
            }
            "fonts/Geist-Bold.ttf" => Some(include_bytes!("../assets/fonts/Geist-Bold.ttf")),
            _ => None,
        };

        if let Some(bytes) = embedded {
            return Ok(Some(Cow::Borrowed(bytes)));
        }

        KitAssets.load(path)
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        let mut assets: Vec<SharedString> = FONT_PATHS
            .iter()
            .copied()
            .chain(std::iter::once(GENERIC_APP_ICON))
            .filter(|asset| asset.starts_with(path))
            .map(SharedString::from)
            .collect();
        assets.extend(KitAssets.list(path)?);
        Ok(assets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embeds_dock_icon_and_fonts() {
        for path in FONT_PATHS.iter().chain(std::iter::once(&GENERIC_APP_ICON)) {
            let Ok(Some(bytes)) = Assets.load(path) else {
                panic!("embedded asset missing: {path}");
            };
            assert!(!bytes.is_empty());
        }
    }

    #[test]
    fn delegates_component_icons_to_kit_assets() {
        let Ok(Some(bytes)) = Assets.load("icons/plus.svg") else {
            panic!("kit icon asset is not reachable");
        };
        assert!(!bytes.is_empty());
        assert!(Assets.list("icons/").is_ok_and(|assets| assets.len() > 1));
    }
}
