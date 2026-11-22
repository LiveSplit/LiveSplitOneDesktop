//! Owns the existing auto-splitter text chrome and handle constructors.
//! Settings conversion, runtime writes and row layout stay elsewhere. Callers
//! supply content, placeholders, resolved language and captured appearance, keeping
//! handles on the UI thread. Existing models retain colors during value sync
//! and panel replacement; explicit appearance refreshes update their styles in place.
//! Constructors do not select preferences or write settings.

#[cfg(test)]
mod tests;

use crate::{
    localization::{Label, resolve},
    ui::auto_splitter_form::style::auto_splitter_path_input_style,
};
use livesplit_core::Lang;
use livesplit_gui::{
    text_input::{TextInput, TextInputCaption, TextInputStyle},
    theme::Appearance,
    widgets::{TextInputChrome, TextInputHandle},
};

#[derive(Clone)]
pub struct AutoSplitterSettingTextChrome {
    pub placeholder: String,
    pub style: TextInputStyle,
}

impl TextInputChrome for AutoSplitterSettingTextChrome {
    fn caption(&self) -> TextInputCaption<'_> {
        TextInputCaption::Placeholder(&self.placeholder)
    }

    fn style(&self, _input: &TextInput) -> TextInputStyle {
        self.style.clone()
    }
}

pub fn auto_splitter_setting_text_input_handle(
    text: String,
    lang: Lang,
    appearance: Appearance,
) -> TextInputHandle<AutoSplitterSettingTextChrome> {
    auto_splitter_compact_text_input_handle(
        resolve(Label::AutoSplitterDefaultPlaceholder, lang),
        text,
        appearance,
    )
}

pub fn auto_splitter_compact_text_input_handle(
    placeholder: impl Into<String>,
    text: String,
    appearance: Appearance,
) -> TextInputHandle<AutoSplitterSettingTextChrome> {
    TextInputHandle::new(
        AutoSplitterSettingTextChrome {
            placeholder: placeholder.into(),
            style: auto_splitter_path_input_style(appearance),
        },
        text,
        false,
    )
}
