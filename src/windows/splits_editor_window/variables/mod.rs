//! Custom-variable row handles, input chrome and table/placeholder construction.
//!
//! The variables component synchronizes and applies values through a scoped domain
//! editor borrow; segment and auto-splitter workflows remain separate. Callers supply language and the owner's appearance reader and
//! keep shared input handles and fonts on the UI thread; authored text stays exact.
//! Models and table chrome capture colors at construction; remove icons observe
//! the same owner during drawing without replacing controls or requesting frames.
//! Appearance changes restyle retained inputs in place, even on inactive tabs.

mod command;
pub use command::VariablesCommand;

use crate::{
    localization::{Label, LanguageHandle, resolve},
    windows::{
        EditorControls, TextPromptDialogConfig, TextPromptSubmit,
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
        TextBlockStyle, TextInputChrome, TextInputHandle, Tooltip, VerticalAlign,
    },
};
use std::rc::Rc;

#[cfg(test)]
mod appearance_tests;

// Variable rows share their handles, compact button and table/placeholder
// builders here. Segment and auto-splitter editing have independent state and
// workflows in their own feature modules.

#[derive(Clone)]
pub struct VariableRowInputHandles {
    pub name: Rc<str>,
    pub value: TextInputHandle<VariableValueChrome>,
}

#[derive(Clone)]
pub struct VariableValueChrome {
    name: Rc<str>,
    pub style: TextInputStyle,
}

impl TextInputChrome for VariableValueChrome {
    fn label(&self) -> &str {
        ""
    }

    fn accessibility_label(&self) -> &str {
        // The visible label occupies a sibling table cell. Assistive clients
        // need the same authored name on the editable node itself.
        &self.name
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
        popups,
    )
}

pub fn build_variables_editor_content(
    variable_rows: &[VariableRowInputHandles],
    metadata_content: Option<Slot<SplitsEditorAction>>,
    language: LanguageHandle,
    appearance: &AppearanceHandle,
    controls: &EditorControls,
) -> Card<SplitsEditorAction> {
    let lang = language.get();
    // The view is a snapshot; only its remove controls keep the live reader.
    // The editor updates shared input styles at the same preference boundary.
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
            controls,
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
    controls: &EditorControls,
) -> Table<SplitsEditorAction> {
    let mut table = Table::with_style(variables_table_style(captured));

    for row in variable_rows {
        table = table.push_row(
            build_variable_name_cell(
                row.name.to_string(),
                language.get(),
                captured,
                &controls.popups,
            ),
            Row::new()
                .spacing(8.0)
                .vertical_align(VerticalAlign::Center)
                .push(
                    Flexible::new(controls.retained_input(row.value.clone()))
                        .grow(1.0)
                        .shrink(1.0),
                )
                .push(variable_remove_button(
                    row.name.to_string(),
                    language,
                    appearance.clone(),
                    &controls.popups,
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
    let name: Rc<str> = name.into();
    VariableRowInputHandles {
        name: name.clone(),
        value: TextInputHandle::new(
            VariableValueChrome {
                name,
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

/// Retained permanent-variable rows, keyed by the authored variable names.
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
        if self
            .variable_rows
            .iter()
            .map(|row| row.name.as_ref())
            .ne(permanent_custom_variables(state).map(|(name, _)| name))
        {
            self.variable_rows = permanent_custom_variables(state)
                .map(|(name, value)| {
                    variable_row_input_handles_from_values(name, value, appearance)
                })
                .collect();
            return;
        }

        for (row, (_, value)) in self
            .variable_rows
            .iter()
            .zip(permanent_custom_variables(state))
        {
            sync_text_input(&row.value, value);
        }
    }

    pub fn sync_editor_from_variable_inputs(&self, editor: &mut RunEditor) -> bool {
        let mut changed = false;
        for row in &self.variable_rows {
            row.value.with_field_mut(|field| {
                let value = field.input.text();
                if editor
                    .run()
                    .metadata()
                    .custom_variable(&row.name)
                    .is_some_and(|variable| variable.is_permanent && variable.value != value)
                {
                    editor.set_custom_variable(row.name.as_ref(), value);
                    changed = true;
                }
            });
        }
        changed
    }
}
