//! The GUI's input vocabulary, shared by widgets, applications and windowing
//! backends.
//!
//! This module owns the types content receives for keys, pointer buttons,
//! scrolling and input-method composition, and the names it uses for key codes
//! and pointer cursors. It deliberately does not own input policy (shortcut
//! matching, wheel scaling, dialog keys), which belongs to the binding and scroll
//! policies in `interaction` and `text::editing`, nor translation from native events, which belongs to
//! each windowing backend. A backend converts every event before dispatch, so
//! nothing outside it depends on how the platform or winit represents input.
//!
//! The key-code and cursor types come from the standalone `keyboard-types` and
//! `cursor-icon` crates, which winit also builds on and re-exports, so the
//! winit backend passes them through unchanged. The event types mirror the
//! shape and names of winit's, which keeps the winit translation a field-by-
//! field copy, but omit what nothing in the GUI reads, such as native scan
//! codes, and add what native backends can supply, such as the scroll source
//! and wheel rotation independent of the user's content scroll distance.

mod ime;
mod keyboard;
mod pointer;

pub use cursor_icon::CursorIcon;
pub use ime::{Ime, ImeCursorArea, ImeHint, ImeSurrounding};
pub use keyboard::{Key, KeyEvent, ModifiersState, PhysicalKey};
// The aliases keep the names winit and our code have always used: `Code` and
// `Location` alone would be ambiguous next to the GUI's other modules.
pub use keyboard_types::{Code as KeyCode, Location as KeyLocation, NamedKey};
pub use pointer::{MouseButton, MouseScrollDelta, ScrollSource, TouchPhase};

/// A request to revisit a destination in the receiving window's history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Navigation {
    Back,
    Forward,
}

/// Availability for the active view's native menu and other navigation controls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NavigationAvailability {
    pub back: bool,
    pub forward: bool,
}

impl NavigationAvailability {
    pub fn allows(self, direction: Navigation) -> bool {
        match direction {
            Navigation::Back => self.back,
            Navigation::Forward => self.forward,
        }
    }
}

/// Whether a key or button went down or up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ElementState {
    Pressed,
    Released,
}
