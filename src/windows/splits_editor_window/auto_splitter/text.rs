//! Owns the existing auto-splitter text chrome and handle constructors.
//! Settings conversion, runtime writes and row layout stay elsewhere. Callers
//! supply content, placeholders and resolved language and keep handles on the UI
//! thread. These constructors do not choose preferences or write runtime settings.

use livesplit_gui::{
    text_input::{TextInput, TextInputStyle},
    widgets::{TextInputChrome, TextInputHandle},
};

use super::super::auto_splitter_path_input_style;
use crate::localization::{Label, resolve};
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
) -> TextInputHandle<AutoSplitterSettingTextChrome> {
    auto_splitter_compact_text_input_handle(
        resolve(Label::AutoSplitterDefaultPlaceholder, lang),
        text,
    )
}

pub(in crate::windows::splits_editor_window) fn auto_splitter_compact_text_input_handle(
    placeholder: impl Into<String>,
    text: String,
) -> TextInputHandle<AutoSplitterSettingTextChrome> {
    TextInputHandle::new(
        AutoSplitterSettingTextChrome {
            placeholder: placeholder.into(),
            style: auto_splitter_path_input_style(),
        },
        text,
        false,
    )
}
