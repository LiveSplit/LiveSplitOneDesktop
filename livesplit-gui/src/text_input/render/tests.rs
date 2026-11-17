//! CPU raster coverage for secret-input geometry and Unicode editing contracts.
//!
//! Owns windowless fixtures, not production shaping/painting policy. Each fixture
//! supplies local fonts/style; no native windows, clipboard or global preferences
//! participate in selection, hit-testing and IME assertions.

use crate::{
    graphics::{surfaces, text::FontMgr},
    text_input::{SelectionAppearance, render::*},
    theme::{Appearance, FONT_SIZE_CONTROL, FONT_SIZE_TEXT_BOX},
};

#[track_caller]
fn selection_pixels(
    input: &mut TextInput,
    style: &TextInputStyle,
    props: TextInputProps<'_>,
) -> Vec<u8> {
    let fonts = FontContext::new(FontMgr::new());
    let mut surface = surfaces::raster_n32_premul((300, 50)).unwrap();
    surface.canvas().clear(Color::TRANSPARENT);
    draw_text_input(surface.canvas(), &fonts, input, style, props);
    surface.peek_pixels().unwrap().bytes().unwrap().to_vec()
}

/// Draw a focused multiline field holding `text` with `selection` selected
/// in the top-left `width` by 80 pixels of a canvas twice as wide, and assert
/// that no selection highlight (drawn in pure red) lands right of the field's
/// text area, which ends before its right padding. The caret is hidden;
/// glyphs that overflow are drawn in the text color.
#[track_caller]
fn assert_selection_stays_in_the_field(text: &str, selection: std::ops::Range<usize>, width: f32) {
    let mut input = TextInput::new(text.into(), true);
    input.set_selection(selection.start, selection.end);
    let mut style = Appearance::Dark.text_input_style(FONT_SIZE_TEXT_BOX);
    style.colors.selection = Color::from_rgb(255, 0, 0);
    let props = TextInputProps {
        label: "",
        placeholder: "",
        inline_preview: None,
        trailing_text: "",
        spin_buttons: None,
        suggestion_button: false,
        status: None,
        trailing_button_width: 0.0,
        outer_rect: Rect::from_wh(width, 80.0),
        selection: SelectionAppearance::new(true, true),
        focused: true,
        caret_visible: false,
    };

    let fonts = FontContext::new(FontMgr::new());
    let text_right = prepare::prepare(&fonts, &mut input, &style, props)
        .into_layout(props.outer_rect, &style)
        .text_bounds()
        .right
        .ceil() as usize;
    let canvas_width = (2.0 * width) as usize;
    let mut surface = surfaces::raster_n32_premul((canvas_width as i32, 80)).unwrap();
    surface.canvas().clear(Color::TRANSPARENT);
    draw_text_input(surface.canvas(), &fonts, &mut input, &style, props);
    let pixels = surface.peek_pixels().unwrap();
    let bytes = pixels.bytes().unwrap();
    let row = pixels.row_bytes();

    for y in 0..80 {
        for x in text_right..canvas_width {
            // Raster pixels are BGRA or RGBA; red stands out in either the
            // first or third channel with the others dark.
            let [c0, c1, c2, alpha] = <[u8; 4]>::try_from(&bytes[y * row + x * 4..][..4]).unwrap();
            let red = (c0 > 128 || c2 > 128) && c1 < 64 && c0.min(c2) < 64;
            assert!(
                !(red && alpha > 128),
                "{text:?}: selection painted at ({x}, {y})"
            );
        }
    }
}

#[test]
fn selected_hanging_spaces_are_not_painted_past_the_field() {
    // Far more spaces than fit hang past the first line's end. Selecting
    // them must not paint outside the field, which has no horizontal clip,
    // also where nothing but spaces is on the line.
    assert_selection_stays_in_the_field(&format!("abcd{}efgh", " ".repeat(200)), 0..204, 300.0);
    assert_selection_stays_in_the_field(&" ".repeat(200), 0..200, 300.0);

    // In a field narrower than a "W", that line overflows. The first line's
    // spaces still stop at the field's edge, not at the "W"'s.
    let text = format!("i{}i\nW", " ".repeat(200));
    assert_selection_stays_in_the_field(&text, 0..201, 30.0);

    // A selection across several lines limits each line by its own text,
    // not by the overflowing line after them.
    let lines = format!("i{}i\n", " ".repeat(200)).repeat(2);
    let text = format!("{lines}W");
    assert_selection_stays_in_the_field(&text, 0..lines.len() - 1, 30.0);
}

#[test]
fn selection_distinguishes_owned_menus_inactive_windows_and_logical_blur() {
    for secret in [false, true] {
        let mut input = TextInput::new("Alpha beta".into(), false);
        input.set_secret(secret);
        input.set_selection(0, 5);
        let mut style = Appearance::Dark.text_input_style(FONT_SIZE_TEXT_BOX);
        // Isolate text selection from the independent native activation border.
        style.focused_border_width = style.border_width;
        style.colors.focused_border = style.colors.border;
        style.colors.selected_text = Some(Color::WHITE);

        let props = TextInputProps {
            label: "",
            placeholder: "",
            inline_preview: None,
            trailing_text: "",
            spin_buttons: None,
            suggestion_button: false,
            status: None,
            trailing_button_width: 0.0,
            outer_rect: Rect::from_wh(300.0, 50.0),
            selection: SelectionAppearance::new(true, true),
            focused: true,
            caret_visible: false,
        };

        let active = selection_pixels(&mut input, &style, props);

        let menu = selection_pixels(
            &mut input,
            &style,
            TextInputProps {
                focused: false,
                ..props
            },
        );

        assert_eq!(
            active, menu,
            "owned menu must retain the full selection color"
        );

        let inactive = selection_pixels(
            &mut input,
            &style,
            TextInputProps {
                selection: SelectionAppearance::Inactive,
                focused: false,
                ..props
            },
        );

        assert_ne!(
            active, inactive,
            "real window deactivation keeps the inactive color"
        );

        let hidden = selection_pixels(
            &mut input,
            &style,
            TextInputProps {
                selection: SelectionAppearance::new(false, true),
                focused: false,
                ..props
            },
        );

        assert_ne!(active, hidden);
        assert_ne!(inactive, hidden);
        input.set_selection(0, 0);

        assert_eq!(
            hidden,
            selection_pixels(
                &mut input,
                &style,
                TextInputProps {
                    selection: SelectionAppearance::new(false, true),
                    focused: false,
                    ..props
                }
            )
        );
    }
}

#[test]
fn selected_glyphs_use_the_matching_foreground_in_plain_and_secret_fields() {
    let fonts = FontContext::new(FontMgr::new());

    for secret in [false, true] {
        for focused in [false, true] {
            let mut input = TextInput::new("Alpha 한국어".into(), false);
            input.set_secret(secret);
            input.select_all();
            let mut style = Appearance::Dark.text_input_style(FONT_SIZE_TEXT_BOX);
            style.colors.fill = Color::BLACK;
            style.colors.text = Color::WHITE;
            style.colors.selection = Color::WHITE;

            let props = TextInputProps {
                label: "",
                placeholder: "",
                inline_preview: None,
                trailing_text: "",
                spin_buttons: None,
                suggestion_button: false,
                status: None,
                trailing_button_width: 0.0,
                outer_rect: Rect::from_wh(300.0, 50.0),
                selection: SelectionAppearance::new(true, true),
                focused,
                caret_visible: false,
            };

            let mut pixels = Vec::new();
            let mut areas = Vec::new();

            for selected_text in [None, Some(Color::BLACK)] {
                style.colors.selected_text = selected_text;
                let mut surface = surfaces::raster_n32_premul((300, 50)).unwrap();
                surface.canvas().clear(Color::BLACK);
                let layout = draw_text_input(surface.canvas(), &fonts, &mut input, &style, props);

                areas.push(
                    layout
                        .ime_cursor_area()
                        .map(|area| (area.position, area.size)),
                );

                let map = surface.peek_pixels().unwrap();
                pixels.push(map.bytes().unwrap().to_vec());
            }

            // Both images have identical geometry and a white selection. Only
            // the selected foreground differs, so black glyphs must be visible.
            assert_eq!(areas[0], areas[1]);

            let black = |bytes: &[u8]| {
                bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|p| p[..3] == [0, 0, 0])
                    .count()
            };

            assert!(
                black(&pixels[1]) > black(&pixels[0]),
                "secret={secret}, focused={focused}"
            );
        }
    }
}

#[test]
fn secret_selection_and_caret_are_centered_like_the_circles() {
    for (height, scale) in [28, 36, 50].into_iter().flat_map(|height| {
        [1.0, 1.5, 2.0]
            .into_iter()
            .map(move |scale| (height, scale))
    }) {
        let mut surface =
            surfaces::raster_n32_premul(((300.0 * scale) as i32, (height as f32 * scale) as i32))
                .unwrap();
        surface.canvas().scale((scale, scale));
        let mut input = TextInput::new("password".into(), false);
        input.set_secret(true);
        input.select_all();
        let mut style = Appearance::Dark.text_input_style(FONT_SIZE_CONTROL);
        style.colors.fill = Color::TRANSPARENT;
        style.colors.focused_border = Color::TRANSPARENT;
        style.colors.selection = Color::RED;
        style.colors.text = Color::WHITE;

        let layout = draw_text_input(
            surface.canvas(),
            &FontContext::new(FontMgr::new()),
            &mut input,
            &style,
            TextInputProps {
                label: "",
                placeholder: "",
                inline_preview: None,
                trailing_text: "",
                spin_buttons: None,
                suggestion_button: false,
                status: None,
                trailing_button_width: 0.0,
                outer_rect: Rect::from_xywh(0.0, 0.0, 300.0, height as f32),
                selection: SelectionAppearance::new(true, true),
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
        let mut surface =
            surfaces::raster_n32_premul(((300.0 * scale) as i32, (height as f32 * scale) as i32))
                .unwrap();
        surface.canvas().scale((scale, scale));
        let mut input = TextInput::new("password".into(), false);
        input.set_secret(true);
        let mut style = Appearance::Dark.text_input_style(FONT_SIZE_CONTROL);
        style.colors.fill = Color::TRANSPARENT;
        style.colors.border = Color::TRANSPARENT;
        style.colors.text = Color::WHITE;

        draw_text_input(
            surface.canvas(),
            &FontContext::new(FontMgr::new()),
            &mut input,
            &style,
            TextInputProps {
                label: "",
                placeholder: "",
                inline_preview: None,
                trailing_text: "",
                spin_buttons: None,
                suggestion_button: false,
                status: None,
                trailing_button_width: 0.0,
                outer_rect: Rect::from_xywh(0.0, 0.0, 300.0, height as f32),
                selection: SelectionAppearance::new(false, true),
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
        let mut surface = surfaces::raster_n32_premul((300, 50)).unwrap();
        let mut input = TextInput::new(text.to_owned(), false);
        input.set_secret(true);

        let layout = draw_text_input(
            surface.canvas(),
            &FontContext::new(FontMgr::new()),
            &mut input,
            &Appearance::Dark.text_input_style(FONT_SIZE_TEXT_BOX),
            TextInputProps {
                label: "",
                placeholder: "",
                inline_preview: Some("must stay hidden"),
                trailing_text: "",
                spin_buttons: None,
                suggestion_button: false,
                status: None,
                trailing_button_width: 0.0,
                outer_rect: Rect::from_xywh(0.0, 0.0, 300.0, 50.0),
                selection: SelectionAppearance::new(false, true),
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

// Only the portable engine draws masks; macOS fields are native.
#[cfg(not(native_text))]
#[test]
fn every_run_of_a_masked_value_keeps_the_mask_locale() {
    use crate::{
        graphics::text::TextStyle,
        text_input::{
            TextInput,
            render::{
                glyphs::{Runs, add_runs},
                prepare::base_text_style,
            },
        },
    };

    /// The locale of every non-empty run the field emits.
    #[derive(Default)]
    struct Locales(Vec<Option<String>>);

    impl Runs for Locales {
        fn run(&mut self, style: &TextStyle, text: &str) {
            if !text.is_empty() {
                self.0.push(style.locale().map(str::to_owned));
            }
        }
    }

    let mut style = Appearance::Dark.text_input_style(FONT_SIZE_TEXT_BOX);
    // High contrast draws the selection as a run of its own.
    style.colors.selected_text = Some(Color::WHITE);
    let props = TextInputProps {
        label: "",
        placeholder: "",
        inline_preview: None,
        trailing_text: "",
        spin_buttons: None,
        suggestion_button: false,
        status: None,
        trailing_button_width: 0.0,
        outer_rect: Rect::from_wh(300.0, 50.0),
        selection: SelectionAppearance::new(true, true),
        focused: true,
        caret_visible: false,
    };
    let locales = |input: &TextInput| {
        let base = base_text_style(input, &style, Color::BLACK);
        let mut locales = Locales::default();
        add_runs(
            &mut locales,
            input,
            &style,
            props,
            &base,
            &input.display_text(),
        );
        locales.0
    };
    let mask = Some("en-US".to_owned());

    for multiline in [false, true] {
        let value = if multiline { "hunter\n2" } else { "hunter2" };

        // A selection in the middle: before, selected and after.
        let mut selected = TextInput::new(value.into(), multiline);
        selected.set_selection(2, 5);
        assert_eq!(locales(&selected), [None, None, None], "the UI locale");
        selected.set_secret(true);
        assert_eq!(
            locales(&selected),
            [mask.clone(), mask.clone(), mask.clone()]
        );
        // Revealed text is the user's own again.
        selected.set_secret_visible(true);
        assert_eq!(locales(&selected), [None, None, None]);

        // A composition in the middle of a masked value.
        let mut composing = TextInput::new(value.into(), multiline);
        composing.set_secret(true);
        composing.set_caret(3, false);
        composing.set_preedit("x".into(), None);
        assert_eq!(
            locales(&composing),
            [mask.clone(), mask.clone(), mask.clone()]
        );
    }
}

#[test]
fn a_masked_multiline_value_wraps_into_lines_in_the_field() {
    use crate::text_input::render::prepare::prepare;

    // The locale test above records runs without laying them out. Prepare a
    // narrow field with enough masked text to wrap: a multiline secret lays
    // out over several lines at the field's width, a single-line one on one.
    let style = Appearance::Dark.text_input_style(FONT_SIZE_TEXT_BOX);
    let props = TextInputProps {
        label: "",
        placeholder: "",
        inline_preview: None,
        trailing_text: "",
        spin_buttons: None,
        suggestion_button: false,
        status: None,
        trailing_button_width: 0.0,
        outer_rect: Rect::from_wh(120.0, 200.0),
        selection: SelectionAppearance::new(true, true),
        focused: true,
        caret_visible: false,
    };
    let fonts = FontContext::new(FontMgr::new());

    for multiline in [false, true] {
        let mut input =
            TextInput::new(format!("{}\n{}", "x".repeat(60), "y".repeat(60)), multiline);
        input.set_secret(true);
        input.set_selection(3, 70);
        let prepared = prepare(&fonts, &mut input, &style, props);
        let lines = prepared.text.paragraph.line_number();

        if multiline {
            // More lines than the value's two: the mask, which hides the line
            // break, wraps at the field's width.
            assert!(lines > 2, "{lines}");
        } else {
            assert_eq!(lines, 1);
        }
    }
}
