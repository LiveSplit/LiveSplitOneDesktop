//! Owns existing layout-editor action dispatch and non-action update/error routing.
//! Core mutation details, synchronization and popup implementation remain with their
//! own helpers. UI-thread callers preserve selection/tab precedence over setting
//! extraction; close actions report the same explicit apply/discard commands to the app.

use crate::{
    localization,
    window_commands::LayoutEditorWindowCommand,
    windows::{
        MessageDialogKind,
        layout_editor_window::{
            LayoutEditorAction, LayoutEditorCommand, LayoutEditorWindow, SettingsSyncResult,
        },
    },
};
use livesplit_gui::widgets::Update;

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

    pub fn handle_action(
        &mut self,
        action: LayoutEditorAction,
    ) -> Update<LayoutEditorWindowCommand> {
        match action.command {
            LayoutEditorCommand::ImageError(description) => {
                // Keep selection/tab synchronization ahead of value extraction.
                // The owned error survives any rebuild and wins this event's
                // message slot, as the chooser error did before.
                self.apply_non_action_update(
                    Update::redraw_with(LayoutEditorWindowCommand::OpenMessageDialog {
                        title: localization::resolve(
                            localization::Label::FailedToOpenImageTitle,
                            self.language.get(),
                        )
                        .to_owned(),
                        description,
                        kind: MessageDialogKind::Error,
                    }),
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
                let settings_sync = self.sync_settings_from_controls();

                if settings_sync.needs_rebuild() {
                    self.rebuild_root();
                }

                Update::redraw_if(settings_sync.changed())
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
