//! Pure color-picker input styling with captured and live appearance inputs.
//!
//! Style tests construct no controller or native service. The Windows publication
//! case uses the pinned clipboard constructor's empty wrapper, without opening or
//! querying a native clipboard/window. Other platforms omit that construction.
//! Caller-authored request colors remain snapshots; only the text-input defaults
//! identified by the helper may follow the supplied resolved appearance.

use super::inputs::color_picker_text_input_style;
use crate::theme::Appearance;
use skia_safe::Color;

#[test]
fn input_styles_preserve_request_colors_and_use_only_explicit_live_defaults() {
    let mut captured = Appearance::Dark.color_picker_style();
    // Tagged request colors distinguish retained caller styling from rebuilding
    // the complete input or picker style out of the live appearance.
    const CAPTURED_FILL: Color = Color::from_rgb(17, 31, 47);
    const CAPTURED_TEXT: Color = Color::from_rgb(53, 71, 89);
    const CAPTURED_INVALID: Color = Color::from_rgb(97, 113, 131);
    captured.colors.input_fill = CAPTURED_FILL;
    captured.colors.input_text = CAPTURED_TEXT;
    captured.colors.invalid_input_text = CAPTURED_INVALID;
    for appearance in [Appearance::Dark, Appearance::Light, Appearance::Dark] {
        let live = appearance.text_input_style(crate::theme::FONT_SIZE_BODY);
        for invalid in [false, true] {
            let input = color_picker_text_input_style(&captured, invalid, appearance);
            assert_eq!(input.invalid, invalid);
            assert_eq!(input.colors.fill, CAPTURED_FILL);
            assert_eq!(input.colors.text, CAPTURED_TEXT);
            assert_eq!(input.colors.invalid_text, CAPTURED_INVALID);
            assert_eq!(input.colors.invalid_border, CAPTURED_INVALID);
            assert_eq!(
                input.colors.focused_border,
                captured.colors.input_focus_border
            );
            assert_eq!(input.colors.label, captured.colors.muted_text);
            assert_eq!(input.colors.selection, live.colors.selection);
            assert_eq!(
                input.colors.unfocused_selection,
                live.colors.unfocused_selection
            );
            assert_eq!(
                input.colors.preedit_background,
                live.colors.preedit_background
            );
        }
    }
}

// On Windows the pinned arboard constructor creates an empty wrapper. Linux and
// macOS require a native clipboard service, which this ordinary fixture must avoid.
#[cfg(target_os = "windows")]
#[test]
fn context_menu_publication_uses_the_picker_queue_and_preserves_selection_only_on_success() {
    use super::*;
    use crate::popup_runtime::commands::{PopupCommand, PopupCommandQueue, PopupOpen};
    use crate::widgets::ColorPickerHandle;

    let queue = PopupCommandQueue::new();
    let independent = PopupCommandQueue::new();
    let mut picker = ColorPickerPopup::new(
        ColorPickerPopupRequest {
            handle: ColorPickerHandle::new(ColorValue::new(0.25, 0.5, 0.75, 1.0)),
            style: Appearance::Dark.color_picker_style(),
            logical_position: Point::new(2.0, 3.0),
            screen_position: PhysicalPosition::new(20, 30),
            logical_width: 160.0,
            native_owner: None,
        },
        queue.producer(),
    );
    let source = picker.context_menu_source_id.clone();
    let owner = WindowId::from_raw(49);
    let request = || TextInputContextMenuPopupRequest {
        initial_selection: crate::widgets::PopupMenuInitialSelection::None,
        action_sink: TextInputContextMenuActionSink::new(),
        state: TextInputContextMenuState::default(),
        logical_position: Point::new(4.0, 5.0),
        screen_position: PhysicalPosition::new(40, 50),
        logical_width: TEXT_INPUT_CONTEXT_MENU_WIDTH,
        native_owner: None,
    };
    let update = picker.publish_context_menu(owner, request());
    assert!(update.redraw_popup);
    assert!(
        !update.redraw_owner && !update.should_close() && update.close != PopupClose::Hierarchy
    );
    assert!(picker.preserve_selection_on_next_blur);
    assert!(matches!(&queue.drain()[..], [PopupCommand::Open {
        popup: PopupOpen::Prepared(menu)
    }] if menu.source_matches(&source) && menu.owner_window_id() == owner));
    assert!(independent.drain().is_empty());
    picker.preserve_selection_on_next_blur = false;
    drop(queue);
    let update = picker.publish_context_menu(owner, request());
    assert!(
        !update.redraw_popup
            && !update.redraw_owner
            && !update.should_close()
            && update.close != PopupClose::Hierarchy
    );
    assert!(!picker.preserve_selection_on_next_blur);
    assert!(independent.drain().is_empty());
}
