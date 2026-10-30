//! Hosts whose editing and mouse buttons use ordinary native event meanings.
//!
//! This empty per-window adapter keeps AppKit interpretation out of other
//! backends. It neither registers native callbacks nor changes raw-key ownership.

use crate::text_input::EditCommand;
use std::ops::ControlFlow;
use winit::{
    application::macos::ApplicationHandlerExtMacOS,
    event::{ElementState, KeyEvent, MouseButton},
    keyboard::ModifiersState,
};

/// Preserve physical button identities, including Control-click for selection.
/// Unlike macOS, this backend needs no state or per-window allocation.
#[derive(Default)]
pub(crate) struct PointerButtons {
    _private: (),
}

impl PointerButtons {
    /// Return the native button unchanged for both transitions and all modifiers.
    pub(crate) fn translate(
        &mut self,
        _state: ElementState,
        button: MouseButton,
        _modifiers: ModifiersState,
    ) -> MouseButton {
        button
    }
}

#[derive(Default)]
pub(crate) struct KeyInterpretation {
    _private: (),
}

impl KeyInterpretation {
    pub(crate) fn preview(&self, _event: &KeyEvent) -> ControlFlow<Option<EditCommand>> {
        ControlFlow::Continue(())
    }

    pub(crate) fn record(&mut self, _selector: &str) {}

    pub(crate) fn begin_key(&mut self, _event: &KeyEvent) -> bool {
        false
    }

    pub(crate) fn pop_command(&mut self) -> Option<EditCommand> {
        None
    }
}

pub(crate) fn native_handler<T: ApplicationHandlerExtMacOS>(
    _handler: &mut T,
) -> Option<&mut dyn ApplicationHandlerExtMacOS> {
    None
}

pub(crate) fn standard_edit_command(_selector: &str) -> Option<EditCommand> {
    None
}

pub(crate) fn text_input_allowed(_modifiers: ModifiersState) -> bool {
    // Preserve existing event-text admission, including Windows/Linux AltGr.
    true
}
