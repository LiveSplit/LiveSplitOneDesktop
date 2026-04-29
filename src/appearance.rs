use std::sync::{OnceLock, RwLock};

use livesplit_gui::winit::window::Theme;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemePreference {
    #[default]
    Automatic,
    Dark,
    Light,
}

impl ThemePreference {
    pub const fn resolve(self, system_theme: Option<Theme>) -> livesplit_gui::theme::Appearance {
        match self {
            Self::Automatic => match system_theme {
                Some(Theme::Light) => livesplit_gui::theme::Appearance::Light,
                _ => livesplit_gui::theme::Appearance::Dark,
            },
            Self::Dark => livesplit_gui::theme::Appearance::Dark,
            Self::Light => livesplit_gui::theme::Appearance::Light,
        }
    }

    pub const fn to_window_theme(self) -> Option<Theme> {
        match self {
            Self::Automatic => None,
            Self::Dark => Some(Theme::Dark),
            Self::Light => Some(Theme::Light),
        }
    }
}

static CURRENT_THEME_PREFERENCE: OnceLock<RwLock<ThemePreference>> = OnceLock::new();

pub fn set_current_theme_preference(theme: ThemePreference) {
    *CURRENT_THEME_PREFERENCE
        .get_or_init(|| RwLock::new(ThemePreference::Automatic))
        .write()
        .expect("current theme preference lock should not be poisoned") = theme;
}

pub fn current_theme_preference() -> ThemePreference {
    *CURRENT_THEME_PREFERENCE
        .get_or_init(|| RwLock::new(ThemePreference::Automatic))
        .read()
        .expect("current theme preference lock should not be poisoned")
}
