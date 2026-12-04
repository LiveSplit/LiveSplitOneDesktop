//! The Variables tab, its shared table, and editable custom-variable models.
//!
//! The variables component synchronizes and applies values through a scoped domain
//! editor borrow. Callers supply the language and appearance readers and
//! keep shared input handles and fonts on the UI thread; authored text stays exact.
//! Models and table chrome capture colors at construction; remove icons observe
//! the same owner during drawing without replacing controls or requesting frames.
//! Appearance changes restyle retained inputs in place, even on inactive tabs.

mod command;
pub use command::VariablesCommand;

use crate::{
    localization::{Label, LanguageHandle, resolve},
    ui::{
        editor_controls::{EditorControls, compact_remove_button, sync_text_input},
        windows::{
            TextPromptDialogConfig, TextPromptSubmit,
            editors::splits::{
                shell::{
                    action::{SplitsEditorAction, SplitsEditorCommand},
                    style::{
                        TAB_CONTENT_PADDING, TAB_SCROLLBAR_INSET, auto_splitter_tab_panel_style,
                        variable_value_input_style, variables_scroll_style, variables_table_style,
                    },
                },
                speedrun_com::Fields,
            },
        },
    },
};
use livesplit_core::{Lang, RunEditor, run::editor::State as RunEditorState};
use livesplit_gui::{
    PopupCommandProducer,
    text_input::{TextInput as TextInputModel, TextInputStyle},
    theme::{Appearance, AppearanceHandle},
    widgets::{
        ActionButton, Align, Card, Column, Flexible, Padding, Row, ScrollViewport, Slot,
        SlotHandle, Table, TextBlock, TextBlockStyle, TextInputChrome, TextInputHandle, Tooltip,
        VerticalAlign,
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
    fn accessibility_label(&self) -> &str {
        // The visible label occupies a sibling table cell. Assistive clients
        // need the same authored name on the editable node itself.
        &self.name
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

/// The mounted Variables table. Site metadata can arrive during a custom edit,
/// so retain the custom cells and the viewport across changes to the site rows.
pub struct VariablesTable {
    body: SlotHandle<SplitsEditorAction>,
    custom_cells: Vec<[SlotHandle<SplitsEditorAction>; 2]>,
    lang: Lang,
    appearance: Appearance,
    popups: PopupCommandProducer,
}

impl VariablesTable {
    /// Build one edge-to-edge table in the tab's scroll viewport. The returned
    /// handle updates its rows until the window replaces the tab or its chrome.
    pub fn mount(
        variable_rows: &[VariableRowInputHandles],
        fields: &Fields,
        language: &LanguageHandle,
        appearance: &AppearanceHandle,
        controls: &EditorControls,
    ) -> (Self, Card<SplitsEditorAction>) {
        let captured = appearance.get();
        let custom_cells = variable_rows
            .iter()
            .map(|row| {
                let label = build_variable_name_cell(
                    row.name.to_string(),
                    language.get(),
                    captured,
                    &controls.popups,
                );
                let value = Row::new()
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
                    ));
                [SlotHandle::new(label), SlotHandle::new(value)]
            })
            .collect();

        let mounted = Self {
            body: SlotHandle::new(Column::new()),
            custom_cells,
            lang: language.get(),
            appearance: captured,
            popups: controls.popups.clone(),
        };
        mounted.update_site_fields(fields);

        let frame = auto_splitter_tab_panel_style(captured);
        let panel = Card::with_style(
            ScrollViewport::new(
                variables_scroll_style(captured),
                Slot::new(mounted.body.clone()),
            )
            .with_scrollbar_over_child_padding(TAB_SCROLLBAR_INSET),
            frame,
        );
        (mounted, panel)
    }

    /// Recompose only when site row membership or labels change. Reusing both
    /// cells preserves text selection, remove-button focus and tooltip state
    /// even when the first custom row moves to a different stripe.
    pub fn update_site_fields(&self, fields: &Fields) {
        if fields.is_empty() && self.custom_cells.is_empty() {
            self.body
                .set_child(build_no_variables_placeholder(self.lang, self.appearance));
            return;
        }

        let mut table = fields.append_rows(
            Table::with_style(variables_table_style(self.appearance)),
            self.lang,
            self.appearance,
            &self.popups,
        );

        // Accessibility addresses a custom cell relative to this boundary:
        // loading site fields must not redirect a pending edit or removal.
        table = table.start_row_group();
        for [label, value] in &self.custom_cells {
            table = table.push_row(Slot::new(label.clone()), Slot::new(value.clone()));
        }
        self.body.set_child(table);
    }
}

fn build_no_variables_placeholder(
    lang: Lang,
    appearance: Appearance,
) -> Padding<SplitsEditorAction> {
    Padding::new(
        TAB_CONTENT_PADDING,
        TextBlock::new(
            resolve(Label::NoVariables, lang),
            appearance.body_text_style(),
        ),
    )
}

fn build_variable_name_cell(
    name: String,
    lang: Lang,
    appearance: Appearance,
    popups: &PopupCommandProducer,
) -> Tooltip<SplitsEditorAction> {
    // Match the web editor: hovering or focusing the custom variable key explains
    // that this is a permanent custom variable rather than a generic metadata field.
    Tooltip::new_with_style(
        Align::new(TextBlock::label(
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
    /// One input row per permanent custom variable of the run as the editor
    /// opened it.
    pub fn new(state: &RunEditorState, appearance: Appearance) -> Self {
        Self {
            variable_rows: permanent_custom_variables(state)
                .map(|(name, value)| {
                    variable_row_input_handles_from_values(name, value, appearance)
                })
                .collect(),
        }
    }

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

pub fn permanent_custom_variables(state: &RunEditorState) -> impl Iterator<Item = (&str, &str)> {
    state
        .metadata
        .custom_variables()
        .filter(|(_, variable)| variable.is_permanent)
        .map(|(name, variable)| (name, variable.value.as_str()))
}
