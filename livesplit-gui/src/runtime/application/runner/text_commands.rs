//! Focused editing delivery from native interpretation to ordinary/popup content.
//!
//! The input backend owns selector translation and companion-key arbitration.
//! This boundary uses existing modal and popup targeting, releases each content
//! borrow before applying effects, and never retains a field or native window.
//! Native window identity prevents a removed editor's commands reaching its replacement.

use crate::{
    WindowId, WindowKey,
    interaction::events::KeyEvent,
    platform::{
        backend::EventLoop, desktop::application::editing, input::KeyInterpretation,
        windowing::NativeWindowOps,
    },
    runtime::application::{
        Application, GuiResult, PopupState, PopupUpdate, Runner, content_dispatch,
    },
    text::editor::{EditCommand, editing::Action},
    widgets::Event,
};

#[derive(Clone, Copy)]
enum Target {
    Window(WindowKey),
    Popup(WindowId),
}

impl<A: Application> Runner<A> {
    /// AppKit named a standard editing action for the key it is interpreting.
    /// Do not execute during the native callback: the companion press carries
    /// repeat state, and the backend publishes any changed modifiers before it.
    #[cfg_attr(
        win32_backend,
        expect(dead_code, reason = "only macOS has key bindings")
    )]
    pub(crate) fn record_key_binding(&mut self, window_id: WindowId, action: &str) {
        if let Some(input) = self.key_interpretation(window_id) {
            input.record(action);
        }
    }

    /// Walk only the focused branch. Tokens clone weak metadata, not field text;
    /// unchanged frames allocate nothing and never query the native pasteboard.
    /// Deliver the values one window's native text editor committed, as input
    /// through ordinary content dispatch, then route the commands that came
    /// with them (focus traversal, suggestion navigation). An edit for a field
    /// that lost its lease meanwhile, or for a window behind a modal dialog,
    /// is dropped. Returns whether anything was delivered.
    pub(crate) fn drain_native_text(&mut self, key: WindowKey) -> bool {
        if crate::runtime::application::WindowState::RETAINED_TEXT_STORE
            && let Some(popup) = self.hosted_popup(key)
        {
            return self.drain_popup_native_text(popup.id());
        }
        let mut delivered = false;
        while let Some((id, edit)) = self
            .windows
            .get(&key)
            .and_then(|window| Some((window.id(), window.next_native_edit()?)))
        {
            if self.blocked_dialog_target(key).is_some()
                || !edit.target.admits_focus(
                    self.app
                        .content(key)
                        .and_then(|content| content.editing())
                        .as_ref()
                        .map(|context| &context.target),
                )
            {
                continue;
            }

            if edit.composing {
                self.dismiss_popups_for_owner_composition(id);
            }

            // A value is projected through the content, which reports whether
            // it changed anything visible. Composition text is the native
            // view's own, and a composition starting or ending changes the
            // widget's placeholder and preview, so both always repaint.
            let projected = edit.has_field_update()
                && content_dispatch::dispatch_window_event(
                    &mut self.app,
                    key,
                    Event::NativeText(&edit),
                );
            if (projected || edit.value.is_none() || edit.composition_changed)
                && let Some(window) = self.windows.get_mut(&key)
            {
                // A text service can consume the arrow key before the field
                // sees it. Restart the retained caret on delivery of its edit,
                // just as a key handled by the field would.
                if edit.target.uses_field_caret() {
                    window.reset_caret_blink();
                }
                window.request_redraw();
            }

            if let Some(command) = edit.command {
                self.dispatch_native_text_command(key, id, command.edit, command.repeat);
            }
            delivered = true;
        }

        delivered
    }

    /// Deliver committed native edits from a popup's own text editor to its
    /// content, then route accompanying commands through the popup's ordinary
    /// edit target. Mirrors `drain_native_text` for windows.
    pub(crate) fn drain_popup_native_text(&mut self, popup_id: WindowId) -> bool {
        let mut delivered = false;
        while let Some(edit) = self
            .host_for_popup(popup_id)
            .and_then(|key| self.windows.get(&key)?.next_native_edit())
            .or_else(|| {
                self.popups
                    .iter()
                    .find(|popup| popup.id() == popup_id)?
                    .window_state
                    .next_native_edit()
            })
        {
            let Some(popup) = self.popups.iter_mut().find(|popup| popup.id() == popup_id) else {
                break;
            };
            if !edit.target.admits_focus(
                popup
                    .popup
                    .editing()
                    .as_ref()
                    .map(|context| &context.target),
            ) {
                continue;
            }

            if edit.composing {
                self.dismiss_popups_for_owner_composition(popup_id);
            }
            let Some(popup) = self.popups.iter_mut().find(|popup| popup.id() == popup_id) else {
                break;
            };

            // As for windows: composition changes always repaint.
            if edit.value.is_none() || edit.composition_changed {
                popup.window_state.request_redraw();
            }
            if edit.has_field_update() {
                let mut update = popup.popup.native_text(&edit);
                // Changing only the document selection can leave the popup's
                // value untouched. Its ordinary input path also restarts the
                // caret when asked to repaint the field.
                update.redraw_popup |= edit.target.uses_field_caret();
                self.finish_popup_input_update(popup_id, update);
            }

            if let Some(command) = edit.command
                && let Some(target) = self.input_target(popup_id)
            {
                self.dispatch_edit(popup_id, target, command.edit, command.repeat);
            }
            delivered = true;
        }

        delivered
    }

    /// Apply the owner-composition dismissal policy to the popups whose owner
    /// is `owner`, as a root input method preedit would.
    fn dismiss_popups_for_owner_composition(&mut self, owner: WindowId) {
        let children = self
            .popups
            .iter()
            .filter(|popup| popup.popup.owner_window_id() == owner)
            .map(PopupState::id)
            .collect::<Vec<_>>();
        for child in children {
            let update = self
                .popups
                .iter_mut()
                .find(|popup| popup.id() == child)
                .map_or_else(PopupUpdate::none, |popup| {
                    popup.popup.handle_owner_composition()
                });
            self.apply_popup_update(child, update);
        }
    }

    /// Commit every native editor's composition and deliver the resulting
    /// edits. Application workflows that act on field values outside window
    /// events (menu commands, quit, close requests) run only after this, so
    /// marked text is never lost or applied after them.
    pub(crate) fn commit_native_text(&mut self) {
        if !crate::platform::controls::text_editor::SUPPORTED
            && !crate::runtime::application::WindowState::RETAINED_TEXT_STORE
        {
            return;
        }

        for window in self.windows.values() {
            window.finish_native_composition();
        }
        for popup in self.popups.iter() {
            popup.window_state.finish_native_composition();
        }
        self.deliver_native_input();
    }

    fn dispatch_native_text_command(
        &mut self,
        key: WindowKey,
        id: WindowId,
        command: EditCommand,
        repeat: bool,
    ) {
        let Some(mut target) = self.input_target(id) else {
            return;
        };
        if let Target::Popup(popup_id) = target
            && let Some(handoff) = self
                .popups
                .iter()
                .find(|popup| popup.id() == popup_id)
                .and_then(|popup| popup.popup.return_edit_to_owner(command, repeat))
        {
            // The native editor has no winit companion key. Deliver the
            // selected row before routing the command back to its owner.
            let mut update = PopupUpdate::close_with_owner_redraw();
            update.result = handoff.result;
            self.apply_popup_update(popup_id, update);
            target = Target::Window(key);
        }

        self.dispatch_edit(id, target, command, repeat);
        self.sync_ime_allowed_for(key);
    }

    /// Commit the composition of the native text editor of one window or
    /// popup, if any. The committed text arrives as an ordinary edit.
    pub(crate) fn finish_native_composition(&self, window_id: WindowId) {
        if let Some(key) = self
            .windows
            .key_for_native(window_id)
            .or_else(|| self.host_for_popup(window_id))
            && let Some(window) = self.windows.get(&key)
        {
            window.finish_native_composition();
        } else if let Some(popup) = self.popups.iter().find(|popup| popup.id() == window_id) {
            popup.window_state.finish_native_composition();
        }
    }

    /// Assistive technology can move focus or edit text without a pointer
    /// press. Publish the old document before the action changes its lease.
    pub(crate) fn finish_accessibility_composition(
        &mut self,
        id: WindowId,
        action: accesskit::Action,
    ) {
        use accesskit::Action;
        if crate::runtime::application::WindowState::RETAINED_TEXT_STORE
            && matches!(
                action,
                Action::Focus
                    | Action::Blur
                    | Action::Click
                    | Action::SetValue
                    | Action::SetTextSelection
                    | Action::ReplaceSelectedText
            )
        {
            self.finish_native_composition(id);
            self.deliver_native_input();
        }
    }

    pub(crate) fn focused_editing(&self) -> Option<editing::Publication> {
        let source = self.focused_window?;
        // The editing query already follows focus. Checking IME admission first
        // would skip color swatches and other controls that offer clipboard
        // actions without accepting typed text.
        let target = self.input_target(source)?;

        let (target, mut editor) = match target {
            Target::Window(key) => {
                let window = self.windows.get(&key)?;
                // The active native field editor validates and performs the
                // application's Edit menu itself while it holds the responder.
                if window.text_editor.active() {
                    return None;
                }
                (window.id(), self.app.content(key)?.editing()?)
            }
            Target::Popup(id) => (
                id,
                self.popups
                    .iter()
                    .find(|popup| popup.id() == id)?
                    .popup
                    .editing()?,
            ),
        };
        // The menu compares only focus and capabilities.
        editor.native = None;

        Some(editing::Publication {
            source,
            target,
            editor,
        })
    }

    /// A native selection is permission to recheck, not to retarget whatever
    /// field happens to be focused after asynchronous wake delivery.
    pub(crate) fn deliver_edit_request(&mut self, request: editing::Request) {
        let Some(current) = self.focused_editing() else {
            return;
        };

        if !current.admits(&request) {
            return;
        }

        // Focus notifications can still be queued behind the proxy wake. Check
        // native focus once per selected action, never once per frame, so a
        // newly active file chooser/window cannot leave the old editor active.
        let source_has_focus = if let Some(key) = self.windows.key_for_native(request.source) {
            self.windows
                .get(&key)
                .is_some_and(|window| window.window.native().has_focus())
        } else {
            self.popups
                .iter()
                .find(|popup| popup.id() == request.source)
                .is_some_and(|popup| popup.window_state.window.native().has_focus())
        };

        if !source_has_focus {
            return;
        }

        let target = self
            .windows
            .key_for_native(request.target)
            .map(Target::Window)
            .or_else(|| {
                self.popups
                    .iter()
                    .any(|popup| popup.id() == request.target)
                    .then_some(Target::Popup(request.target))
            });

        if let Some(target) = target {
            self.dispatch_edit(request.target, target, request.action.command(), false);
        }
    }

    pub(crate) fn key_interpretation(&mut self, id: WindowId) -> Option<&mut KeyInterpretation> {
        if let Some(key) = self.windows.key_for_native(id) {
            return self
                .windows
                .get_mut(&key)
                .map(|window| &mut window.key_interpretation);
        }

        self.popups
            .iter_mut()
            .find(|popup| popup.id() == id)
            .map(|popup| &mut popup.window_state.key_interpretation)
    }

    pub(crate) fn dispatch_interpreted_key(
        &mut self,
        event_loop: &EventLoop,
        source: WindowId,
        event: &KeyEvent,
    ) -> GuiResult<bool> {
        if !self
            .key_interpretation(source)
            .is_some_and(|input| input.begin_key(event))
        {
            return Ok(false);
        }

        // Capture the actual editor once for the whole interpreted press. A
        // selector sequence may close a popup; its remaining selectors must not
        // suddenly edit the owner's field. Non-editable popups keep their raw
        // navigation, including when an owner still has native IME enabled.
        let target = self.edit_target(source);
        // Some controls accept clipboard commands without accepting typed text.
        // Capture their focus lease once so later selectors from a remapped
        // key cannot paste into a replacement control after an earlier edit.
        let clipboard = target
            .is_none()
            .then(|| self.focused_editing())
            .flatten()
            .filter(|publication| publication.source == source);
        let mut claimed = target.is_some();

        while let Some(command) = self
            .key_interpretation(source)
            .and_then(KeyInterpretation::pop_command)
        {
            if let Some(target) = target {
                self.dispatch_edit(source, target, command, event.repeat);
                self.sync_windows(event_loop)?;
            } else if let Some(publication) = &clipboard
                && let Some(action) = clipboard_action(command)
                && let Some(request) = publication.request(source, action)
            {
                self.deliver_edit_request(request);
                self.sync_windows(event_loop)?;
                claimed = true;
            }
        }

        self.apply_global_redraw_requests();
        // Unsupported selectors and commands with no visible effect still own
        // the press. Copy must never fall back to typing the shortcut's letter.
        Ok(claimed)
    }

    fn edit_target(&self, source: WindowId) -> Option<Target> {
        self.input_target(source).filter(|target| match target {
            Target::Window(key) => content_dispatch::ime_allowed(&self.app, *key),
            Target::Popup(id) => self
                .popups
                .iter()
                .find(|popup| popup.id() == *id)
                .is_some_and(|popup| {
                    popup.popup.ime_allowed() || popup.popup.retains_owner_focus()
                }),
        })
    }

    // Identity/modality selection is shared by native key interpretation and
    // Edit-menu snapshots; their separate content queries own text admission.
    fn input_target(&self, source: WindowId) -> Option<Target> {
        let target = self.topmost_input_popup_descendant(source).or_else(|| {
            self.popups
                .iter()
                .any(|popup| popup.id() == source)
                .then_some(source)
        });

        if let Some(target) = target {
            return Some(Target::Popup(target));
        }

        let key = self.windows.key_for_native(source)?;
        self.blocked_dialog_target(key)
            .is_none()
            .then_some(Target::Window(key))
    }

    fn dispatch_edit(
        &mut self,
        source: WindowId,
        target: Target,
        command: EditCommand,
        repeat: bool,
    ) {
        if let Target::Popup(target) = target {
            if let Some(popup) = self.popups.iter_mut().find(|popup| popup.id() == target) {
                let update = popup
                    .popup
                    .handle_edit_command(command, repeat, &self.kill_buffer);
                self.finish_popup_input_update(target, update);
            }

            return;
        }

        let Target::Window(key) = target else {
            return;
        };

        if !self.windows.is_current(key, source) {
            return;
        }

        if let Some(window) = self.blocked_dialog_target(key) {
            window.focus_window();
            return;
        }

        if content_dispatch::dispatch_window_event(
            &mut self.app,
            key,
            Event::Edit {
                command,
                repeat,
                kill_buffer: &self.kill_buffer,
                viewport: None,
            },
        ) {
            if let Some(window) = self.windows.get_mut(&key) {
                window.reset_caret_blink();
            }

            self.sync_ime_allowed_for(key);
            self.request_window_redraw(key);
        }

        self.sync_cursor_icon_for(key);
    }
}

/// A button can accept a remapped paste selector while retaining its ordinary
/// keyboard semantics for Return, Tab and arrows.
fn clipboard_action(command: EditCommand) -> Option<Action> {
    match command {
        EditCommand::Copy => Some(Action::Copy),
        EditCommand::Paste => Some(Action::Paste),
        _ => None,
    }
}
