//! Retained form integration through CPU painting and controller input.
//!
//! No native window or clipboard query is performed. Fixtures supply fonts,
//! appearance and geometry; popup publication and native focus remain outside.

use crate::{
    ClickSettings,
    graphics::{surfaces, text::FontMgr},
    interaction::events::{ElementState, Ime, MouseButton},
    popup::content::color_picker::inputs::*,
    text::editor::TextInputContextMenuAction,
};
use std::{io, time::Duration};

const ORIGINAL: ColorValue = ColorValue::new(0.25, 0.5, 0.75, 0.4);
const REPLACEMENT: ColorValue = ColorValue::new(1.0, 0.5, 0.0, 0.8);

#[track_caller]
fn draw(inputs: &mut ColorPickerInputs, caret_visible: bool) -> io::Result<Point> {
    let appearance = Appearance::Dark;
    let style = appearance.color_picker_style();
    let geometry = ColorPickerGeometry::new(&style, style.popup_width, inputs.mode());
    let height = geometry.popup_height() as f32;
    let mut surface =
        surfaces::raster_n32_premul((style.popup_width.ceil() as i32, height.ceil() as i32))
            .ok_or_else(|| io::Error::other("color form fixture allocation failed"))?;

    inputs.draw(
        surface.canvas(),
        &FontContext::new(FontMgr::new()),
        &geometry,
        Size::new(style.popup_width, height),
        appearance,
        caret_visible,
    );

    Ok(geometry.input_rect(0, style.popup_width, height).center())
}

#[test]
fn channel_multiple_clicks_use_the_supplied_limits() -> io::Result<()> {
    let repeated = ClickSettings::within_radius(Duration::from_secs(60), 6.0).unwrap();
    let mut inputs = ColorPickerInputs::new(ColorPickerMode::Hex, ORIGINAL, Default::default());
    let point = draw(&mut inputs, true)?;
    inputs.handle_cursor_moved(point);

    for settings in [ClickSettings::SINGLE, ClickSettings::SINGLE, repeated] {
        inputs.handle_mouse_input(ElementState::Pressed, MouseButton::Left, settings);
        inputs.handle_mouse_input(ElementState::Released, MouseButton::Left, settings);
        assert_eq!(
            inputs.fields.fields()[0].input.has_selection(),
            settings == repeated
        );
        assert_eq!(inputs.controller.focused_field(), Some(0));
    }

    Ok(())
}

#[test]
fn retained_form_preserves_focused_drafts_and_ime_and_resets_focus_when_mode_changes()
-> io::Result<()> {
    for mode in [
        ColorPickerMode::Hex,
        ColorPickerMode::Rgb,
        ColorPickerMode::Hsv,
    ] {
        let mut inputs = ColorPickerInputs::new(mode, ORIGINAL, Default::default());
        assert!(matches!(
            inputs.edited_color(PickedColor::new(ORIGINAL)),
            ColorInputEdit::Unfocused
        ));
        let point = draw(&mut inputs, true)?;
        assert!(inputs.contains(point));
        inputs.handle_cursor_moved(point);

        inputs.handle_mouse_input(
            ElementState::Pressed,
            MouseButton::Left,
            ClickSettings::SINGLE,
        );

        inputs.handle_mouse_input(
            ElementState::Released,
            MouseButton::Left,
            ClickSettings::SINGLE,
        );

        inputs.apply_context_menu_action(TextInputContextMenuAction::SelectAll);
        assert!(inputs.handle_ime(Ime::Commit("invalid.中".to_owned())));
        inputs.fields.fields_mut()[0]
            .input
            .set_selection(0, "invalid".len());
        assert!(inputs.handle_ime(Ime::Preedit("あ".to_owned(), Some((0, 0)))));
        assert!(matches!(
            inputs.edited_color(PickedColor::new(ORIGINAL)),
            ColorInputEdit::Invalid
        ));
        inputs.synchronize(PickedColor::new(REPLACEMENT), true);
        draw(&mut inputs, true)?;
        let anchor = inputs
            .ime_cursor_area()
            .expect("the focused field has an IME anchor");
        draw(&mut inputs, false)?;
        let after = inputs
            .ime_cursor_area()
            .expect("the focused field keeps its IME anchor");
        assert_eq!(after.position, anchor.position);
        assert_eq!(after.size, anchor.size);
        assert_eq!(after.hint, anchor.hint);
        assert!(inputs.ime_allowed());
        let field = &inputs.fields.fields()[0];
        assert_eq!(field.input.text(), "invalid.中");
        assert_eq!(field.input.selection_range(), 0.."invalid".len());

        assert_eq!(
            field
                .input
                .preedit()
                .expect("composition remains active")
                .text,
            "あ"
        );

        assert!(field.data.invalid());

        // A new committed draft proposes a color; the form has no publication handle.
        inputs.handle_ime(Ime::Preedit(String::new(), None));
        inputs.apply_context_menu_action(TextInputContextMenuAction::SelectAll);

        let valid = match mode {
            ColorPickerMode::Hex => "#abc",
            ColorPickerMode::Rgb => "255",
            ColorPickerMode::Hsv => "360",
        };

        inputs.handle_ime(Ime::Commit(valid.to_owned()));
        let ColorInputEdit::Color(proposal) = inputs.edited_color(PickedColor::new(REPLACEMENT))
        else {
            panic!("a valid focused draft proposes a color");
        };

        assert_eq!(proposal.color().a, REPLACEMENT.a);
        assert!(!inputs.fields.fields()[0].data.invalid());
        inputs.apply_context_menu_action(TextInputContextMenuAction::SelectAll);
        inputs.blur(true);
        assert!(!inputs.ime_allowed());
        assert!(inputs.fields.fields()[0].input.has_selection());
        inputs.next_mode(proposal);
        assert_eq!(inputs.mode(), mode.next());
        assert!(!inputs.ime_allowed());
        assert!(inputs.ime_cursor_area().is_none());
        assert!(!inputs.contains(point));
        let next_point = draw(&mut inputs, true)?;
        assert!(inputs.contains(next_point));
        assert_eq!(inputs.fields.fields().len(), mode.next().input_count());
    }

    Ok(())
}
