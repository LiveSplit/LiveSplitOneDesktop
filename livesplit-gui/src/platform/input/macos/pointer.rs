//! macOS Control-click interpretation for one native window's mouse stream.
//!
//! The runtime supplies the current modifiers and dispatches the resulting
//! button through the ordinary secondary-click path. This state owns neither
//! focus nor popups. Keep it alive through focus loss: opening a context menu
//! can move focus before AppKit delivers mouse-up to the original view.

use winit::{
    event::{ElementState, MouseButton},
    keyboard::ModifiersState,
};

/// Retain the primary button's meaning for one press/release pair. AppKit sends
/// mouse-up to the view that received mouse-down, even after a focus handoff.
/// Other physical buttons are independent and never alter this pairing.
/// https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/EventOverview/EventArchitecture/EventArchitecture.html
#[derive(Default)]
pub(crate) struct PointerButtons {
    primary: Option<MouseButton>,
}

impl PointerButtons {
    /// Control-left-click is a secondary click on macOS. Choose at press time
    /// and retain that choice until release: changing Control mid-click must
    /// neither turn a menu click into a primary release nor end a primary drag
    /// with an unmatched secondary release. A fresh press replaces a lost pair.
    /// https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/MenuList/Articles/DisplayContextMenu.html
    pub(crate) fn translate(
        &mut self,
        state: ElementState,
        button: MouseButton,
        modifiers: ModifiersState,
    ) -> MouseButton {
        if button != MouseButton::Left {
            return button;
        }

        match state {
            ElementState::Pressed => {
                let button = if modifiers.control_key() {
                    MouseButton::Right
                } else {
                    MouseButton::Left
                };
                self.primary = Some(button);
                button
            }
            ElementState::Released => self.primary.take().unwrap_or(MouseButton::Left),
        }
    }
}
