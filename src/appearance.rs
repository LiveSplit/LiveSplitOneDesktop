//! Persisted theme selection and its pure native-window/paint projections.
//!
//! The application owns the live selection and supplies the observed system theme.
//! This module neither stores current preferences nor observes the OS; Automatic
//! retains the native default even when its paint appearance resolves explicitly.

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
