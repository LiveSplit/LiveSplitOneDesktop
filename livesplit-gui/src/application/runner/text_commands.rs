//! Focused editing delivery from native interpretation to ordinary/popup content.
//!
//! The input backend owns selector translation and companion-key arbitration.
//! This boundary uses existing modal and popup targeting, releases each content
//! borrow before applying effects, and never retains a field or native window.
//! Native window identity prevents a removed editor's commands reaching its replacement.

use crate::{
    application::{Application, GuiResult, Runner, WindowKey, content_dispatch},
    platform::input::KeyInterpretation,
    text_input::EditCommand,
    widgets::Event,
};

use winit::{
    application::macos::ApplicationHandlerExtMacOS, event::KeyEvent, event_loop::ActiveEventLoop,
    window::WindowId,
};

#[derive(Clone, Copy)]
enum Target {
    Window(WindowKey),
    Popup(WindowId),
}

impl<A: Application + 'static> ApplicationHandlerExtMacOS for Runner<A> {
    fn standard_key_binding(
        &mut self,
        _event_loop: &dyn ActiveEventLoop,
        window_id: WindowId,
        action: &str,
    ) {
        // Do not execute during the native callback. The companion press carries
        // repeat state, and winit publishes any changed modifiers before it.
        if let Some(input) = self.key_interpretation(window_id) {
            input.record(action);
        }
    }
}

impl<A: Application> Runner<A> {
    fn key_interpretation(&mut self, id: WindowId) -> Option<&mut KeyInterpretation> {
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
        event_loop: &dyn ActiveEventLoop,
        source: WindowId,
        event: &KeyEvent,
        synthetic: bool,
    ) -> GuiResult<bool> {
        if !self
            .key_interpretation(source)
            .is_some_and(|input| input.begin_key(event, synthetic))
        {
            return Ok(false);
        }

        // Capture the actual editor once for the whole interpreted press. A
        // selector sequence may close a popup; its remaining selectors must not
        // suddenly edit the owner's field. Non-editable popups keep their raw
        // navigation, including when an owner still has native IME enabled.
        let target = self.edit_target(source);

        while let Some(command) = self
            .key_interpretation(source)
            .and_then(KeyInterpretation::pop_command)
        {
            if let Some(target) = target {
                self.dispatch_edit(source, target, command, event.repeat);
                self.sync_windows(event_loop)?;
            }
        }

        self.apply_global_redraw_requests();
        // Unsupported selectors and commands with no visible effect still own
        // the press. Copy must never fall back to typing the shortcut's letter.
        Ok(target.is_some())
    }

    fn edit_target(&self, source: WindowId) -> Option<Target> {
        let target = self.topmost_focusable_popup_descendant(source).or_else(|| {
            self.popups
                .iter()
                .any(|popup| popup.id() == source)
                .then_some(source)
        });

        if let Some(target) = target {
            return self
                .popups
                .iter()
                .find(|popup| popup.id() == target)
                .filter(|popup| popup.popup.ime_allowed())
                .map(|_| Target::Popup(target));
        }

        let key = self.windows.key_for_native(source)?;
        (self.blocked_dialog_target(key).is_none() && content_dispatch::ime_allowed(&self.app, key))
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
                let update = popup.popup.handle_edit_command(command, repeat);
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
            Event::Edit { command, repeat },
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
