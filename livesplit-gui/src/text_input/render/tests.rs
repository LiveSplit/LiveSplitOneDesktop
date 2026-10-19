//! CPU raster coverage for secret-input geometry and Unicode editing contracts.
//!
//! Owns windowless fixtures, not production shaping/painting policy. Each fixture
//! supplies local fonts/style; no native windows, clipboard or global preferences
//! participate in selection, hit-testing and IME assertions.

use super::*;

#[test]
fn secret_selection_and_caret_are_centered_like_the_circles() {
    for (height, scale) in [28, 36, 50].into_iter().flat_map(|height| {
        [1.0, 1.5, 2.0]
            .into_iter()
            .map(move |scale| (height, scale))
    }) {
        let mut surface = skia_safe::surfaces::raster_n32_premul((
            (300.0 * scale) as i32,
            (height as f32 * scale) as i32,
        ))
        .unwrap();
        surface.canvas().scale((scale, scale));
        let mut input = TextInput::new("password".into(), false);
        input.set_secret(true);
        input.select_all();
        let mut style =
            crate::theme::Appearance::Dark.text_input_style(crate::theme::FONT_SIZE_CONTROL);
        style.colors.fill = Color::TRANSPARENT;
        style.colors.focused_border = Color::TRANSPARENT;
        style.colors.selection = Color::RED;
        style.colors.text = Color::WHITE;
        let layout = draw_text_input(
            surface.canvas(),
            &FontContext::new(skia_safe::FontMgr::new()),
            &mut input,
            &style,
            TextInputProps {
                label: "",
                placeholder: "",
                inline_preview: None,
                trailing_text: "",
                spin_buttons: None,
                suggestion_button: false,
                trailing_button_width: 0.0,
                outer_rect: Rect::from_xywh(0.0, 0.0, 300.0, height as f32),
                focused: true,
                caret_visible: true,
            },
        );
        let pixels = surface.peek_pixels().unwrap();
        let rows: Vec<_> = pixels
            .bytes()
            .unwrap()
            .chunks_exact(pixels.row_bytes())
            .enumerate()
            .filter_map(|(y, row)| {
                row.as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[1] == 0 && pixel[3] != 0 && (pixel[0] != 0 || pixel[2] != 0))
                    .then_some(y)
            })
            .collect();
        let selection_center = (rows[0] + rows[rows.len() - 1] + 1) as f32 * 0.5;
        eprintln!(
            "secret selection: height={height}, scale={scale}, rows={:?}..{:?}, center={selection_center}",
            rows.first(),
            rows.last()
        );
        assert!((selection_center - height as f32 * scale * 0.5).abs() <= 1.0);
        // The IME anchor uses the exact same geometry as the painted caret,
        // even while selection suppresses the caret's visible pixels.
        let caret = layout.ime_cursor_area().unwrap();
        assert!((caret.position.y + caret.size.1 * 0.5 - height as f32 * 0.5).abs() <= 0.5);
    }
}

#[test]
fn secret_circles_are_vertically_centered_in_the_textbox() {
    // Read painted pixels rather than line metrics: a font's ascender and
    // descender can center its line box while the circle still looks low.
    for (height, scale) in [28, 36, 50].into_iter().flat_map(|height| {
        [1.0, 1.5, 2.0]
            .into_iter()
            .map(move |scale| (height, scale))
    }) {
        let mut surface = skia_safe::surfaces::raster_n32_premul((
            (300.0 * scale) as i32,
            (height as f32 * scale) as i32,
        ))
        .unwrap();
        surface.canvas().scale((scale, scale));
        let mut input = TextInput::new("password".into(), false);
        input.set_secret(true);
        let mut style =
            crate::theme::Appearance::Dark.text_input_style(crate::theme::FONT_SIZE_CONTROL);
        style.colors.fill = Color::TRANSPARENT;
        style.colors.border = Color::TRANSPARENT;
        style.colors.text = Color::WHITE;
        draw_text_input(
            surface.canvas(),
            &FontContext::new(skia_safe::FontMgr::new()),
            &mut input,
            &style,
            TextInputProps {
                label: "",
                placeholder: "",
                inline_preview: None,
                trailing_text: "",
                spin_buttons: None,
                suggestion_button: false,
                trailing_button_width: 0.0,
                outer_rect: Rect::from_xywh(0.0, 0.0, 300.0, height as f32),
                focused: false,
                caret_visible: false,
            },
        );
        let pixels = surface.peek_pixels().unwrap();
        let bytes = pixels.bytes().unwrap();
        let rows: Vec<_> = bytes
            .chunks_exact(pixels.row_bytes())
            .enumerate()
            .filter_map(|(y, row)| {
                row.as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[3] != 0)
                    .then_some(y)
            })
            .collect();
        let painted_center = (rows[0] + rows[rows.len() - 1] + 1) as f32 * 0.5;
        eprintln!(
            "secret mask: textbox height={height}, scale={scale}, painted rows={:?}..{:?}, center={painted_center}",
            rows.first(),
            rows.last()
        );
        assert!((painted_center - height as f32 * scale * 0.5).abs() <= 1.0);
    }
}

#[test]
fn secret_inputs_render_identically_without_breaking_unicode_hit_testing_or_undo() {
    fn render(text: &str) -> (Vec<u8>, TextInput, TextInputLayout) {
        let mut surface = skia_safe::surfaces::raster_n32_premul((300, 50)).unwrap();
        let mut input = TextInput::new(text.to_owned(), false);
        input.set_secret(true);
        let layout = draw_text_input(
            surface.canvas(),
            &FontContext::new(skia_safe::FontMgr::new()),
            &mut input,
            &crate::theme::Appearance::Dark.text_input_style(crate::theme::FONT_SIZE_TEXT_BOX),
            TextInputProps {
                label: "",
                placeholder: "",
                inline_preview: Some("must stay hidden"),
                trailing_text: "",
                spin_buttons: None,
                suggestion_button: false,
                trailing_button_width: 0.0,
                outer_rect: Rect::from_xywh(0.0, 0.0, 300.0, 50.0),
                focused: false,
                caret_visible: false,
            },
        );
        let pixels = surface.peek_pixels().unwrap().bytes().unwrap().to_vec();
        (pixels, input, layout)
    }
    // Each value occupies five UTF-16 units, despite differing byte and
    // character counts. Even IME/caret hit tests must return real UTF-8
    // boundaries in the editable value, not offsets into the bullets.
    let (plain, _, _) = render("abcde");
    let (unicode, mut input, layout) = render("é中🔒a");
    assert_eq!(plain, unicode);
    for x in 0..300 {
        let hit = layout.hit_test(&input, Point::new(x as f32, 20.0));
        assert!(input.text().is_char_boundary(hit.text_index));
    }
    input.set_selection(0, input.text().len());
    input.replace_selection("replacement");
    assert!(input.undo());
    assert_eq!(input.text(), "é中🔒a");
    assert!(input.is_secret());
}
