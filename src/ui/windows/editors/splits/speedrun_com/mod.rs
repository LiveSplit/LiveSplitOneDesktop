//! Retained Speedrun.com dropdowns and the window's download boundary.
//!
//! API/cache policy lives in the application service and Core. These controls
//! accept site-provided choices, preserve imported labels and mutate only their
//! supplied RunEditor. No drawing or layout operation starts network work.

mod command;
mod presentation;
pub mod rules;
pub use command::Command;
pub use presentation::Presentation;

use crate::{
    integrations::speedrun_com::GameInfo,
    localization::{Label, resolve},
    ui::{
        commands::SplitsEditorWindowCommand,
        windows::editors::splits::{
            SplitsEditorWindow,
            metadata::fields::{default_category_suggestions, set_metadata_input_suggestions},
            shell::action::SplitsEditorAction,
        },
    },
};
use livesplit_core::{Lang, RunEditor, run::RunMetadata};
use livesplit_gui::{
    theme::Appearance,
    widgets::{
        Align, Dropdown, DropdownHandle, Table, TextBlock, Toggle, ToggleHandle, Tooltip, Update,
        VerticalAlign,
    },
};

#[derive(Clone, PartialEq, Eq)]
enum Key {
    Region,
    Platform,
    Variable(String),
}

struct Field {
    key: Key,
    tooltip: Label,
    label: String,
    handle: DropdownHandle,
    // Chrome refreshes must preserve a pending selection. Only a changed
    // domain value overrides it; imported labels remain exact.
    stored_value: String,
}

#[derive(Default)]
pub struct Fields {
    rows: Vec<Field>,
    emulator: Option<ToggleHandle>,
}

impl Fields {
    /// Whether no site rows or emulator control need space in the Variables tab.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.emulator.is_none()
    }

    /// Reconcile by field identity so shared global-variable selections survive
    /// category or chrome changes. Only site choices can be newly selected; an
    /// imported value stays visible until the runner explicitly replaces it.
    /// Return whether row structure/labels changed and need new widgets. Value
    /// and choice updates stay in the existing handles without replacing focus.
    pub fn sync(
        &mut self,
        info: Option<&GameInfo>,
        category: &str,
        metadata: &RunMetadata,
        lang: Lang,
    ) -> bool {
        let Some(info) = info else {
            let changed = !self.rows.is_empty() || self.emulator.is_some();
            self.rows.clear();
            self.emulator = None;
            return changed;
        };

        let mut descriptions = Vec::new();

        if !info.regions.is_empty() {
            descriptions.push((
                Key::Region,
                resolve(Label::Region, lang).to_owned(),
                Label::RegionDescription,
                info.regions.clone(),
            ));
        }

        if !info.platforms.is_empty() {
            descriptions.push((
                Key::Platform,
                resolve(Label::Platform, lang).to_owned(),
                Label::PlatformDescription,
                info.platforms.clone(),
            ));
        }

        for variable in &info.game.variables.data {
            if variable.applies_to(info.category(category)) {
                descriptions.push((
                    Key::Variable(variable.name.clone()),
                    variable.name.clone(),
                    Label::SpeedrunComVariableTooltip,
                    variable
                        .values
                        .values
                        .iter()
                        .map(|(_, value)| value.label.clone())
                        .collect(),
                ));
            }
        }

        // Choices and selected values live in retained handles. Replacing the
        // widgets is needed only when the row structure or its labels change;
        // an unrelated search result must not steal a dropdown's focus.
        let structure_changed = self.rows.len() != descriptions.len()
            || self
                .rows
                .iter()
                .zip(&descriptions)
                .any(|(field, next)| field.key != next.0 || field.label != next.1);
        let had_emulator = self.emulator.is_some();
        let mut previous = std::mem::take(&mut self.rows);

        for (key, label, tooltip, mut choices) in descriptions {
            choices.insert(0, String::new());

            let value = match &key {
                Key::Region => metadata.region_name(),
                Key::Platform => metadata.platform_name(),
                Key::Variable(name) => metadata
                    .speedrun_com_variables
                    .get(name)
                    .map_or("", String::as_str),
            };

            // A removed/renamed site value may still be present in imported
            // splits. Keep that exact value selectable while it is stored, so
            // opening the editor never silently changes or erases run metadata.
            if !choices.iter().any(|choice| choice == value) {
                choices.push(value.to_owned());
            }

            let field = if let Some(index) = previous.iter().position(|field| field.key == key) {
                let mut field = previous.remove(index);
                let selected = if field.stored_value != value {
                    value.to_owned()
                } else {
                    field
                        .handle
                        .selected_text()
                        .unwrap_or_else(|| value.to_owned())
                };

                let selection = choices
                    .iter()
                    .position(|choice| choice == &selected)
                    .or_else(|| choices.iter().position(|choice| choice == value));
                field.handle.set_items(choices);
                field.handle.set_selected(selection);
                field.label = label;
                value.clone_into(&mut field.stored_value);
                field
            } else {
                let selected = choices.iter().position(|choice| choice == value);
                Field {
                    key,
                    label,
                    tooltip,
                    stored_value: value.to_owned(),
                    handle: DropdownHandle::new(choices, selected),
                }
            };

            self.rows.push(field);
        }

        // Like the web editor, show the emulator control if allowed or if an
        // imported run already uses one, so that value can always be cleared.
        if info.game.ruleset.emulators_allowed || metadata.uses_emulator() {
            let handle = self
                .emulator
                .get_or_insert_with(|| ToggleHandle::new(metadata.uses_emulator()));
            handle.set(metadata.uses_emulator());
        } else {
            self.emulator = None;
        }

        structure_changed || had_emulator != self.emulator.is_some()
    }

    pub fn apply(&mut self, editor: &mut RunEditor) -> bool {
        let mut changed = false;

        for field in &mut self.rows {
            let Some(value) = field.handle.selected_text() else {
                continue;
            };

            let current = match &field.key {
                Key::Region => editor.run().metadata().region_name(),
                Key::Platform => editor.run().metadata().platform_name(),
                Key::Variable(name) => editor
                    .run()
                    .metadata()
                    .speedrun_com_variables
                    .get(name)
                    .map_or("", String::as_str),
            };

            if current == value {
                continue;
            }

            value.clone_into(&mut field.stored_value);

            match &field.key {
                Key::Region => editor.set_region_name(value),
                Key::Platform => editor.set_platform_name(value),
                Key::Variable(name) if value.is_empty() => {
                    editor.remove_speedrun_com_variable(name)
                }
                Key::Variable(name) => editor.set_speedrun_com_variable(name.as_str(), value),
            }

            changed = true;
        }

        if let Some(emulator) = &self.emulator
            && emulator.get() != editor.run().metadata().uses_emulator()
        {
            editor.set_emulator_usage(emulator.get());
            changed = true;
        }

        changed
    }

    /// Append site controls in their display order to the Variables tab's table.
    pub fn append_rows(
        &self,
        mut table: Table<SplitsEditorAction>,
        lang: Lang,
        appearance: Appearance,
        popups: &livesplit_gui::PopupCommandProducer,
    ) -> Table<SplitsEditorAction> {
        for field in &self.rows {
            table = table.push_row(
                Tooltip::new_with_style(
                    Align::new(TextBlock::label(
                        field.label.clone(),
                        appearance.body_text_style(),
                    ))
                    .vertical(VerticalAlign::Center),
                    resolve(field.tooltip, lang),
                    appearance.tooltip_style(),
                    popups,
                ),
                Dropdown::new_with_style(
                    field.handle.clone(),
                    "",
                    appearance.dropdown_style(),
                    popups,
                )
                .with_accessibility_label(field.label.clone()),
            );
        }

        if let Some(emulator) = &self.emulator {
            table = table.push_row(
                Tooltip::new_with_style(
                    Align::new(TextBlock::label(
                        resolve(Label::UsesEmulator, lang),
                        appearance.body_text_style(),
                    ))
                    .vertical(VerticalAlign::Center),
                    resolve(Label::UsesEmulatorDescription, lang),
                    appearance.tooltip_style(),
                    popups,
                ),
                Toggle::<SplitsEditorAction>::new_with_style(
                    "",
                    emulator.clone(),
                    appearance.toggle_style(),
                )
                .with_accessibility_label(resolve(Label::UsesEmulator, lang)),
            );
        }

        table
    }
}

impl SplitsEditorWindow {
    pub fn with_speedrun_com_service(
        mut self,
        service: crate::integrations::speedrun_com::Service,
    ) -> Self {
        let enabled = self.speedrun_com.enabled();
        self.speedrun_com = crate::integrations::speedrun_com::Integration::with_service(service);
        self.speedrun_com
            .configure(enabled, self.editor.run().game_name());

        let state = self.editor_state();
        self.rebuild_content(&state);

        self
    }

    pub fn configure_speedrun_com(&mut self, enabled: bool) {
        if enabled != self.speedrun_com.enabled() {
            // A new consent interval starts from the current draft; old name
            // snapshots must not overwrite edits made with integration disabled.
            self.site_metadata_drafts.clear();
        }

        self.speedrun_com
            .configure(enabled, self.editor.run().game_name());
        self.refresh_speedrun_com();
        let state = self.editor_state();
        self.rebuild_content(&state);
    }

    /// Called only when metadata changes or a background task completes. The
    /// fuzzy index and its collections are never copied during steady drawing.
    pub fn refresh_speedrun_com(&mut self) {
        let game = self.editor.run().game_name();
        self.speedrun_com.sync_game(game);
        self.metadata.game_name.with_field_mut(|field| {
            let suggestions = self.speedrun_com.suggestions();
            let mut current = field.data.suggestions.borrow_mut();

            if current.as_slice() != suggestions {
                current.clear();
                current.extend_from_slice(suggestions);
            }
        });
        let categories =
            self.speedrun_com
                .info()
                .map_or_else(default_category_suggestions, |info| {
                    info.categories
                        .iter()
                        .map(|category| category.name.clone())
                        .collect()
                });
        set_metadata_input_suggestions(&self.metadata.category_name, categories);

        if self.speedrun_fields.sync(
            self.speedrun_com.info(),
            self.editor.run().category_name(),
            self.editor.run().metadata(),
            self.language.get(),
        ) && let Some(table) = &self.variables_table
        {
            table.update_site_fields(&self.speedrun_fields);
        }
    }

    pub fn take_speedrun_com_result(&mut self) -> Update<SplitsEditorWindowCommand> {
        let metadata_changed = self.speedrun_com.take_results();
        let rules = self.speedrun_rules.take_results();
        let changed = metadata_changed || rules.changed;
        let failure = rules.link_failed.then(|| self.rules_link_error());

        if metadata_changed {
            self.refresh_speedrun_com();
            self.refresh_speedrun_content();
        } else if rules.changed {
            // Image snapshots invalidate the mounted Markdown's cached layout.
            // Keep its links and scroll owner mounted while decoding completes.
            self.sync_speedrun_presentation();
        }

        failure.unwrap_or_else(|| Update::redraw_if(changed))
    }
}

#[cfg(test)]
mod tests;
