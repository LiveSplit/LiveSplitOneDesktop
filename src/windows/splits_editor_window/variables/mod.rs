//! Custom-variable row handles, input chrome and table/placeholder construction.
//!
//! The variables component synchronizes and applies values through a scoped domain
//! editor borrow; segment and auto-splitter workflows remain separate. Callers supply language and the owner's appearance reader and
//! keep shared input handles and fonts on the UI thread; authored text stays exact.
//! Models and table chrome capture colors at construction; remove icons observe
//! the same owner during drawing without replacing controls or requesting frames.
//! System caret width refreshes retained inputs in place, even on inactive tabs.

mod command;
pub use command::VariablesCommand;

use crate::{
    localization::{Label, LanguageHandle, resolve},
    windows::{
        TextPromptDialogConfig, TextPromptSubmit,
        editor_common::compact_remove_button,
        splits_editor_window::{
            action::{SplitsEditorAction, SplitsEditorCommand},
            layout::build_scrollable_splits_editor_tab,
            style::{variable_value_input_style, variables_table_style},
            util::{permanent_custom_variables, sync_text_input},
        },
    },
};
use livesplit_core::{Lang, RunEditor, run::editor::State as RunEditorState};
use livesplit_gui::{
    PopupCommandProducer,
    text_input::{TextInput as TextInputModel, TextInputStyle},
    theme::{Appearance, AppearanceHandle},
    widgets::{
        ActionButton, Align, Card, Column, Flexible, Insets, Padding, Row, Slot, Table, TextBlock,
        TextBlockStyle, TextInput, TextInputChrome, TextInputHandle, Tooltip, VerticalAlign,
    },
};

#[cfg(test)]
mod appearance_tests;

// Variable rows share their handles, compact button and table/placeholder
// builders here. Segment and auto-splitter editing have independent state and
// workflows in their own feature modules.

#[derive(Clone)]
pub struct VariableRowInputHandles {
    pub name: String,
    pub value: TextInputHandle<VariableValueChrome>,
}

#[derive(Clone)]
pub struct VariableValueChrome {
    pub style: TextInputStyle,
}

impl TextInputChrome for VariableValueChrome {
    fn label(&self) -> &str {
        ""
    }

    fn placeholder(&self) -> &str {
        ""
    }

    fn style(&self, _input: &TextInputModel) -> TextInputStyle {
        self.style.clone()
    }
}

// Logical pixels: retain the compact inline removal affordance beside each value.
const REMOVE_SIZE: f32 = 24.0;

fn variable_remove_button(
    name: String,
    language: &LanguageHandle,
    appearance: AppearanceHandle,
    popups: &PopupCommandProducer,
) -> ActionButton<SplitsEditorAction> {
    compact_remove_button(
        SplitsEditorCommand::Variables(VariablesCommand::RemoveCustomVariable(name))
            .with_language(language),
        appearance,
        REMOVE_SIZE,
        true,
        popups,
    )
}

pub fn build_variables_editor_content(
    variable_rows: &[VariableRowInputHandles],
    metadata_content: Option<Slot<SplitsEditorAction>>,
    language: LanguageHandle,
    appearance: &AppearanceHandle,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Card<SplitsEditorAction> {
    let lang = language.get();
    // The view is a snapshot; only its remove controls keep the live reader.
    // Shared value-input handles deliberately keep the chrome they were created with.
    let captured = appearance.get();
    // The retained site slot supplies its own trailing gap only while populated.
    // An empty slot must not reserve spacing above the custom-variable controls.
    let mut content = Column::new();

    if let Some(metadata) = metadata_content {
        content = content.push(metadata);
    }

    if variable_rows.is_empty() {
        content = content.push(build_no_variables_placeholder(lang, captured));
    } else {
        content = content.push(build_variables_table(
            variable_rows,
            &language,
            captured,
            appearance,
            popups,
        ));
    }

    build_scrollable_splits_editor_tab(content, captured)
}

fn build_no_variables_placeholder(
    lang: Lang,
    appearance: Appearance,
) -> Padding<SplitsEditorAction> {
    Padding::new(
        Insets {
            left: 4.0,
            right: 4.0,
            top: 2.0,
            bottom: 2.0,
        },
        TextBlock::new(
            resolve(Label::NoVariables, lang),
            TextBlockStyle {
                wrap: true,
                ..appearance.muted_text_style()
            },
        ),
    )
}

fn build_variables_table(
    variable_rows: &[VariableRowInputHandles],
    language: &LanguageHandle,
    captured: Appearance,
    appearance: &AppearanceHandle,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Table<SplitsEditorAction> {
    let mut table = Table::with_style(variables_table_style(captured));

    for row in variable_rows {
        table = table.push_row(
            build_variable_name_cell(row.name.clone(), language.get(), captured, popups),
            Row::new()
                .spacing(8.0)
                .vertical_align(VerticalAlign::Center)
                .push(
                    Flexible::new(TextInput::retained(row.value.clone(), popups))
                        .grow(1.0)
                        .shrink(1.0),
                )
                .push(variable_remove_button(
                    row.name.clone(),
                    language,
                    appearance.clone(),
                    popups,
                )),
        );
    }

    table
}

fn build_variable_name_cell(
    name: String,
    lang: Lang,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Tooltip<SplitsEditorAction> {
    // Match the web editor: hovering or focusing the custom variable key explains
    // that this is a permanent custom variable rather than a generic metadata field.
    Tooltip::new_with_style(
        Align::new(TextBlock::new(
            name,
            TextBlockStyle {
                wrap: false,
                ..appearance.body_text_style()
            },
        ))
        .vertical(VerticalAlign::Center),
        resolve(Label::CustomVariableTooltip, lang),
        appearance.tooltip_style(),
        popups,
    )
}

pub fn variable_row_input_handles_from_values(
    name: &str,
    value: &str,
    appearance: Appearance,
) -> VariableRowInputHandles {
    VariableRowInputHandles {
        name: name.to_owned(),
        value: TextInputHandle::new(
            VariableValueChrome {
                style: variable_value_input_style(appearance),
            },
            value.to_owned(),
            false,
        ),
    }
}

pub fn custom_variable_prompt_config(lang: Lang) -> TextPromptDialogConfig {
    TextPromptDialogConfig {
        title: resolve(Label::AddVariable, lang).to_owned(),
        description: resolve(Label::AddVariablePrompt, lang).to_owned(),
        label: resolve(Label::Variable, lang).to_owned(),
        placeholder: resolve(Label::Variable, lang).to_owned(),
        default_value: String::new(),
        confirm_label: resolve(Label::Add, lang).to_owned(),
        submit: TextPromptSubmit::AddVariable,
    }
}

/// Retained permanent-variable rows and their existing first-change synchronization.
/// The controller supplies the domain editor/snapshot; this state never owns a window.
pub struct VariablesEditor {
    pub variable_rows: Vec<VariableRowInputHandles>,
}

impl VariablesEditor {
    pub fn sync_variable_inputs_from_editor(
        &mut self,
        state: &RunEditorState,
        appearance: Appearance,
    ) {
        let variables = permanent_custom_variables(state);

        if self.variable_rows.len() != variables.len()
            || self
                .variable_rows
                .iter()
                .zip(&variables)
                .any(|(row, (name, _))| row.name != *name)
        {
            self.variable_rows = variables
                .iter()
                .map(|(name, value)| {
                    variable_row_input_handles_from_values(name, value, appearance)
                })
                .collect();
            return;
        }

        for (row, (_, value)) in self.variable_rows.iter().zip(&variables) {
            sync_text_input(&row.value, value);
        }
    }

    pub fn sync_editor_from_variable_inputs(
        &self,
        editor: &mut RunEditor,
        state: &RunEditorState,
    ) -> bool {
        for row in &self.variable_rows {
            let current_value = state
                .metadata
                .custom_variable(row.name.as_str())
                .filter(|variable| variable.is_permanent)
                .map_or("", |variable| variable.value.as_str());
            let next_value = row.value.text();

            if next_value != current_value {
                editor.set_custom_variable(row.name.as_str(), next_value);
                return true;
            }
        }

        false
    }
}
