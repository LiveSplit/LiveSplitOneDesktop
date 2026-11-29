//! Owns the auto-splitter editor feature's state, tab assembly and caller-facing
//! contracts. Runtime implementation and run-editor mutations remain outside the
//! view builders. Callers keep widget handles on the UI thread and associate live
//! settings with the selected module through the existing workflow below.

mod command;
use crate::{
    localization::{self, Label, LanguageHandle},
    timer::auto_splitter::draft::ModuleDraft,
    ui::{
        auto_splitter_form::{AutoSplitterSettingTextChrome, AutoSplitterSettingsEditor},
        editor_controls::EditorControls,
        windows::editors::splits::shell::{action::SplitsEditorAction, layout},
    },
};
pub use command::AutoSplitterCommand;
use livesplit_core::RunEditor;
use livesplit_gui::{
    theme::{Appearance, AppearanceHandle},
    widgets::{Card, Column, Slot, SlotHandle, TextInputHandle},
};
use std::time::Instant;

pub mod catalog;
mod workflow;

pub fn build_auto_splitter_editor_content(
    settings_panel: SlotHandle<SplitsEditorAction>,
    catalog: &catalog::AutoSplitterSelection,
    appearance: Appearance,
) -> Card<SplitsEditorAction> {
    layout::build_scrollable_splits_editor_tab(
        Column::new()
            .spacing(16.0)
            .push(catalog.build())
            .push(Slot::new(settings_panel)),
        appearance,
    )
}

/// Owns the editor's selected module and controls. Settings are live, but only
/// a successful OK installs a replacement. Presentation stays on the UI thread.
pub struct AutoSplitterEditor {
    pub catalog: catalog::AutoSplitterSelection,
    pub auto_splitter_path: TextInputHandle<AutoSplitterSettingTextChrome>,
    pub module: ModuleDraft,
    pub auto_splitter_settings: AutoSplitterSettingsEditor<SplitsEditorAction>,
    pub next_auto_splitter_settings_poll_at: Instant,
    pub auto_splitter_path_edit_deadline: Option<Instant>,
    pub language: LanguageHandle,
    pub appearance: AppearanceHandle,
    pub controls: EditorControls,
}

/// A bounded core-editor borrow for auto-splitter operations. No metadata widget
/// or shell reference enters it. Discovery reads the game from the run being edited.
pub struct AutoSplitterEdit<'a> {
    state: &'a mut AutoSplitterEditor,
    editor: &'a mut RunEditor,
}

impl AutoSplitterEditor {
    pub fn edit<'a>(&'a mut self, editor: &'a mut RunEditor) -> AutoSplitterEdit<'a> {
        AutoSplitterEdit {
            state: self,
            editor,
        }
    }

    pub fn should_poll_auto_splitter_settings(&self, visible: bool) -> bool {
        visible
            && self.auto_splitter_settings.active_runtime_path.is_some()
            && self.auto_splitter_settings.selected_path
                == self.auto_splitter_settings.active_runtime_path
    }
}

impl AutoSplitterEdit<'_> {
    fn resolve(&self, label: Label) -> &'static str {
        localization::resolve(label, self.state.language.get())
    }
}
