//! Owns the existing auto-splitter text chrome and handle constructors.
//! Settings conversion, runtime writes and row layout stay elsewhere. Callers
//! supply content, placeholders, resolved language and captured appearance, keeping
//! handles on the UI thread. Existing models retain that style during value sync
//! and panel replacement; constructors do not select preferences or write settings.

use livesplit_gui::{
    text_input::{TextInput, TextInputStyle},
    theme::Appearance,
    widgets::{TextInputChrome, TextInputHandle},
};

use crate::{
    localization::{Label, resolve},
    windows::splits_editor_window::style::auto_splitter_path_input_style,
};
use livesplit_core::Lang;

#[derive(Clone)]
pub(in crate::windows::splits_editor_window) struct AutoSplitterSettingTextChrome {
    pub(in crate::windows::splits_editor_window) placeholder: String,
    pub(in crate::windows::splits_editor_window) style: TextInputStyle,
}

impl TextInputChrome for AutoSplitterSettingTextChrome {
    fn label(&self) -> &str {
        ""
    }

    fn placeholder(&self) -> &str {
        &self.placeholder
    }

    fn style(&self, _input: &TextInput) -> TextInputStyle {
        self.style.clone()
    }
}

pub(in crate::windows::splits_editor_window) fn auto_splitter_setting_text_input_handle(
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

pub(in crate::windows::splits_editor_window) fn auto_splitter_compact_text_input_handle(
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
