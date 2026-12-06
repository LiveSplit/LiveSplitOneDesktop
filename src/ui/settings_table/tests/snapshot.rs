//! Captured row presentation and binding fidelity through real table assembly.
//!
//! CPU fixtures provide both appearance owners, fonts and run options explicitly.
//! No native windows, chooser, global preference changes or popup effects occur;
//! stripes, borders and row controls retain their construction snapshots together.

use crate::{
    localization::Label,
    ui::{
        editor_controls::EditorControls,
        settings_table::{
            bindings::text,
            tests::appearance::{HEIGHT, WIDTH, paint},
            *,
        },
    },
};
use livesplit_core::{
    Lang, TimingMethod,
    component::{
        detailed_timer::IconDisplayMode,
        splits::{ColumnStartWith, ColumnUpdateTrigger, ColumnUpdateWith, SubsplitDisplayMode},
        timer::DeltaGradient as SettingsDeltaGradient,
    },
    layout::LayoutDirection,
    settings::{
        Alignment, BackgroundImage as SettingsBackgroundImage, Color as SettingsColor, ColumnKind,
        Field, FieldHint, Font as SettingsFont, Gradient as SettingsGradient,
        LayoutBackground as SettingsLayoutBackground, ListGradient as SettingsListGradient,
        SettingsDescription, Value,
    },
    timing::formatter::{Accuracy, DigitsFormat},
};
use livesplit_gui::{
    FontContext,
    graphics::{Rect, text::FontMgr},
    text_input::TextInputSpinDirection,
    theme::{Appearance, AppearanceHandle, FONT_SIZE_CONTROL, FONT_SIZE_HIDDEN, LiveAppearance},
    widgets::{TextInputChrome, Widget, measure_text_block},
};

#[test]
fn table_stripes_and_border_capture_the_owner_with_stable_row_geometry() {
    let fonts = FontContext::new(FontMgr::new());
    let description = SettingsDescription::with_fields(vec![
        Field::new("".into(), "".into(), Value::Bool(true)),
        Field::new("".into(), "".into(), Value::Bool(false)),
    ]);
    let rect = Rect::from_wh(WIDTH as f32, HEIGHT as f32);
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let mut other = LiveAppearance::new(Appearance::Light);
    let mut retained = build(&description, &owner.reader(), &fonts);
    let mut independent = build(&description, &other.reader(), &fonts);
    let geometry = retained
        .panel
        .measure(&fonts, WIDTH as f32)
        .expect("the table measures on CPU");
    let dark = paint(&mut retained.panel, &fonts, rect);
    let light = paint(&mut independent.panel, &fonts, rect);

    let assert_chrome = |pixels: &[u8], appearance: Appearance| {
        // Both rows have identical control metrics. Sample the left cell padding,
        // away from labels/toggles, and the vertical border below the final row.
        const STRIPE_X: usize = 2;
        const PIXEL_BYTES: usize = 4;

        for (x, y, color) in [
            (
                STRIPE_X,
                (geometry.height * 0.25) as usize,
                appearance.light_row_color(),
            ),
            (
                STRIPE_X,
                (geometry.height * 0.75) as usize,
                appearance.dark_row_color(),
            ),
            (0, HEIGHT as usize / 2, appearance.border_color()),
        ] {
            let offset = (y * WIDTH as usize + x) * PIXEL_BYTES;

            assert_eq!(
                &pixels[offset..offset + PIXEL_BYTES],
                &[color.r(), color.g(), color.b(), color.a()]
            );
        }
    };

    assert_chrome(&dark, Appearance::Dark);
    assert_chrome(&light, Appearance::Light);

    for appearance in [Appearance::Light, Appearance::Dark, Appearance::Light] {
        owner.set(appearance);
        assert!(paint(&mut retained.panel, &fonts, rect) == dark);
        let mut rebuilt = build(&description, &owner.reader(), &fonts);
        let current = rebuilt
            .panel
            .measure(&fonts, WIDTH as f32)
            .expect("the rebuilt table measures");

        assert_eq!(
            (current.width, current.height),
            (geometry.width, geometry.height)
        );

        let pixels = paint(&mut rebuilt.panel, &fonts, rect);
        assert_chrome(&pixels, appearance);
        let expected = if appearance == Appearance::Dark {
            &dark
        } else {
            &light
        };

        assert!(&pixels == expected);
        assert!(paint(&mut independent.panel, &fonts, rect) == light);
    }

    drop(owner);
    other.set(Appearance::Dark);
    assert!(paint(&mut retained.panel, &fonts, rect) == dark);
    assert!(paint(&mut independent.panel, &fonts, rect) == light);
}

fn fields() -> Vec<Field> {
    // Both populated and absent optional controls matter: hidden children must
    // retain the same configuration when later made visible. Gradient variants
    // exercise the shared fill preview without opening a popup.
    let white = SettingsColor::white();
    let gradient = SettingsGradient::Vertical(white, SettingsColor::rgba(0.2, 0.3, 0.4, 0.5));
    let values = [
        Value::Bool(true),
        Value::String("fixture.text".into()),
        Value::UInt(42),
        Value::Int(-42),
        Value::OptionalUInt(None),
        Value::OptionalUInt(Some(42)),
        Value::OptionalString(None),
        Value::OptionalString(Some("fixture.optional".into())),
        Value::Hotkey(None),
        Value::Font(None),
        Value::Font(Some(SettingsFont::default())),
        Value::Gradient(SettingsGradient::Transparent),
        Value::Gradient(SettingsGradient::Plain(white)),
        Value::Gradient(gradient),
        Value::ListGradient(SettingsListGradient::Same(gradient)),
        Value::ListGradient(SettingsListGradient::Alternating(white, white)),
        Value::DeltaGradient(SettingsDeltaGradient::Gradient(gradient)),
        Value::DeltaGradient(SettingsDeltaGradient::DeltaVertical),
        Value::LayoutBackground(SettingsLayoutBackground::Gradient(gradient)),
        Value::LayoutBackground(SettingsLayoutBackground::Image(
            SettingsBackgroundImage::default(),
        )),
        Value::LayoutDirection(LayoutDirection::Vertical),
        Value::Alignment(Alignment::Auto),
        Value::Accuracy(Accuracy::Hundredths),
        Value::DigitsFormat(DigitsFormat::SingleDigitSeconds),
        Value::OptionalTimingMethod(None),
        Value::OptionalTimingMethod(Some(TimingMethod::GameTime)),
        Value::SubsplitDisplayMode(SubsplitDisplayMode::Flat),
        Value::IconDisplayMode(IconDisplayMode::Hidden),
        Value::ColumnKind(ColumnKind::Time),
        Value::ColumnStartWith(ColumnStartWith::Empty),
        Value::ColumnUpdateWith(ColumnUpdateWith::SplitTime),
        Value::ColumnUpdateTrigger(ColumnUpdateTrigger::Contextual),
        Value::Color(white),
        Value::OptionalColor(None),
        Value::OptionalColor(Some(white)),
    ];
    let mut fields: Vec<_> = values
        .into_iter()
        .map(|value| Field::new("fixture.label".into(), "fixture.tooltip".into(), value))
        .collect();

    fields.push(
        Field::new(
            "fixture.comparison".into(),
            "".into(),
            Value::OptionalString(Some("fixture.orphan".into())),
        )
        .with_hint(FieldHint::Comparison),
    );

    fields.push(
        Field::new(
            "fixture.variable".into(),
            "".into(),
            Value::String("fixture.orphan".into()),
        )
        .with_hint(FieldHint::CustomVariable),
    );

    fields
}

fn build(
    description: &SettingsDescription,
    owner: &AppearanceHandle,
    fonts: &FontContext,
) -> BuiltSettingsPanel<()> {
    build_settings_panel(
        description,
        SettingsPanelMessages::new((), |_, _| ()),
        None,
        Lang::German,
        &SettingsUiContext {
            controls: &EditorControls::for_tests(),
            comparisons: &["fixture.available.comparison".into()],
            custom_variables: &["fixture.available.variable".into()],
            fonts: Some(fonts),
            images: None,
        },
        SettingsPanelAppearance::capture(owner),
    )
}

#[test]
fn all_row_kinds_capture_owner_styles_and_rebuild_without_changing_values_or_geometry() {
    let fonts = FontContext::new(FontMgr::new());
    let rect = Rect::from_wh(WIDTH as f32, HEIGHT as f32);

    for (index, field) in fields().into_iter().enumerate() {
        let live = matches!(
            field.value,
            Value::Hotkey(_)
                | Value::Font(_)
                | Value::OptionalColor(_)
                | Value::Gradient(_)
                | Value::ListGradient(_)
                | Value::DeltaGradient(_)
                | Value::LayoutBackground(_)
        );

        let description = SettingsDescription::with_fields(vec![field]);
        let mut owner = LiveAppearance::new(Appearance::Dark);
        let mut other = LiveAppearance::new(Appearance::Light);
        let mut retained = build(&description, &owner.reader(), &fonts);
        let mut independent = build(&description, &other.reader(), &fonts);
        let initial = paint(&mut retained.panel, &fonts, rect);
        let light = paint(&mut independent.panel, &fonts, rect);

        assert!(
            initial != light,
            "row {index} must use the supplied palette"
        );

        let geometry = retained
            .panel
            .measure(&fonts, WIDTH as f32)
            .expect("CPU rows measure");
        owner.set(Appearance::Light);
        let preview = paint(&mut retained.panel, &fonts, rect);

        assert_eq!(
            preview == initial,
            !live,
            "row {index} keeps its observation boundary"
        );

        let mut refreshed = build(&description, &owner.reader(), &fonts);

        assert!(
            paint(&mut refreshed.panel, &fonts, rect) == light,
            "row {index} captures the latest owner at rebuild"
        );

        let current = refreshed
            .panel
            .measure(&fonts, WIDTH as f32)
            .expect("rebuilt rows measure");

        assert_eq!(
            (current.width, current.height),
            (geometry.width, geometry.height)
        );

        owner.set(Appearance::Dark);

        assert!(
            paint(&mut retained.panel, &fonts, rect) == initial,
            "row {index} restores exact retained output"
        );

        // Cached controls do not change when the publisher changes or disappears;
        // live buttons still have the independent owner's last published value.
        assert!(paint(&mut refreshed.panel, &fonts, rect) != initial);
        assert!(paint(&mut independent.panel, &fonts, rect) == light);

        for binding in &retained.bindings {
            assert_eq!(binding.index, 0);
            assert!(!binding.has_invalid_input(&description));

            assert!(
                binding.current_value(&description, None).is_none(),
                "row {index} must not change its serialized value merely by being built"
            );
        }

        drop(owner);
        other.set(Appearance::Dark);
        assert!(paint(&mut retained.panel, &fonts, rect) == initial);
    }
}

#[test]
fn empty_and_unavailable_variable_rows_capture_the_supplied_appearance() {
    let fonts = FontContext::new(FontMgr::new());
    let rect = Rect::from_wh(WIDTH as f32, HEIGHT as f32);
    let unavailable = SettingsDescription::with_fields(vec![
        Field::new(
            "fixture.variable".into(),
            "".into(),
            Value::String("fixture.authored".into()),
        )
        .with_hint(FieldHint::CustomVariable),
    ]);

    for description in [&SettingsDescription::default(), &unavailable] {
        let mut owner = LiveAppearance::new(Appearance::Dark);

        let build = |owner: &AppearanceHandle| {
            build_settings_panel(
                description,
                SettingsPanelMessages::new((), |_, _| ()),
                None,
                Lang::Japanese,
                &SettingsUiContext::new(&EditorControls::for_tests()),
                SettingsPanelAppearance::capture(owner),
            )
        };

        let mut retained = build(&owner.reader());
        assert!(retained.bindings.is_empty());
        let dark = paint(&mut retained.panel, &fonts, rect);
        owner.set(Appearance::Light);
        assert!(paint(&mut retained.panel, &fonts, rect) == dark);
        let mut fresh = build(&owner.reader());
        assert!(paint(&mut fresh.panel, &fonts, rect) != dark);
        assert!(fresh.bindings.is_empty());
    }
}

#[test]
fn bindings_name_their_description_position_past_rows_without_controls() {
    // A custom-variable row has no control while the run has no variables, so
    // the panel has fewer bindings than rows. Each binding must still read and
    // report the setting it was built for. The toggles start out different, so
    // reading the wrong field shows.
    let description = SettingsDescription::with_fields(vec![
        Field::new("".into(), "".into(), Value::Bool(true)),
        Field::new(
            "fixture.variable".into(),
            "".into(),
            Value::String("fixture.authored".into()),
        )
        .with_hint(FieldHint::CustomVariable),
        Field::new("".into(), "".into(), Value::Bool(false)),
    ]);
    let owner = LiveAppearance::new(Appearance::Dark);
    let panel = build_settings_panel(
        &description,
        SettingsPanelMessages::new((), |_, _| ()),
        None,
        Lang::English,
        &SettingsUiContext::new(&EditorControls::for_tests()),
        SettingsPanelAppearance::capture(&owner.reader()),
    );

    let [first, last] = panel.bindings.as_slice() else {
        panic!("only the two toggles have controls");
    };
    assert_eq!((first.index, last.index), (0, 2));

    let SettingControl::Bool { handle } = &last.control else {
        panic!("the last row is a toggle");
    };
    handle.set(true);
    assert!(first.current_value(&description, None).is_none());
    assert!(last.current_value(&description, None) == Some(Value::Bool(true)));
}

#[test]
fn empty_panel_wraps_opaque_body_text_across_the_full_row() {
    let fonts = FontContext::new(FontMgr::new());
    // The German message in the reported layout needs multiple lines in the
    // narrow panel and fits on one line when the panel grows.
    let message = tr(Label::NoSettingsAvailable, Lang::German);
    for appearance in [Appearance::Dark, Appearance::Light] {
        let mut panel = build(
            &SettingsDescription::default(),
            &LiveAppearance::new(appearance).reader(),
            &fonts,
        )
        .panel;
        let table = appearance.table_style();
        let body = appearance.body_text_style();
        let foreground = appearance.text_color();
        let ink = [foreground.r(), foreground.g(), foreground.b(), u8::MAX];
        let [narrow, wide] = [160.0, WIDTH as f32 - 16.0].map(|width| {
            let padded_width =
                width - table.left_cell_padding.left - table.right_cell_padding.right;
            let text = measure_text_block(&fonts, &body, message, padded_width);
            let row = panel.measure(&fonts, width).unwrap();
            let expected_height = table
                .min_row_height
                .max(text.height + table.left_cell_padding.top + table.left_cell_padding.bottom);
            assert_eq!(row.height, expected_height);

            // Paint inside a larger transparent surface so overflow is observable.
            let rect = Rect::from_xywh(4.0, 4.0, width, row.height);
            let pixels = paint(&mut panel, &fonts, rect);
            let (rgba, _) = pixels.as_chunks::<4>();
            let (rows, _) = rgba.as_chunks::<{ WIDTH as usize }>();
            let inside = &rows[(rect.top + table.left_cell_padding.top) as usize
                ..(rect.bottom - table.left_cell_padding.bottom) as usize];
            assert!(inside.iter().any(|line| line.contains(&ink)));
            assert!(rows.iter().all(|line| {
                line[rect.right.ceil() as usize + 1..]
                    .iter()
                    .all(|pixel| pixel[3] == 0)
            }));
            assert!(
                rows[rect.bottom.ceil() as usize + 1..]
                    .iter()
                    .flatten()
                    .all(|pixel| pixel[3] == 0)
            );
            row.height
        });

        assert!(narrow > wide);
    }
}

#[test]
fn numeric_chrome_keeps_captured_colors_alignment_and_spin_bounds() {
    use livesplit_gui::text_input::{TextInputCaption, TextInputContent};
    let unsigned_max = u64::MAX.to_string();

    for appearance in [Appearance::Dark, Appearance::Light] {
        for (kind, text, increment) in [
            (TextSettingKind::String, "fixture.text", None),
            (TextSettingKind::UInt, "0", Some("1")),
            (TextSettingKind::UInt, unsigned_max.as_str(), None),
            (TextSettingKind::Int, "-42", Some("-41")),
        ] {
            let handle = text::setting_text_input_handle(
                text.into(),
                "fixture.placeholder",
                kind,
                appearance,
                Lang::German,
            );

            handle.with_field_mut(|field| {
                let style = field.data.style(&field.input);
                let expected = appearance.text_input_style(FONT_SIZE_CONTROL);
                assert_eq!(style.colors.fill, expected.colors.fill);
                assert_eq!(style.colors.text, expected.colors.text);
                assert_eq!(style.colors.placeholder, expected.colors.placeholder);
                assert_eq!(style.label_font_size, FONT_SIZE_HIDDEN);
                assert_eq!(style.text_font_size, FONT_SIZE_CONTROL);
                // Expected logical-pixel padding and numeric end alignment.
                assert_eq!((style.padding_x, style.padding_y), (10.0, 4.0));

                assert_eq!(
                    style.content,
                    if kind == TextSettingKind::String {
                        TextInputContent::Text
                    } else {
                        TextInputContent::Number
                    }
                );

                assert_eq!(
                    field.data.caption(),
                    TextInputCaption::Placeholder("fixture.placeholder")
                );

                assert_eq!(
                    field
                        .data
                        .apply_spin(&mut field.input, TextInputSpinDirection::Increment),
                    increment.is_some()
                );

                assert_eq!(field.input.text(), increment.unwrap_or(text));
            });
        }
    }
}

#[test]
fn rows_built_from_numeric_values_line_their_digits_up() {
    use livesplit_gui::text_input::TextInputContent;

    let fonts = FontContext::new(FontMgr::new());
    let owner = LiveAppearance::new(Appearance::Dark);

    // Each value goes through the panel's own row construction, which picks
    // the field's kind from the value: a mismatch there would give a number
    // proportional digits (or text tabular ones) whatever the kind's style.
    for (name, value, expected) in [
        ("UInt", Value::UInt(42), TextInputContent::Number),
        ("Int", Value::Int(-42), TextInputContent::Number),
        (
            "OptionalUInt",
            Value::OptionalUInt(Some(42)),
            TextInputContent::Number,
        ),
        (
            "String",
            Value::String("text".into()),
            TextInputContent::Text,
        ),
        (
            "OptionalString",
            Value::OptionalString(Some("text".into())),
            TextInputContent::Text,
        ),
    ] {
        let description =
            SettingsDescription::with_fields(vec![Field::new("".into(), "".into(), value)]);
        let panel = build(&description, &owner.reader(), &fonts);

        let [binding] = panel.bindings.as_slice() else {
            panic!("{name} builds one row");
        };
        let handle = match &binding.control {
            SettingControl::Text { handle, .. } => handle,
            SettingControl::OptionalText { control } => &control.handle,
            _ => panic!("{name} builds one text field"),
        };

        handle.with_field_mut(|field| {
            assert_eq!(field.data.style(&field.input).content, expected, "{name}");
        });
    }
}
