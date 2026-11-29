//! Owns synchronization between layout-editor state and its existing controls.
//! Action dispatch and widget composition stay elsewhere. Callers keep the shared
//! editor open on the UI thread; current run options, menu snapshots, selection,
//! structural signatures and pending setting application run in this order,
//! so value-only changes keep the current settings controls and focus.

use crate::ui::{
    settings_table::{
        SettingsPanelAppearance, SettingsPanelMessages, SettingsPanelSignature, SettingsUiContext,
        build_settings_panel, settings_panel_signature,
    },
    windows::editors::layout::{
        LayoutEditorAction, LayoutEditorCommand, LayoutEditorWindow, SettingsSyncResult,
        SettingsTab, menu::build_add_component_menu_entries,
    },
};
use livesplit_core::{
    layout::editor::{ButtonsState, State as LayoutEditorState},
    settings::{SettingsDescription, Value},
};
use livesplit_gui::widgets::SelectableListItem;

impl LayoutEditorWindow {
    pub fn rebuild_root(&mut self) {
        let state = self.editor_state();
        self.sync_component_list(&state);
        // The popup only gives us back an action ID, so we snapshot the custom
        // variable names that were used to build the menu. That keeps the
        // pseudo-component actions aligned with the visible entries even though
        // the underlying variables come from the current run rather than the
        // layout editor itself.
        self.add_component_custom_variables = self.current_custom_variables();

        let (entries, actions) = build_add_component_menu_entries(
            state.layout_direction,
            &self.add_component_custom_variables,
            self.language.get(),
        );

        self.add_component_menu.set_entries(entries);
        self.add_component_actions = actions;
        // The surrounding root rebuild already invalidates these presentation changes.
        let _ = self
            .settings_tab
            .set_selected(self.active_settings_tab.index());
        self.sync_action_buttons(&state.buttons);

        let comparisons = self.current_comparisons();

        let settings_panel = build_settings_panel(
            current_settings_description(&state, self.active_settings_tab),
            SettingsPanelMessages::new(
                LayoutEditorAction::new(
                    LayoutEditorCommand::ApplySettingsControls,
                    self.language.clone(),
                ),
                {
                    let language = self.language.clone();
                    move |handle, path| {
                        LayoutEditorAction::new(
                            LayoutEditorCommand::ChooseImage(handle, path),
                            language.clone(),
                        )
                    }
                },
            ),
            None,
            self.language.get(),
            &SettingsUiContext {
                controls: &self.controls,
                comparisons: &comparisons,
                custom_variables: &self.add_component_custom_variables,
                fonts: self.fonts.as_ref(),
                images: Some(&self.image_cache),
            },
            SettingsPanelAppearance::capture(&self.appearance),
        );

        self.setting_bindings = settings_panel.bindings;
        self.settings_panel.set_child(settings_panel.panel);
    }

    fn sync_component_list(&self, state: &LayoutEditorState) {
        // The caller rebuilds the view; the returned change flag needs no extra redraw.
        let _ = self.component_list.set_items_and_selected(
            state.components.iter().enumerate().map(|(index, label)| {
                SelectableListItem::new(label.clone())
                    .with_indent(state.indent_levels[index] as usize)
                    .placeholder(state.is_placeholder[index])
            }),
            Some(state.selected_component as usize),
        );
    }

    fn sync_action_buttons(&self, buttons: &ButtonsState) {
        // The enclosing synchronization invalidates all four action states together.
        let _ = self.action_buttons.remove.set(buttons.can_remove);
        let _ = self.action_buttons.duplicate.set(buttons.can_duplicate);
        let _ = self.action_buttons.move_up.set(buttons.can_move_up);
        let _ = self.action_buttons.move_down.set(buttons.can_move_down);
    }

    fn sync_selection_from_editor(&mut self) -> bool {
        let selected_component = self.editor_state().selected_component as usize;
        self.component_list.set_selected(Some(selected_component))
    }

    pub fn sync_editor_from_selection(&mut self) -> bool {
        let Some(selected_component) = self.component_list.selected() else {
            return self.sync_selection_from_editor();
        };

        if self.editor_state().selected_component as usize == selected_component {
            return false;
        }

        self.with_open_editor(|editor| editor.select(selected_component));
        self.shared_layout.mark_editor_selection_changed();
        self.active_settings_tab = SettingsTab::Component;
        // This successful selection change already returns true for the whole view.
        let _ = self
            .settings_tab
            .set_selected(SettingsTab::Component.index());
        let _ = self.sync_selection_from_editor();
        true
    }

    pub fn sync_settings_tab_from_handle(&mut self) -> bool {
        let next_tab = SettingsTab::from_index(self.settings_tab.selected());

        if next_tab == self.active_settings_tab {
            return false;
        }

        self.active_settings_tab = next_tab;
        true
    }

    pub fn sync_settings_from_controls(&mut self) -> SettingsSyncResult {
        let before_signature = self.settings_panel_signature();

        let pending_change = {
            let state = self.editor_state();
            let fields = current_settings_description(&state, self.active_settings_tab);

            let mut pending_change = None;

            for binding in &self.setting_bindings {
                let Some(next_value) = binding.current_value(fields, Some(&mut self.image_cache))
                else {
                    continue;
                };

                if fields.fields[binding.index()].value != next_value {
                    pending_change = Some((binding.index(), next_value));
                    break;
                }
            }

            pending_change
        };

        let Some((index, value)) = pending_change else {
            return SettingsSyncResult::Unchanged;
        };

        self.apply_setting_value(index, value);

        if self.settings_panel_signature() != before_signature {
            SettingsSyncResult::ChangedNeedsRebuild
        } else {
            // Component settings can change the label, indentation, or
            // placeholder state shown in the component list without changing
            // the settings panel schema itself, so keep the list in sync even
            // when the editor can preserve the existing controls.
            if self.active_settings_tab == SettingsTab::Component {
                let state = self.editor_state();
                self.sync_component_list(&state);
            }

            SettingsSyncResult::ChangedNoRebuild
        }
    }

    fn settings_panel_signature(&mut self) -> SettingsPanelSignature {
        let state = self.editor_state();
        settings_panel_signature(current_settings_description(
            &state,
            self.active_settings_tab,
        ))
    }

    fn apply_setting_value(&mut self, index: usize, value: Value) {
        match self.active_settings_tab {
            SettingsTab::Layout => self.with_open_editor(|editor| {
                editor.set_general_settings_value(index, value, &self.image_cache)
            }),
            SettingsTab::Component => {
                self.with_open_editor(|editor| editor.set_component_settings_value(index, value))
            }
        }

        self.shared_layout.mark_editor_modified();
    }
}

fn current_settings_description(
    state: &LayoutEditorState,
    tab: SettingsTab,
) -> &SettingsDescription {
    match tab {
        SettingsTab::Layout => &state.general_settings,
        SettingsTab::Component => &state.component_settings,
    }
}
