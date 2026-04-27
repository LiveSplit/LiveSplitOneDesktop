use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemePreference {
    #[default]
    Dark,
    Light,
}

impl ThemePreference {
    pub const fn to_gui(self) -> livesplit_gui::theme::Appearance {
        match self {
            Self::Dark => livesplit_gui::theme::Appearance::Dark,
            Self::Light => livesplit_gui::theme::Appearance::Light,
        }
    }
}
