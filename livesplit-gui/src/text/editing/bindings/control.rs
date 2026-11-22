//! Field and document editing bindings for platforms using Control as the command modifier.

use crate::{
    interaction::{
        bindings::control::command_modifier_active,
        events::{ElementState, Key, KeyEvent, ModifiersState, NamedKey},
    },
    text::{
        editing::bindings::{command_for_key, common as editing},
        editor::{EditCommand, Movement, ScrollTarget},
    },
};

/// Read-only documents share the fields' bindings, except that plain Page keys
/// scroll the document rather than move a caret; with Shift they extend the
/// selection by a page, as in a field. Chromium likewise moves a caret by page
/// only in editable content.
pub(crate) fn document_command_for_key(
    event: &KeyEvent,
    modifiers: ModifiersState,
) -> Option<EditCommand> {
    if event.state == ElementState::Pressed {
        match event.logical_key.as_ref() {
            Key::Named(NamedKey::Home | NamedKey::End) if modifiers.control_key() => {
                return Some(EditCommand::Move {
                    movement: if event.logical_key == Key::Named(NamedKey::Home) {
                        Movement::DocumentStart
                    } else {
                        Movement::DocumentEnd
                    },
                    extend: modifiers.shift_key(),
                });
            }
            Key::Named(NamedKey::PageUp | NamedKey::PageDown) => {
                let backwards = event.logical_key == Key::Named(NamedKey::PageUp);
                return Some(if modifiers.shift_key() {
                    EditCommand::Move {
                        movement: if backwards {
                            Movement::PageUp
                        } else {
                            Movement::PageDown
                        },
                        extend: true,
                    }
                } else {
                    EditCommand::Scroll(if backwards {
                        ScrollTarget::PageUp
                    } else {
                        ScrollTarget::PageDown
                    })
                });
            }
            _ => {}
        }
    }

    command_for_key(event, modifiers)
}

/// The share of the visible height a page moves, so that some of the last
/// page stays visible: Chromium's `kMinFractionToStepWhenPaging`
/// (`cc/input/scroll_utils.h`), which Windows and Linux use without the
/// fixed overlap limit macOS adds.
const PAGE_STEP_FRACTION: f32 = 0.875;

/// The distance caret movement by page covers (PageUp/PageDown in a field,
/// Shift+Page in a document), as Chromium's `ScrollUtils::CalculatePageStep`
/// computes it for `MoveCommands::VerticalScrollDistance`.
pub(crate) fn caret_page_distance(viewport_height: f32) -> f32 {
    viewport_height.max(0.0) * PAGE_STEP_FRACTION
}

pub(crate) fn edit_shortcut(key: Key<&str>, modifiers: ModifiersState) -> Option<EditCommand> {
    editing::shortcut(key, modifiers, command_modifier_active(modifiers))
}
