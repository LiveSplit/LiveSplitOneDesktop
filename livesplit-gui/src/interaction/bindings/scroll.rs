//! Default reading keys for scrollable content. A focused widget gets the
//! original event first and can claim it for editing, activation or traversal.

use crate::interaction::{
    events::{ElementState, Key, KeyEvent, ModifiersState, NamedKey},
    scroll::Target,
};

/// Shift reverses Space paging. All other modified navigation belongs to the
/// platform or to the focused control, including selection extension.
pub(crate) fn target(key: &KeyEvent, modifiers: ModifiersState) -> Option<Target> {
    if key.state != ElementState::Pressed {
        return None;
    }
    match (key.logical_key.as_ref(), modifiers) {
        (Key::Character(" "), ModifiersState::SHIFT) => Some(Target::PageUp),
        (_, modifiers) if !modifiers.is_empty() => None,
        (Key::Character(" ") | Key::Named(NamedKey::PageDown), _) => Some(Target::PageDown),
        (Key::Named(NamedKey::PageUp), _) => Some(Target::PageUp),
        (Key::Named(NamedKey::ArrowUp), _) => Some(Target::LineUp),
        (Key::Named(NamedKey::ArrowDown), _) => Some(Target::LineDown),
        (Key::Named(NamedKey::ArrowLeft), _) => Some(Target::LineLeft),
        (Key::Named(NamedKey::ArrowRight), _) => Some(Target::LineRight),
        _ => None,
    }
}
