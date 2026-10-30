//! macOS modifiers, pointer gestures, fallback editing keys and native selectors.
//!
//! Callers supply existing modifier state and keep shortcut/selection decisions;
//! other modifiers do not change whether the primary command modifier is active.
//! Native interpretation supplies selectors separately from fallback raw keys;
//! the event bridge owns arbitration so one press is never executed twice.

use crate::{
    platform::input::{DialogKeyAction, popup::Policy},
    text_input::{Boundary, Deletion, EditCommand, Movement, ScrollTarget},
};

#[cfg(target_os = "macos")]
use winit::application::macos::ApplicationHandlerExtMacOS;
use winit::{
    event::{ElementState, KeyEvent},
    keyboard::{Key, ModifiersState, NamedKey},
};

mod interpretation;
mod pointer;

pub(crate) use pointer::PointerButtons;

/// Logical points kept as context between caret pages. This matches the default
/// NSScrollView verticalPageScroll overlap (also measured on macOS 26.3.1).
/// https://developer.apple.com/documentation/appkit/nsscrollview/verticalpagescroll
const CARET_PAGE_OVERLAP: f32 = 10.0;

pub(crate) fn caret_page_distance(viewport_height: f32) -> f32 {
    (viewport_height - CARET_PAGE_OVERLAP).max(0.0)
}

#[cfg(target_os = "macos")]
pub(crate) use interpretation::KeyInterpretation;

/// Only AppKit produces standard key-binding callbacks. Register its bridge
/// through the backend rather than conditioning the shared runner on the OS.
#[cfg(target_os = "macos")]
pub(crate) fn native_handler<T: ApplicationHandlerExtMacOS>(
    handler: &mut T,
) -> Option<&mut dyn ApplicationHandlerExtMacOS> {
    Some(handler)
}

/// Report Command (Meta), independently of Control, Shift and Alt.
pub fn command_modifier_active(modifiers: ModifiersState) -> bool {
    // Winit's Meta modifier represents Command on macOS.
    modifiers.meta_key()
}

pub(crate) fn context_menu_shortcut(key: Key<&str>, modifiers: ModifiersState) -> bool {
    // Honor an explicit Menu key from an external keyboard, but do not import
    // Windows/Linux Shift+F10 or intercept VoiceOver's configurable modifier.
    // VoiceOver owns VO+Shift+M and delivers secondary-click/accessibility input:
    // https://support.apple.com/guide/voiceover/control-your-mac-with-keyboard-commands-vo2681/mac
    matches!(key, Key::Named(NamedKey::ContextMenu)) && modifiers.is_empty()
}

// macOS menus accept Space as well as Return. Editable suggestions keep Space
// for text regardless of this menu convention.
// https://chromium.googlesource.com/chromium/src/+/refs/heads/main/ui/views/controls/menu/menu_controller.cc
pub(crate) const POPUP_POLICY: Policy = Policy {
    space_accepts_menus: true,
    alt_f10_cancels_menus: false,
    // NSView presents its context menu from rightMouseDown:.
    // https://developer.apple.com/documentation/appkit/nsview
    context_menu_mouse_state: ElementState::Pressed,
};

pub(crate) fn context_menu_requested(event: &KeyEvent, modifiers: ModifiersState) -> bool {
    event.state == ElementState::Pressed
        && !event.repeat
        && context_menu_shortcut(event.logical_key.as_ref(), modifiers)
}

pub(crate) fn text_input_allowed(modifiers: ModifiersState) -> bool {
    // Winit's AppKit create_key_event derives text from logical_key, even when
    // Command/Control is held. An unhandled shortcut must not insert that letter.
    // Option/dead-key text remains ordinary input; IME commits use their own path.
    !modifiers.intersects(ModifiersState::CONTROL | ModifiersState::META)
}

// Text editing and dialog cancellation share this native binding. Keep exact
// modifiers so Shift/Option variants and VoiceOver chords retain their meaning.
fn command_cancel(text: &str, modifiers: ModifiersState) -> bool {
    text == "." && modifiers == ModifiersState::META
}

/// Return selects the configured default independently of button focus; Space
/// remains with the focused control. Escape and Command-period cancel a dialog.
/// https://developer.apple.com/library/archive/documentation/Accessibility/Conceptual/AccessibilityMacOSX/OSXAXKeyboardShortcuts.html
pub fn dialog_key_action(
    key: Key<&str>,
    modifiers: ModifiersState,
    _footer_has_focus: bool,
) -> DialogKeyAction {
    if matches!(&key, Key::Character(text) if command_cancel(text, modifiers)) {
        return DialogKeyAction::Cancel;
    }

    match key {
        Key::Named(NamedKey::Enter) if modifiers.is_empty() => DialogKeyAction::Default,
        Key::Named(NamedKey::Escape) if modifiers.is_empty() => DialogKeyAction::Cancel,
        // Modified named activation keys must not fall through to a button.
        // Space remains widget input even with Option: a text field may receive
        // Option-space as ordinary non-breaking-space text from the layout.
        Key::Named(NamedKey::Enter | NamedKey::Escape) if !modifiers.is_empty() => {
            DialogKeyAction::Ignore
        }
        _ => DialogKeyAction::Widget,
    }
}

/// Fallback character bindings for a key not already interpreted by AppKit.
/// Option remains available for ordinary/dead-key text, and Control+Option stays
/// with VoiceOver. Do not guess a US physical key for non-Latin Command layouts.
pub(crate) fn edit_shortcut(key: Key<&str>, modifiers: ModifiersState) -> Option<EditCommand> {
    let Key::Character(text) = key else {
        return None;
    };

    if command_cancel(text, modifiers) {
        return Some(EditCommand::Cancel);
    }

    let primary = modifiers & !ModifiersState::SHIFT;

    if primary == ModifiersState::META {
        return Some(match text.as_bytes() {
            b"z" | b"Z" if modifiers.shift_key() => EditCommand::Redo,
            b"z" | b"Z" => EditCommand::Undo,
            b"v" | b"V" => EditCommand::Paste,
            b"a" | b"A" if !modifiers.shift_key() => EditCommand::SelectAll,
            b"c" | b"C" if !modifiers.shift_key() => EditCommand::Copy,
            b"x" | b"X" if !modifiers.shift_key() => EditCommand::Cut,
            _ => return None,
        });
    }

    if primary != ModifiersState::CONTROL {
        return None;
    }

    let movement = match text.as_bytes() {
        b"a" | b"A" => Movement::ParagraphStart,
        b"e" | b"E" => Movement::ParagraphEnd,
        b"b" | b"B" => Movement::Left,
        b"f" | b"F" => Movement::Right,
        b"p" | b"P" => Movement::UpOrStart,
        b"n" | b"N" => Movement::DownOrEnd,
        _ if modifiers.shift_key() => return None,
        b"d" | b"D" => return Some(EditCommand::Delete(Deletion::Forward)),
        b"h" | b"H" => return Some(EditCommand::Delete(Deletion::Backward)),
        b"k" | b"K" => return Some(EditCommand::Kill(Boundary::ParagraphEnd)),
        b"y" | b"Y" => return Some(EditCommand::Yank),
        b"t" | b"T" => return Some(EditCommand::Transpose),
        b"o" | b"O" => return Some(EditCommand::InsertLineBreak),
        _ => return None,
    };

    Some(EditCommand::Move {
        movement,
        extend: modifiers.shift_key(),
    })
}

/// Fallback navigation keeps Command endpoints distinct from Option words.
/// Home/End/Page keys express scrolling only; applying them to an input must not
/// move its caret. AppKit selectors take precedence when native interpretation ran.
pub(crate) fn named_edit_command(key: NamedKey, modifiers: ModifiersState) -> Option<EditCommand> {
    let primary = modifiers & !ModifiersState::SHIFT;
    const PLAIN: ModifiersState = ModifiersState::empty();

    let movement = match (key, primary) {
        (NamedKey::ArrowLeft, ModifiersState::META) => Movement::LineStart,
        (NamedKey::ArrowRight, ModifiersState::META) => Movement::LineEnd,
        (NamedKey::ArrowUp, ModifiersState::META) => Movement::DocumentStart,
        (NamedKey::ArrowDown, ModifiersState::META) => Movement::DocumentEnd,
        (NamedKey::ArrowLeft, ModifiersState::ALT) => Movement::WordLeft,
        (NamedKey::ArrowRight, ModifiersState::ALT) => Movement::WordRight,
        (NamedKey::ArrowUp, ModifiersState::ALT) => Movement::ParagraphBackward,
        (NamedKey::ArrowDown, ModifiersState::ALT) => Movement::ParagraphForward,
        (NamedKey::ArrowLeft, PLAIN) => Movement::Left,
        (NamedKey::ArrowRight, PLAIN) => Movement::Right,
        (NamedKey::ArrowUp, PLAIN) => Movement::UpOrStart,
        (NamedKey::ArrowDown, PLAIN) => Movement::DownOrEnd,
        (NamedKey::Backspace, ModifiersState::ALT) => {
            return Some(EditCommand::Delete(Deletion::WordBackward));
        }
        (NamedKey::Delete, ModifiersState::ALT) => {
            return Some(EditCommand::Delete(Deletion::WordForward));
        }
        (NamedKey::Backspace, ModifiersState::META) => {
            return Some(EditCommand::Kill(Boundary::LineStart));
        }
        (NamedKey::Backspace, PLAIN) => return Some(EditCommand::Delete(Deletion::Backward)),
        (NamedKey::Delete, PLAIN) => return Some(EditCommand::Delete(Deletion::Forward)),
        (NamedKey::Enter, PLAIN) => return Some(EditCommand::InsertNewline),
        (NamedKey::Tab, PLAIN) => {
            return Some(EditCommand::NextField {
                backwards: modifiers.shift_key(),
            });
        }
        (NamedKey::Escape, PLAIN) => return Some(EditCommand::Cancel),
        (NamedKey::Home, PLAIN) => return Some(EditCommand::Scroll(ScrollTarget::DocumentStart)),
        (NamedKey::End, PLAIN) => return Some(EditCommand::Scroll(ScrollTarget::DocumentEnd)),
        (NamedKey::PageUp, PLAIN) => return Some(EditCommand::Scroll(ScrollTarget::PageUp)),
        (NamedKey::PageDown, PLAIN) => return Some(EditCommand::Scroll(ScrollTarget::PageDown)),
        _ => return None,
    };

    Some(EditCommand::Move {
        movement,
        extend: modifiers.shift_key(),
    })
}

/// Translate AppKit's documented selector vocabulary, including user-rebound keys.
/// Unknown selectors return None; their existence still means native interpretation
/// owned the press, so the bridge must suppress any companion raw editing event.
/// https://developer.apple.com/documentation/appkit/nsstandardkeybindingresponding
pub(crate) fn standard_edit_command(selector: &str) -> Option<EditCommand> {
    let (name, extend) = if let Some(name) = selector.strip_suffix("AndModifySelection:") {
        (name, true)
    } else {
        (selector.strip_suffix(':')?, false)
    };

    let movement = match name {
        "moveLeft" | "moveBackward" => Some(Movement::Left),
        "moveRight" | "moveForward" => Some(Movement::Right),
        "moveWordLeft" | "moveWordBackward" => Some(Movement::WordLeft),
        "moveWordRight" | "moveWordForward" => Some(Movement::WordRight),
        "moveUp" => Some(Movement::UpOrStart),
        "moveDown" => Some(Movement::DownOrEnd),
        "pageUp" => Some(Movement::PageUp),
        "pageDown" => Some(Movement::PageDown),
        "moveToBeginningOfLine" | "moveToLeftEndOfLine" => Some(Movement::LineStart),
        "moveToEndOfLine" | "moveToRightEndOfLine" => Some(Movement::LineEnd),
        "moveToBeginningOfDocument" => Some(Movement::DocumentStart),
        "moveToEndOfDocument" => Some(Movement::DocumentEnd),
        "moveToBeginningOfParagraph" => Some(Movement::ParagraphStart),
        "moveToEndOfParagraph" => Some(Movement::ParagraphEnd),
        "moveParagraphBackward" => Some(Movement::ParagraphBackward),
        "moveParagraphForward" => Some(Movement::ParagraphForward),
        _ => None,
    };

    if let Some(movement) = movement {
        return Some(EditCommand::Move { movement, extend });
    }

    if extend {
        return None;
    }

    Some(match name {
        "deleteBackward" => EditCommand::Delete(Deletion::Backward),
        "deleteForward" => EditCommand::Delete(Deletion::Forward),
        "deleteWordBackward" => EditCommand::Delete(Deletion::WordBackward),
        "deleteWordForward" => EditCommand::Delete(Deletion::WordForward),
        "deleteToBeginningOfLine" => EditCommand::Kill(Boundary::LineStart),
        "deleteToEndOfLine" => EditCommand::Kill(Boundary::LineEnd),
        "deleteToBeginningOfParagraph" => EditCommand::Kill(Boundary::ParagraphStart),
        "deleteToEndOfParagraph" => EditCommand::Kill(Boundary::ParagraphEnd),
        "yank" => EditCommand::Yank,
        "transpose" => EditCommand::Transpose,
        "selectAll" => EditCommand::SelectAll,
        "copy" => EditCommand::Copy,
        "cut" => EditCommand::Cut,
        "paste" => EditCommand::Paste,
        "undo" => EditCommand::Undo,
        "redo" => EditCommand::Redo,
        "insertNewline" => EditCommand::InsertNewline,
        "insertNewlineIgnoringFieldEditor" | "insertLineBreak" | "insertParagraphSeparator" => {
            EditCommand::InsertLineBreak
        }
        "insertTab" => EditCommand::NextField { backwards: false },
        "insertBacktab" => EditCommand::NextField { backwards: true },
        "cancelOperation" => EditCommand::Cancel,
        "scrollToBeginningOfDocument" => EditCommand::Scroll(ScrollTarget::DocumentStart),
        "scrollToEndOfDocument" => EditCommand::Scroll(ScrollTarget::DocumentEnd),
        "scrollPageUp" => EditCommand::Scroll(ScrollTarget::PageUp),
        "scrollPageDown" => EditCommand::Scroll(ScrollTarget::PageDown),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    //! Pure macOS editing policy and shared model behavior on every host.
    //!
    //! No AppKit, native key delivery, clipboard or window is involved. Fixtures
    //! explicitly share kill buffers so cross-field behavior has no ambient state.

    use crate::{
        platform::input::macos::{
            edit_shortcut, named_edit_command, standard_edit_command, text_input_allowed,
        },
        text_input::{
            Boundary, Deletion, EditCommand, KillBuffer, Movement, ScrollTarget, TextInput,
            TextInputController, TextInputField, controller_without_clipboard, test_layout,
        },
    };

    use std::slice;
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    #[track_caller]
    fn selector(
        control: &mut TextInputController,
        field: &mut TextInputField<()>,
        name: &str,
    ) -> bool {
        let command =
            standard_edit_command(name).expect("the fixture uses a supported AppKit selector");
        let layouts = [test_layout(&mut field.input)];
        control.apply_edit_command(slice::from_mut(field), &layouts, command)
    }

    #[test]
    fn command_option_and_control_shortcuts_have_distinct_roles() {
        for (key, modifiers, command) in [
            ("z", ModifiersState::META, EditCommand::Undo),
            (
                "Z",
                ModifiersState::META | ModifiersState::SHIFT,
                EditCommand::Redo,
            ),
            ("y", ModifiersState::CONTROL, EditCommand::Yank),
            (
                "k",
                ModifiersState::CONTROL,
                EditCommand::Kill(Boundary::ParagraphEnd),
            ),
            ("t", ModifiersState::CONTROL, EditCommand::Transpose),
            (
                "h",
                ModifiersState::CONTROL,
                EditCommand::Delete(Deletion::Backward),
            ),
            (
                "d",
                ModifiersState::CONTROL,
                EditCommand::Delete(Deletion::Forward),
            ),
            ("o", ModifiersState::CONTROL, EditCommand::InsertLineBreak),
            (".", ModifiersState::META, EditCommand::Cancel),
        ] {
            assert_eq!(edit_shortcut(Key::Character(key), modifiers), Some(command));
        }

        for (key, modifiers) in [
            ("y", ModifiersState::META),
            ("z", ModifiersState::CONTROL),
            ("e", ModifiersState::ALT),
            ("c", ModifiersState::CONTROL | ModifiersState::ALT),
            ("c", ModifiersState::META | ModifiersState::ALT),
            ("с", ModifiersState::META),
        ] {
            assert_eq!(edit_shortcut(Key::Character(key), modifiers), None);
        }
    }

    #[test]
    fn fallback_text_keeps_option_input_without_typing_unhandled_shortcuts() {
        for modifiers in [
            ModifiersState::empty(),
            ModifiersState::SHIFT,
            ModifiersState::ALT,
            ModifiersState::ALT | ModifiersState::SHIFT,
        ] {
            assert!(text_input_allowed(modifiers));

            for shortcut in [
                ModifiersState::CONTROL,
                ModifiersState::META,
                ModifiersState::CONTROL | ModifiersState::META,
            ] {
                assert!(!text_input_allowed(modifiers | shortcut));
            }
        }
    }

    #[test]
    fn option_words_command_endpoints_and_shift_selection_reach_the_real_model() {
        for (key, modifiers, target) in [
            (NamedKey::ArrowLeft, ModifiersState::ALT, 6),
            (NamedKey::ArrowLeft, ModifiersState::META, 0),
            (NamedKey::ArrowRight, ModifiersState::META, 10),
            (NamedKey::ArrowUp, ModifiersState::META, 0),
            (NamedKey::ArrowDown, ModifiersState::META, 17),
            (NamedKey::ArrowUp, ModifiersState::ALT, 0),
            (NamedKey::ArrowDown, ModifiersState::ALT, 10),
        ] {
            for extend in [false, true] {
                let mut field = TextInputField::new((), "alpha beta\nsecond".into(), true);
                field.input.set_caret(8, false);
                let layouts = [test_layout(&mut field.input)];
                let flags = modifiers
                    | if extend {
                        ModifiersState::SHIFT
                    } else {
                        ModifiersState::empty()
                    };
                let command = named_edit_command(key, flags).unwrap();
                assert!(controller_without_clipboard().apply_edit_command(
                    slice::from_mut(&mut field),
                    &layouts,
                    command
                ));
                assert_eq!(field.input.display_caret(), Some(target));
                assert_eq!(field.input.anchor(), if extend { 8 } else { target });
            }
        }

        assert_eq!(
            named_edit_command(NamedKey::ArrowLeft, ModifiersState::CONTROL),
            None
        );

        assert_eq!(
            named_edit_command(
                NamedKey::ArrowLeft,
                ModifiersState::CONTROL | ModifiersState::ALT
            ),
            None
        );
    }

    #[test]
    fn selector_aliases_share_selection_extension_without_allocating_commands() {
        for (name, movement) in [
            ("moveLeft", Movement::Left),
            ("moveBackward", Movement::Left),
            ("moveRight", Movement::Right),
            ("moveForward", Movement::Right),
            ("moveWordLeft", Movement::WordLeft),
            ("moveWordBackward", Movement::WordLeft),
            ("moveWordRight", Movement::WordRight),
            ("moveWordForward", Movement::WordRight),
            ("moveUp", Movement::UpOrStart),
            ("moveDown", Movement::DownOrEnd),
            ("pageUp", Movement::PageUp),
            ("pageDown", Movement::PageDown),
            ("moveToBeginningOfLine", Movement::LineStart),
            ("moveToLeftEndOfLine", Movement::LineStart),
            ("moveToEndOfLine", Movement::LineEnd),
            ("moveToRightEndOfLine", Movement::LineEnd),
            ("moveToBeginningOfDocument", Movement::DocumentStart),
            ("moveToEndOfDocument", Movement::DocumentEnd),
            ("moveToBeginningOfParagraph", Movement::ParagraphStart),
            ("moveToEndOfParagraph", Movement::ParagraphEnd),
            ("moveParagraphBackward", Movement::ParagraphBackward),
            ("moveParagraphForward", Movement::ParagraphForward),
        ] {
            for (suffix, extend) in [(":", false), ("AndModifySelection:", true)] {
                assert_eq!(
                    standard_edit_command(&format!("{name}{suffix}")),
                    Some(EditCommand::Move { movement, extend })
                );
            }
        }

        for name in [
            "",
            "moveLeft",
            "MoveLeft:",
            "insertText:",
            "noop:",
            "yankAndModifySelection:",
            "deleteBackwardByDecomposingPreviousCharacter:",
        ] {
            assert_eq!(standard_edit_command(name), None);
        }
    }

    #[test]
    fn native_scroll_intentions_leave_unicode_selection_and_caret_untouched() {
        let mut field = TextInputField::new((), "é🔒中".into(), false);
        field.input.set_selection(2, 6);
        let mut control = controller_without_clipboard();

        for (key, name, target) in [
            (
                NamedKey::Home,
                "scrollToBeginningOfDocument:",
                ScrollTarget::DocumentStart,
            ),
            (
                NamedKey::End,
                "scrollToEndOfDocument:",
                ScrollTarget::DocumentEnd,
            ),
            (NamedKey::PageUp, "scrollPageUp:", ScrollTarget::PageUp),
            (
                NamedKey::PageDown,
                "scrollPageDown:",
                ScrollTarget::PageDown,
            ),
        ] {
            assert_eq!(
                named_edit_command(key, ModifiersState::empty()),
                Some(EditCommand::Scroll(target))
            );

            assert!(!selector(&mut control, &mut field, name));
            assert_eq!(field.input.selected_text().as_deref(), Some("🔒"));
            assert_eq!(field.input.display_caret(), Some(6));
        }
    }

    #[test]
    fn injected_kill_buffer_crosses_controllers_and_preserves_unicode_undo() {
        let buffer = KillBuffer::default();
        let mut source = TextInputField::new((), "prefix é中\nnext".into(), true);
        source.input.set_caret("prefix ".len(), false);
        let mut from = controller_without_clipboard();
        from.set_kill_buffer(buffer.clone());
        assert!(selector(&mut from, &mut source, "deleteToEndOfParagraph:"));
        assert_eq!(source.input.text(), "prefix \nnext");
        assert!(source.input.undo());
        assert_eq!(source.input.text(), "prefix é中\nnext");
        assert_eq!(source.input.display_caret(), Some("prefix ".len()));

        let mut destination = TextInputField::new((), "replace me".into(), false);
        destination.input.select_all();
        let mut to = controller_without_clipboard();
        to.set_kill_buffer(buffer);
        assert!(selector(&mut to, &mut destination, "yank:"));
        assert_eq!(destination.input.text(), "é中");
        assert!(destination.input.undo());

        assert_eq!(
            destination.input.selected_text().as_deref(),
            Some("replace me")
        );

        assert!(!selector(
            &mut controller_without_clipboard(),
            &mut destination,
            "yank:"
        ));
        assert_eq!(destination.input.text(), "replace me");
    }

    #[test]
    fn kill_respects_selection_composition_and_secret_export_boundaries() {
        let buffer = KillBuffer::default();
        let mut input = TextInput::new("safe".into(), false);
        assert!(input.kill_to(0, &buffer));

        for revealed in [false, true] {
            input.set_text_and_reset_history("secret é中".into());
            input.set_secret(true);
            input.set_secret_visible(revealed);
            input.set_selection(input.text().len(), 0);
            assert!(input.kill_to(usize::MAX, &buffer));
            assert_eq!(input.text(), "");
            assert!(input.undo());
            assert_eq!(input.anchor(), "secret é中".len());
            assert_eq!(input.display_caret(), Some(0));
            let mut destination = TextInput::new(String::new(), false);
            assert!(buffer.yank_into(&mut destination));
            assert_eq!(destination.text(), "safe");
        }

        input.set_secret(false);
        input.set_preedit("한".into(), Some((0, 0)));
        assert!(!input.kill_to(usize::MAX, &buffer));
        assert!(!buffer.yank_into(&mut input));
        assert!(input.has_active_preedit());
        assert_eq!(input.text(), "secret é中");
    }

    #[test]
    fn paragraph_end_kill_can_remove_lf_and_yank_normalizes_for_one_line() {
        let mut field = TextInputField::new((), "first\nsecond".into(), true);
        field.input.set_caret("first".len(), false);
        let mut control = controller_without_clipboard();
        let buffer = KillBuffer::default();
        control.set_kill_buffer(buffer.clone());
        assert!(selector(
            &mut control,
            &mut field,
            "deleteToEndOfParagraph:"
        ));
        assert_eq!(field.input.text(), "firstsecond");
        assert!(field.input.undo());
        field.input.select_all();
        assert!(field.input.kill_to(0, &buffer));
        let mut destination = TextInput::new(String::new(), false);
        assert!(buffer.yank_into(&mut destination));
        assert_eq!(destination.text(), "first second");
    }

    #[test]
    fn transpose_swaps_whole_graphemes_and_is_one_undo_operation() {
        let original = "Ae\u{301}👩‍👧中Z";
        let mut field = TextInputField::new((), original.into(), false);
        field.input.set_caret("Ae\u{301}".len(), false);
        assert!(selector(
            &mut controller_without_clipboard(),
            &mut field,
            "transpose:"
        ));
        assert_eq!(field.input.text(), "A👩‍👧e\u{301}中Z");
        assert_eq!(field.input.display_caret(), Some("A👩‍👧e\u{301}".len()));
        assert!(field.input.undo());
        assert_eq!(field.input.text(), original);
        assert_eq!(field.input.display_caret(), Some("Ae\u{301}".len()));
        assert!(field.input.redo());

        field.input.set_text_and_reset_history("é中\nx".into());
        field.input.set_caret("é中".len(), false);
        assert!(field.input.transpose());
        assert_eq!(field.input.text(), "中é\nx");
        field.input.set_caret("中é\n".len(), false);
        assert!(!field.input.transpose());
        field.input.set_caret(0, false);
        assert!(!field.input.transpose());
        field.input.select_all();
        assert!(!field.input.transpose());
        field.input.set_selection(0, 0);
        field.input.set_preedit("한".into(), Some((0, 0)));
        assert!(!field.input.transpose());
        assert!(field.input.has_active_preedit());
    }

    #[test]
    fn single_line_vertical_movement_and_ignoring_field_editor_keep_focus() {
        let mut control = controller_without_clipboard();
        let mut field = TextInputField::new((), "é中".into(), false);
        field.input.set_caret("é".len(), false);
        assert!(selector(&mut control, &mut field, "moveUp:"));
        assert_eq!(field.input.display_caret(), Some(0));
        assert!(selector(&mut control, &mut field, "moveDown:"));
        assert_eq!(field.input.display_caret(), Some("é中".len()));
        assert!(!selector(
            &mut control,
            &mut field,
            "insertNewlineIgnoringFieldEditor:"
        ));
        assert_eq!(control.focused_field(), Some(0));
        field.input.set_preedit("한".into(), Some((0, 0)));
        assert!(!selector(&mut control, &mut field, "deleteWordBackward:"));
        assert!(selector(&mut control, &mut field, "cancelOperation:"));
        assert_eq!(control.focused_field(), Some(0));
        assert!(!field.input.has_active_preedit());
    }

    #[test]
    fn masked_paragraph_actions_do_not_disclose_hidden_line_breaks() {
        let mut control = controller_without_clipboard();
        let mut field = TextInputField::new((), "first\nhidden".into(), true);
        field.input.set_secret(true);
        field.input.set_caret("first\nhi".len(), false);
        assert!(selector(
            &mut control,
            &mut field,
            "moveToBeginningOfParagraph:"
        ));
        assert_eq!(field.input.display_caret(), Some(0));
        assert!(selector(&mut control, &mut field, "moveToEndOfParagraph:"));
        assert_eq!(field.input.display_caret(), Some(field.input.text().len()));
        field.input.set_caret("fi".len(), false);
        assert!(selector(
            &mut control,
            &mut field,
            "deleteToEndOfParagraph:"
        ));
        assert_eq!(field.input.text(), "fi");
        assert!(!selector(&mut control, &mut field, "yank:"));
    }

    #[test]
    fn a_selected_kill_needs_no_shaped_layout_and_undo_restores_direction() {
        let mut control = controller_without_clipboard();
        let mut field = TextInputField::new((), "é🔒中".into(), false);
        field.input.set_selection(6, 2);
        assert!(control.apply_edit_command(
            slice::from_mut(&mut field),
            &[],
            EditCommand::Kill(Boundary::LineStart)
        ));
        assert_eq!(field.input.text(), "é中");
        assert!(field.input.undo());
        assert_eq!(field.input.anchor(), 6);
        assert_eq!(field.input.display_caret(), Some(2));
    }
}
