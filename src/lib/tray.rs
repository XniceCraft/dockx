use thiserror::Error;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

pub const TRAY_TOOLTIP: &str = "xdock";
const SETTINGS_MENU_ID: &str = "dockx-settings";
const EXIT_MENU_ID: &str = "dockx-exit";
const TRAY_ICON_BYTES: &[u8] = include_bytes!("../../assets/tray-icons/dock-tray-32.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Settings,
    Exit,
}

#[derive(Debug, Error)]
pub enum TrayError {
    #[error("could not decode the tray icon")]
    Decode(#[source] image::ImageError),
    #[error("tray icon dimensions are invalid")]
    Icon(#[source] tray_icon::BadIcon),
    #[error("could not create the tray menu")]
    Menu(#[source] tray_icon::menu::Error),
    #[error("could not create the system tray icon")]
    Build(#[source] tray_icon::Error),
}

pub struct TrayGuard {
    _icon: TrayIcon,
    settings_id: MenuId,
    exit_id: MenuId,
}

impl TrayGuard {
    pub fn new() -> Result<Self, TrayError> {
        let icon = load_icon()?;
        let settings_item = MenuItem::with_id(SETTINGS_MENU_ID, "Settings", true, None);
        let exit_item = MenuItem::with_id(EXIT_MENU_ID, "Exit", true, None);
        let settings_id = settings_item.id().clone();
        let exit_id = exit_item.id().clone();
        let menu = Menu::with_items(&[&settings_item, &exit_item]).map_err(TrayError::Menu)?;
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(TRAY_TOOLTIP)
            .with_icon(icon)
            .build()
            .map_err(TrayError::Build)?;
        Ok(Self {
            _icon: icon,
            settings_id,
            exit_id,
        })
    }

    pub fn poll_actions(&self) -> Vec<TrayAction> {
        let mut actions = Vec::new();
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if let Some(action) = self.action_for(&event.id) {
                actions.push(action);
            }
        }
        actions
    }

    fn action_for(&self, id: &MenuId) -> Option<TrayAction> {
        action_for(id, &self.settings_id, &self.exit_id)
    }
}

fn action_for(id: &MenuId, settings_id: &MenuId, exit_id: &MenuId) -> Option<TrayAction> {
    if id == settings_id {
        Some(TrayAction::Settings)
    } else if id == exit_id {
        Some(TrayAction::Exit)
    } else {
        None
    }
}

fn load_icon() -> Result<Icon, TrayError> {
    let image = image::load_from_memory(TRAY_ICON_BYTES).map_err(TrayError::Decode)?;
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    Icon::from_rgba(rgba.into_raw(), width, height).map_err(TrayError::Icon)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_ids_resolve_to_actions() {
        let settings_id = MenuId::new(SETTINGS_MENU_ID);
        let exit_id = MenuId::new(EXIT_MENU_ID);
        assert_eq!(
            action_for(&settings_id, &settings_id, &exit_id),
            Some(TrayAction::Settings)
        );
        assert_eq!(
            action_for(&exit_id, &settings_id, &exit_id),
            Some(TrayAction::Exit)
        );
        assert_eq!(
            action_for(&MenuId::new("other"), &settings_id, &exit_id),
            None
        );
    }

    #[test]
    fn tray_icon_bytes_decode() {
        let image = image::load_from_memory(TRAY_ICON_BYTES);
        assert!(image.is_ok());
    }
}
