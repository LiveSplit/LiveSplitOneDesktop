//! Explicit palette and style contracts without a window or mutable preferences.
//!
//! Expected colors and dimensions are fixed UI values, independent of factory
//! implementation. Interleaving both choices must neither alter snapshots nor
//! affect one another. Fonts and rendering are not exercised.

use crate::{appearance::theme::*, widgets::ButtonVisualState};

#[test]
fn scroll_styles_require_both_wheel_glide_support_and_full_motion() {
    for motion in [Motion::Full, Motion::Reduced] {
        let appearance = Appearance::Dark.with_motion(motion);
        for supported in [false, true] {
            let expected = supported && motion == Motion::Full;
            assert_eq!(
                appearance.panel_style_with_wheel(supported).keyboard_glide,
                motion == Motion::Full
            );
            assert_eq!(
                appearance.panel_style_with_wheel(supported).wheel_glide,
                expected
            );
            assert_eq!(
                appearance
                    .dialog_scroll_style_with_wheel(supported)
                    .wheel_glide,
                expected
            );
            assert_eq!(
                appearance.dropdown_style_with_wheel(supported).wheel_glide,
                expected
            );
        }
    }
}

#[test]
fn popup_selection_uses_the_list_selection_ink_in_both_appearances() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        let dropdown = appearance.dropdown_style().colors;
        let list = appearance.selectable_list_style().colors;
        assert_eq!(dropdown.popup_selected_fill, list.selected_fill_top);
        assert_eq!(dropdown.popup_selected_text, list.selected_text);
        assert_eq!(dropdown.popup_hover_text, appearance.text_color());
    }
}

#[test]
fn keyboard_outlines_share_theme_metrics_without_flattening_control_shapes() {
    for base in [Appearance::Dark, Appearance::Light] {
        for appearance in [base, base.with_contrast(Contrast::Increased)] {
            let button = appearance.button_style();
            let icon = appearance.icon_button_style();
            let link = appearance.link_style();
            let dropdown = appearance.dropdown_style();
            let input = appearance.text_input_style(FONT_SIZE_CONTROL);
            let toggle = appearance.toggle_style();
            let tabs = appearance.segmented_control_style();
            let list = appearance.selectable_list_style();
            let picker = appearance.color_picker_style();

            for (width, color) in [
                (button.focused_border_width, button.colors.focused_border),
                (icon.focused_border_width, icon.colors.focused_border),
                (link.focused_border_width, link.colors.focused_border),
                (
                    dropdown.focused_border_width,
                    dropdown.colors.focused_border,
                ),
                (input.focused_border_width, input.colors.focused_border),
                (toggle.focused_border_width, toggle.colors.focused_border),
                (tabs.focused_border_width, tabs.colors.focused_border),
                (list.focused_border_width, list.colors.focused_border),
                (
                    picker.focused_border_width,
                    picker.colors.input_focus_border,
                ),
            ] {
                assert_eq!(width, FOCUS_BORDER_WIDTH);
                assert_eq!(color, appearance.focus_border_color());
                assert_eq!(color.a(), u8::MAX, "focus outlines are never dimmed");
            }

            for radius in [
                button.border_radius,
                icon.border_radius,
                link.border_radius,
                dropdown.border_radius,
                input.border_radius,
            ] {
                assert_eq!(radius, COMPACT_CONTROL_RADIUS);
            }

            // A square list frame and a pill-shaped switch track are deliberate
            // geometry, unlike an action overriding only its keyboard corners.
            assert_eq!(list.border_radius, 0.0);
            assert!(toggle.track_height * 0.5 > COMPACT_CONTROL_RADIUS);
        }
    }
}

#[test]
fn increased_contrast_respects_theme_polarity_and_strengthens_readable_pairs() {
    fn luminance(color: Color) -> f64 {
        let linear = |channel: u8| {
            let value = f64::from(channel) / 255.0;

            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };

        0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
    }

    // WCAG relative luminance is an independent oracle for the application's
    // increased-contrast presets, never a restriction on user-selected OS colors.
    let ratio = |first, second| {
        let first = luminance(first);
        let second = luminance(second);
        (first.max(second) + 0.05) / (first.min(second) + 0.05)
    };

    for (base, canvas, text) in [
        (Appearance::Dark, Color::BLACK, Color::WHITE),
        (Appearance::Light, Color::WHITE, Color::BLACK),
    ] {
        let increased = base.with_contrast(Contrast::Increased);
        assert_eq!(increased.panel_background_color(), canvas);
        assert_eq!(increased.text_color(), text);
        assert!(increased.has_high_contrast());
        let input = increased.text_input_style(FONT_SIZE_TEXT_BOX);
        let button = increased.button_style();

        for (foreground, background) in [
            (input.colors.text, input.colors.fill),
            (input.colors.selected_text.unwrap(), input.colors.selection),
            (button.colors.text, button.colors.fill_top),
            (button.colors.hover_text, button.colors.hover_fill_top),
            (button.colors.pressed_text, button.colors.pressed_fill_top),
            (increased.link_text_color(), canvas),
        ] {
            assert!(ratio(foreground, background) >= 7.0);
            assert_eq!(foreground.a(), u8::MAX);
            assert_eq!(background.a(), u8::MAX);
        }

        assert!(ratio(button.colors.disabled_text, button.colors.disabled_fill_top) >= 4.5);

        assert_eq!(
            input.padding_x,
            base.text_input_style(FONT_SIZE_TEXT_BOX).padding_x
        );

        assert_eq!(increased.with_contrast(Contrast::Standard), base);
    }
}

/// System colors for forced contrast. Distinct roles catch accidental
/// Light/Dark guesses and foreground reuse against a different system
/// background, including user-customized themes.
fn forced_colors() -> ContrastColors {
    ContrastColors {
        canvas: rgb(12, 13, 14),
        text: rgb(241, 242, 243),
        button: rgb(24, 25, 26),
        button_text: rgb(221, 222, 223),
        highlight: rgb(250, 240, 20),
        highlight_text: rgb(10, 20, 30),
        disabled_text: rgb(180, 181, 182),
        link: rgb(30, 220, 240),
    }
}

#[test]
fn forced_colors_keep_role_pairs_opaque_and_preserve_geometry() {
    let colors = forced_colors();

    for base in [Appearance::Dark, Appearance::Light] {
        let forced = base.with_contrast(Contrast::Forced(colors));
        assert_eq!(forced.text_color(), colors.text);
        assert_eq!(forced.disabled_text_color(), colors.disabled_text);
        assert_eq!(forced.panel_style().background, colors.canvas);
        assert_eq!(forced.panel_style().shadow, Color::TRANSPARENT);
        assert_eq!(forced.tooltip_style().text, colors.text);
        assert_eq!(forced.tooltip_style().background, colors.canvas);
        assert_eq!(forced.link_style().colors.text, colors.link);
        let button = forced.button_style();
        assert_eq!(button.colors.text, colors.button_text);
        assert_eq!(button.colors.fill_top, colors.button);
        assert_eq!(button.colors.hover_text, colors.highlight_text);
        assert_eq!(button.colors.hover_fill_top, colors.highlight);
        assert_eq!(button.colors.pressed_text, colors.highlight_text);
        assert_eq!(button.colors.disabled_text, colors.disabled_text);

        for (hovered, pressed, expected) in [
            (false, false, colors.button_text),
            (true, false, colors.highlight_text),
            (false, true, colors.highlight_text),
        ] {
            let state = ButtonVisualState { hovered, pressed };
            assert_eq!(state.text_color(&button.colors, true), expected);

            assert_eq!(
                state.text_color(&button.colors, false),
                colors.disabled_text
            );
        }

        let input = forced.text_input_style(FONT_SIZE_TEXT_BOX);
        assert_eq!(input.colors.text, colors.text);
        assert_eq!(input.colors.fill, colors.canvas);
        assert_eq!(input.colors.selection, colors.highlight);
        assert_eq!(input.colors.selected_text, Some(colors.highlight_text));
        assert_eq!(input.colors.placeholder.a(), u8::MAX);

        assert_eq!(
            input.padding_x,
            base.text_input_style(FONT_SIZE_TEXT_BOX).padding_x
        );

        assert_eq!(forced.toggle_style().colors.border, colors.text);
        assert_eq!(forced.toggle_style().colors.thumb, colors.text);
        let tabs = forced.segmented_control_style();
        assert_eq!(tabs.colors.selected_fill_top, colors.highlight);
        assert_eq!(tabs.colors.selected_text, colors.highlight_text);
        let dropdown = forced.dropdown_style();
        assert_eq!(dropdown.colors.popup_selected_fill, colors.highlight);
        assert_eq!(dropdown.colors.popup_selected_text, colors.highlight_text);
        assert_eq!(dropdown.colors.popup_hover_fill, colors.highlight);
        assert_eq!(dropdown.colors.popup_hover_text, colors.highlight_text);

        assert_eq!(
            forced.selectable_list_style().colors.hover_fill,
            colors.highlight
        );

        assert_eq!(
            forced.selectable_list_style().colors.hover_text,
            Some(colors.highlight_text)
        );

        assert_eq!(forced.with_contrast(Contrast::Standard), base);
    }
}

#[test]
fn table_styles_preserve_both_palettes_grid_metrics_and_captured_styles() {
    fn contract(style: &TableStyle) -> ([Color; 3], [f32; 11]) {
        (
            [style.odd_fill, style.even_fill, style.border],
            [
                style.border_width,
                style.left_cell_padding.left,
                style.left_cell_padding.right,
                style.left_cell_padding.top,
                style.left_cell_padding.bottom,
                style.right_cell_padding.left,
                style.right_cell_padding.right,
                style.right_cell_padding.top,
                style.right_cell_padding.bottom,
                style.min_row_height,
                match style.constrained_column {
                    TableColumn::Right(width) => width,
                    TableColumn::Left(_) => panic!("ordinary tables constrain their value column"),
                },
            ],
        )
    }
    // Fixed logical-pixel contract of the table default, independent of
    // implementation constants. Both explicit choices must work in one process.
    let geometry = [1.0, 8.0, 4.0, 4.0, 4.0, 4.0, 8.0, 4.0, 4.0, 30.0, 300.0];
    let retained = Appearance::Light.table_style();
    let captured = contract(&retained);

    for (appearance, colors) in [
        (
            Appearance::Dark,
            [rgb(18, 18, 18), rgb(11, 11, 11), rgb(64, 64, 64)],
        ),
        (
            Appearance::Light,
            [rgb(231, 237, 245), rgb(217, 224, 234), rgb(184, 188, 194)],
        ),
        (
            Appearance::Dark,
            [rgb(18, 18, 18), rgb(11, 11, 11), rgb(64, 64, 64)],
        ),
    ] {
        assert_eq!(contract(&appearance.table_style()), (colors, geometry));
        assert_eq!(contract(&retained), captured);
    }
}

#[test]
fn explicit_colors_keep_both_palettes_independent() {
    // Include roles with intentionally different semantics: the best-segment
    // highlight changes with appearance, while selected text/highlights do not.
    // These expectations are paint roles, not samples of process-current state.
    type ColorCase = (fn(Appearance) -> Color, Color, Color);
    let cases: &[ColorCase] = &[
        (Appearance::text_color, rgb(238, 238, 238), rgb(32, 39, 51)),
        (Appearance::selected_text_color, Color::WHITE, Color::WHITE),
        (
            Appearance::panel_background_color,
            rgb(23, 23, 23),
            rgb(238, 241, 246),
        ),
        (
            Appearance::input_fill_color,
            rgb(11, 11, 12),
            rgb(245, 247, 251),
        ),
        (
            Appearance::best_segment_color,
            rgb(255, 213, 0),
            rgb(210, 148, 0),
        ),
        (
            Appearance::best_segment_selected_color,
            rgb(255, 213, 0),
            rgb(255, 213, 0),
        ),
        (
            Appearance::segmented_fill_top_color,
            rgb(28, 28, 28),
            rgb(245, 247, 251),
        ),
    ];

    for &(color, dark, light) in cases {
        assert_eq!(color(Appearance::Light), light);
        assert_eq!(color(Appearance::Dark), dark);
        assert_eq!(color(Appearance::Light), light);
    }
}

#[test]
fn explicit_style_families_and_composition_use_only_the_requested_palette() {
    for (appearance, text, background, fill, border, muted, input) in [
        (
            Appearance::Dark,
            rgb(238, 238, 238),
            rgb(23, 23, 23),
            rgb(26, 26, 26),
            rgb(64, 64, 64),
            argb(178, 238, 238, 238),
            rgb(11, 11, 12),
        ),
        (
            Appearance::Light,
            rgb(32, 39, 51),
            rgb(238, 241, 246),
            rgb(228, 232, 239),
            rgb(184, 188, 194),
            rgb(58, 71, 92),
            rgb(245, 247, 251),
        ),
    ] {
        assert_eq!(appearance.panel_style().background, background);
        assert_eq!(appearance.panel_style().fill, fill);
        assert_eq!(appearance.dialog_scroll_style().fill, background);
        assert_eq!(appearance.card_style().border, border);
        assert_eq!(appearance.dialog_footer_style().fill, background);
        assert_eq!(appearance.button_style().colors.text, text);
        assert_eq!(appearance.dialog_button_style().colors.text, text);

        assert_eq!(
            appearance.link_style().colors.text,
            if appearance == Appearance::Dark {
                rgb(86, 176, 255)
            } else {
                rgb(10, 88, 202)
            }
        );

        assert_eq!(
            appearance.link_style().colors.text,
            appearance.link_style().colors.hover_text
        );

        assert_eq!(appearance.icon_button_style().colors.text, text);
        assert_eq!(appearance.dropdown_style().colors.fill, input);
        assert_eq!(appearance.toggle_style().colors.label, text);

        assert_eq!(
            appearance.text_input_style(FONT_SIZE_TEXT_BOX).colors.text,
            text
        );

        assert_eq!(
            appearance.heading_text_style(FONT_SIZE_WINDOW_TITLE).color,
            text
        );

        assert_eq!(appearance.body_text_style().color, text);
        let notice = appearance.small_body_text_style();
        assert_eq!(notice.color, text);
        assert_eq!(notice.font_size, FONT_SIZE_MUTED);
        assert!(notice.wrap);
        assert_eq!(appearance.muted_text_style().color, muted);
        assert_eq!(appearance.segmented_control_style().colors.text, text);
        assert_eq!(appearance.selectable_list_style().colors.border, border);
        assert_eq!(appearance.tooltip_style().background, fill);
        assert_eq!(appearance.color_picker_style().colors.input_fill, input);
    }
}

#[test]
fn explicit_style_snapshots_keep_geometry_and_supplied_font_sizes() {
    let light = Appearance::Light;
    let dark = Appearance::Dark;
    let retained = light.button_style();
    let other = dark.button_style();
    assert_ne!(retained.colors.text, other.colors.text);
    assert_eq!(retained.colors.text, rgb(32, 39, 51));

    // Dimensions are logical pixels. Appearance changes color, while these
    // layout choices and the caller's font-size bits must remain independent.
    for appearance in [light, dark, light] {
        let button = appearance.button_style();
        assert_eq!((button.min_width, button.min_height), (132.0, 40.0));
        let dialog = appearance.dialog_button_style();
        assert_eq!((dialog.min_width, dialog.min_height), (88.0, 32.0));
        assert_eq!(appearance.icon_button_style().min_width, 40.0);
        let scroll = appearance.dialog_scroll_style();
        assert_eq!(scroll.viewport_padding, 0.0);
        assert_eq!(scroll.scrollbar_width, 10.0);
        assert_eq!(appearance.segmented_control_style().min_height, 30.0);
        assert_eq!(appearance.color_picker_style().popup_width, 272.0);

        for size in [
            FONT_SIZE_HIDDEN,
            FONT_SIZE_BODY,
            FONT_SIZE_TEXT_BOX,
            FONT_SIZE_WINDOW_TITLE,
            -0.0,
        ] {
            assert_eq!(
                appearance.text_input_style(size).text_font_size.to_bits(),
                size.to_bits()
            );

            assert_eq!(
                appearance.heading_text_style(size).font_size.to_bits(),
                size.to_bits()
            );
        }
    }

    assert_eq!(retained.colors.text, rgb(32, 39, 51));
}

#[test]
fn markdown_typography_and_links_share_application_theme_constants() {
    for appearance in [Appearance::Dark, Appearance::Light] {
        let markdown = appearance.markdown_style();
        let heading = appearance.heading_text_style(FONT_SIZE_HEADING);
        assert_eq!(markdown.heading_sizes[0], heading.font_size);

        assert!(
            markdown
                .heading_sizes
                .windows(2)
                .all(|pair| pair[0] > pair[1])
        );

        assert_eq!(
            markdown.link.colors.text,
            appearance.link_style().colors.text
        );

        assert_eq!(markdown.link.colors.text, markdown.link.colors.hover_text);
        assert_eq!(markdown.list_indent, 24.0);
        assert_eq!(markdown.marker_gap, 6.0);
    }
}

#[test]
fn disabled_entries_read_as_inactive_next_to_ordinary_text() {
    // Lightness of a possibly translucent color over the opaque panel fill,
    // in 0-255 sRGB units with Rec. 709 luma weights.
    fn lightness(color: Color, panel: Color) -> f32 {
        let alpha = f32::from(color.a()) / 255.0;
        let channel =
            |front: u8, back: u8| f32::from(front) * alpha + f32::from(back) * (1.0 - alpha);
        0.2126 * channel(color.r(), panel.r())
            + 0.7152 * channel(color.g(), panel.g())
            + 0.0722 * channel(color.b(), panel.b())
    }

    // Distinct enough to tell apart at a glance; light mode's muted secondary
    // text (about 30 units from ordinary text) is the counterexample.
    const MIN_LIGHTNESS_GAP: f32 = 60.0;
    for appearance in [Appearance::Dark, Appearance::Light] {
        let panel = appearance.panel_fill_color();
        let gap = (lightness(appearance.text_color(), panel)
            - lightness(appearance.disabled_text_color(), panel))
        .abs();
        assert!(gap >= MIN_LIGHTNESS_GAP, "{gap} in {appearance:?}");
    }
}

#[test]
fn segmented_controls_pad_their_labels_like_buttons() {
    // A fixed UI value: segments keep their labels as far from their edges
    // as buttons do, in logical pixels.
    const BUTTON_PADDING_X: f32 = 8.0;

    for base in [Appearance::Dark, Appearance::Light] {
        for appearance in [
            base,
            base.with_contrast(Contrast::Increased),
            base.with_contrast(Contrast::Forced(forced_colors())),
        ] {
            assert_eq!(appearance.button_style().padding_x, BUTTON_PADDING_X);
            assert_eq!(
                appearance.segmented_control_style().padding_x,
                BUTTON_PADDING_X
            );
        }
    }
}
