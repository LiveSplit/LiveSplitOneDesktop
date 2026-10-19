//! Owns existing layout-editor action dispatch and non-action update/error routing.
//! Core mutation details, synchronization and popup implementation remain with their
//! existing helpers. UI-thread callers preserve selection/tab precedence over setting
//! extraction; close actions report the same explicit apply/discard commands to the app.

use livesplit_gui::widgets::WidgetUpdate;

use super::{LayoutEditorAction, LayoutEditorCommand, LayoutEditorWindow, SettingsSyncResult};
use crate::{window_commands::LayoutEditorWindowCommand, windows::MessageDialogKind};

impl LayoutEditorWindow {
    pub(super) fn apply_non_action_update(
        &mut self,
        update: WidgetUpdate<LayoutEditorWindowCommand>,
        sync_settings: bool,
    ) -> WidgetUpdate<LayoutEditorWindowCommand> {
        let selection_changed = self.sync_editor_from_selection();
        let tab_changed = self.sync_settings_tab_from_handle();

        if selection_changed || tab_changed {
            self.rebuild_root();
            return self.with_pending_dialog_message(WidgetUpdate {
                needs_redraw: true,
                message: update.message,
            });
        }

        let settings_sync = if sync_settings {
            self.sync_settings_from_controls()
        } else {
            SettingsSyncResult::Unchanged
        };

        if settings_sync.needs_rebuild() {
            self.rebuild_root();
        }

        self.with_pending_dialog_message(WidgetUpdate {
            needs_redraw: update.needs_redraw || settings_sync.changed(),
            message: update.message,
        })
    }

    fn take_pending_dialog_request(&self) -> Option<(String, String)> {
        self.setting_bindings
            .iter()
            .find_map(|binding| binding.take_dialog_error(self.language.get()))
    }

    fn with_pending_dialog_message(
        &self,
        update: WidgetUpdate<LayoutEditorWindowCommand>,
    ) -> WidgetUpdate<LayoutEditorWindowCommand> {
        let message = self
            .take_pending_dialog_request()
            .map(
                |(title, description)| LayoutEditorWindowCommand::OpenMessageDialog {
                    title,
                    description,
                    kind: MessageDialogKind::Error,
                },
            )
            .or(update.message);
        WidgetUpdate {
            needs_redraw: update.needs_redraw,
            message,
        }
    }

    pub(super) fn handle_action(
        &mut self,
        action: LayoutEditorAction,
    ) -> WidgetUpdate<LayoutEditorWindowCommand> {
        match action.command {
            LayoutEditorCommand::OpenAddComponentMenu => WidgetUpdate::none(),
            LayoutEditorCommand::MoveComponentTo(index) => {
                self.with_open_editor(|editor| editor.move_component(index));
                self.shared_layout.mark_editor_modified();
                self.rebuild_root();
                WidgetUpdate::redraw()
            }
            LayoutEditorCommand::RemoveComponent => {
                if !self.with_open_editor(|editor| editor.can_remove_component()) {
                    return WidgetUpdate::none();
                }
                self.with_open_editor(|editor| editor.remove_component());
                self.shared_layout.mark_editor_modified();
                self.rebuild_root();
                WidgetUpdate::redraw()
            }
            LayoutEditorCommand::DuplicateComponent => {
                self.with_open_editor(|editor| editor.duplicate_component());
                self.shared_layout.mark_editor_modified();
                self.rebuild_root();
                WidgetUpdate::redraw()
            }
            LayoutEditorCommand::MoveComponentUp => {
                if !self.with_open_editor(|editor| editor.can_move_component_up()) {
                    return WidgetUpdate::none();
                }
                self.with_open_editor(|editor| editor.move_component_up());
                self.shared_layout.mark_editor_modified();
                self.rebuild_root();
                WidgetUpdate::redraw()
            }
            LayoutEditorCommand::MoveComponentDown => {
                if !self.with_open_editor(|editor| editor.can_move_component_down()) {
                    return WidgetUpdate::none();
                }
                self.with_open_editor(|editor| editor.move_component_down());
                self.shared_layout.mark_editor_modified();
                self.rebuild_root();
                WidgetUpdate::redraw()
            }
            LayoutEditorCommand::ApplySettingsControls => {
                let settings_sync = self.sync_settings_from_controls();
                if settings_sync.needs_rebuild() {
                    self.rebuild_root();
                }
                self.with_pending_dialog_message(WidgetUpdate::redraw_if(settings_sync.changed()))
            }
            LayoutEditorCommand::ConfirmClose => {
                WidgetUpdate::redraw_with(LayoutEditorWindowCommand::Close { apply: true })
            }
            LayoutEditorCommand::CancelClose => {
                WidgetUpdate::redraw_with(LayoutEditorWindowCommand::Close { apply: false })
            }
        }
    }
}
