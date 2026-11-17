//! Owns existing layout-editor action dispatch and non-action update/error routing.
//! Core mutation details, synchronization and popup implementation remain with their
//! own helpers. UI-thread callers preserve selection/tab precedence over setting
//! extraction; close actions report the same explicit apply/discard commands to the app.

#[cfg(test)]
use crate::windows::settings_table::{ImageSelectButtonHandle, SettingBinding};
use crate::{
    window_commands::LayoutEditorWindowCommand,
    windows::{
        layout_editor_window::{
            LayoutEditorAction, LayoutEditorCommand, LayoutEditorWindow, SettingsSyncResult,
        },
        settings_table::{ImageRow, image_row, select_image},
    },
};
use livesplit_gui::{diagnostics, widgets::Update};

impl LayoutEditorWindow {
    pub fn apply_non_action_update(
        &mut self,
        update: Update<LayoutEditorWindowCommand>,
        sync_settings: bool,
    ) -> Update<LayoutEditorWindowCommand> {
        let selection_changed = self.sync_editor_from_selection();
        let tab_changed = self.sync_settings_tab_from_handle();

        if selection_changed || tab_changed {
            self.rebuild_root();

            return Update {
                needs_redraw: true,
                message: update.message,
                scroll_request: update.scroll_request,
            };
        }

        let settings_sync = if sync_settings {
            self.sync_settings_from_controls()
        } else {
            SettingsSyncResult::Unchanged
        };

        if settings_sync.needs_rebuild() {
            self.rebuild_root();
        }

        Update {
            needs_redraw: update.needs_redraw || settings_sync.changed(),
            message: update.message,
            scroll_request: update.scroll_request,
        }
    }

    /// Select an image file's bytes in `row` of the settings shown now; see
    /// [`select_image`].
    pub fn select_image(&self, row: ImageRow, bytes: Vec<u8>) -> Option<bool> {
        select_image(&self.setting_bindings, row, bytes)
    }

    /// The handle of the first image row the settings show now.
    #[cfg(test)]
    pub fn shown_image(&self) -> Option<ImageSelectButtonHandle> {
        self.setting_bindings
            .iter()
            .find_map(SettingBinding::image)
            .cloned()
    }

    /// Press the first image row's button, as the application then receives
    /// the request.
    #[cfg(test)]
    pub fn request_shown_image(&mut self) -> Option<ImageRow> {
        let button = self.shown_image()?;
        let update = self.handle_action(LayoutEditorAction::new(
            LayoutEditorCommand::ChooseImage(button),
            self.language.clone(),
        ));

        match update.message? {
            LayoutEditorWindowCommand::ChooseImage(row) => Some(row),
            LayoutEditorWindowCommand::Close { .. } => None,
        }
    }

    /// Apply the settings rows' values, as after an image was selected in
    /// one. Returns whether that changed anything.
    pub fn apply_settings_controls(&mut self) -> bool {
        let settings_sync = self.sync_settings_from_controls();

        if settings_sync.needs_rebuild() {
            self.rebuild_root();
        }

        settings_sync.changed()
    }

    pub fn handle_action(
        &mut self,
        action: LayoutEditorAction,
    ) -> Update<LayoutEditorWindowCommand> {
        match action.command {
            // Keep selection/tab synchronization ahead of value extraction;
            // the request survives any rebuild and wins this event's message
            // slot. The row is named while the rows that showed the button
            // still exist.
            LayoutEditorCommand::ChooseImage(handle) => {
                let Some(row) = image_row(&self.setting_bindings, &handle) else {
                    diagnostics::report(format_args!(
                        "Ignored an image request from a settings row that no longer exists"
                    ));
                    return Update::none();
                };

                self.apply_non_action_update(
                    Update::with_message(LayoutEditorWindowCommand::ChooseImage(row)),
                    false,
                )
            }
            LayoutEditorCommand::OpenAddComponentMenu => Update::none(),
            LayoutEditorCommand::MoveComponentTo(index) => {
                self.with_open_editor(|editor| editor.move_component(index));
                self.shared_layout.mark_editor_modified();
                self.rebuild_root();
                Update::redraw()
            }
            LayoutEditorCommand::RemoveComponent => {
                if !self.with_open_editor(|editor| editor.can_remove_component()) {
                    return Update::none();
                }

                self.with_open_editor(|editor| editor.remove_component());
                self.shared_layout.mark_editor_modified();
                self.rebuild_root();
                Update::redraw()
            }
            LayoutEditorCommand::DuplicateComponent => {
                self.with_open_editor(|editor| editor.duplicate_component());
                self.shared_layout.mark_editor_modified();
                self.rebuild_root();
                Update::redraw()
            }
            LayoutEditorCommand::MoveComponentUp => {
                if !self.with_open_editor(|editor| editor.can_move_component_up()) {
                    return Update::none();
                }

                self.with_open_editor(|editor| editor.move_component_up());
                self.shared_layout.mark_editor_modified();
                self.rebuild_root();
                Update::redraw()
            }
            LayoutEditorCommand::MoveComponentDown => {
                if !self.with_open_editor(|editor| editor.can_move_component_down()) {
                    return Update::none();
                }

                self.with_open_editor(|editor| editor.move_component_down());
                self.shared_layout.mark_editor_modified();
                self.rebuild_root();
                Update::redraw()
            }
            LayoutEditorCommand::ApplySettingsControls => {
                Update::redraw_if(self.apply_settings_controls())
            }
            LayoutEditorCommand::ConfirmClose => {
                Update::redraw_with(LayoutEditorWindowCommand::Close { apply: true })
            }
            LayoutEditorCommand::CancelClose => {
                Update::redraw_with(LayoutEditorWindowCommand::Close { apply: false })
            }
        }
    }
}
