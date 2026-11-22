//! Speedrun.com editor actions. Labels remain caller-localized or authored link
//! text; the window owns retry and asynchronous native browser dispatch.

use crate::localization::{Label, resolve};
use livesplit_core::Lang;

#[derive(Clone, PartialEq, Eq)]
pub enum Command {
    Retry,
    OpenLink { url: String, label: String },
}

impl Command {
    pub fn label(&self, lang: Lang) -> &str {
        match self {
            Self::Retry => resolve(Label::RetrySpeedrunCom, lang),
            Self::OpenLink { label, .. } => label,
        }
    }
}
