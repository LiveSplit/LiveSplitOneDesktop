//! CPU coverage for the settings table's live button appearance inputs.
//!
//! Keep real handles, row assembly and pointer/recording state, but never open a
//! chooser or native window, publish global preferences or decode an image. Cached
//! row styles are compared separately from controls that already paint live colors.

use crate::{
    localization::{Label, resolve},
    ui::{
        editor_controls::{EditorControls, TRASH_ICON},
        settings_table::{
            controls::hotkey_button::{HotkeyButtonHandle, HotkeyButtonWidget, HotkeyClearWidget},
            *,
        },
    },
};
use livesplit_core::{
    Lang,
    component::timer::DeltaGradient as SettingsDeltaGradient,
    hotkey::display::Binding,
    settings::{
        BackgroundImage as SettingsBackgroundImage, Color as SettingsColor, Field,
        Gradient as SettingsGradient, LayoutBackground as SettingsLayoutBackground,
        ListGradient as SettingsListGradient, SettingsDescription, Value,
    },
};
use livesplit_gui::{
    FontContext, PopupCommandQueue,
    graphics::{
        AlphaType, Canvas, Color, ColorType, ImageInfo, Point, Rect, surfaces, text::FontMgr,
    },
    theme::{Appearance, AppearanceHandle, Contrast, LiveAppearance},
    widgets::{
        ButtonProps, ButtonStyle, ButtonVisualState, Dropdown, DropdownHandle, DropdownLayout,
        Event, Icon, IconFit, IconStyle, LabelHit, Update, Widget, draw_button, measure_button,
    },
};

// A logical viewport large enough for both table rows, including the compact image editor trigger.
pub const WIDTH: i32 = 480;
pub const HEIGHT: i32 = 300;
// Packed RGBA readback excludes native N32 byte order and row padding.
const PIXEL_BYTES: usize = 4;
const ROW_BYTES: usize = WIDTH as usize * PIXEL_BYTES;
// Leave room around the chrome to catch stray ink. Its width also forces a
// multi-key binding to overflow a single line.
const BUTTON_RECT: Rect = Rect {
    left: 4.0,
    top: 4.0,
    right: 94.0,
    bottom: 32.0,
};

#[track_caller]
fn rasterize(draw: impl FnOnce(&Canvas)) -> Vec<u8> {
    let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT))
        .expect("the small CPU fixture surface can be allocated");
    surface.canvas().clear(Color::TRANSPARENT);
    draw(surface.canvas());
    let mut pixels = vec![0; ROW_BYTES * HEIGHT as usize];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new((WIDTH, HEIGHT), ColorType::RGBA8888, AlphaType::Premul),
        &mut pixels,
        ROW_BYTES,
        (0, 0),
    ));
    pixels
}

#[track_caller]
pub fn paint(widget: &mut (impl Widget<()> + ?Sized), fonts: &FontContext, rect: Rect) -> Vec<u8> {
    widget.layout(fonts, rect).expect("CPU controls lay out");
    rasterize(|canvas| {
        widget
            .draw(canvas, fonts, false)
            .expect("CPU controls draw");
    })
}

fn reference_style(appearance: Appearance) -> ButtonStyle {
    // Expected compact-control metrics in logical pixels. The
    // pure palette supplies all other fields, independently of any live reader.
    let mut style = appearance.dialog_button_style();
    style.min_width = 132.0;
    style.min_height = 22.0;
    style.font_size = 16.0;
    style.padding_y = 0.0;
    style
}

fn reference_button(fonts: &FontContext, style: &ButtonStyle, label: &str) -> Vec<u8> {
    rasterize(|canvas| {
        draw_button(
            canvas,
            fonts,
            style,
            ButtonProps {
                label,
                rect: BUTTON_RECT,
                state: ButtonVisualState {
                    hovered: false,
                    pressed: false,
                },
                enabled: true,
                focused: false,
            },
        );
    })
}

#[test]
fn hotkey_buttons_follow_owner_appearance_without_replacing_recording_or_clear_state() {
    let fonts = FontContext::new(FontMgr::new());
    let hotkey = "Ctrl + Shift + Numpad1".parse().unwrap();
    let caption = Binding::new(hotkey, Lang::English).to_string();
    let handle = HotkeyButtonHandle::new(Some(hotkey), None);
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let mut other = LiveAppearance::new(Appearance::Dark);
    let mut button = HotkeyButtonWidget::new(
        "fixture.action",
        handle.clone(),
        owner.reader(),
        Lang::English,
    );
    let commands = PopupCommandQueue::new();

    let mut clear = HotkeyClearWidget::new(
        handle.clone(),
        owner.reader(),
        resolve(Label::ClearHotkey, Lang::English),
        "fixture.action",
        &commands.producer(),
    );

    let mut independent = HotkeyButtonWidget::new(
        "fixture.action",
        handle.clone(),
        other.reader(),
        Lang::English,
    );
    let clear_measure =
        <HotkeyClearWidget as Widget<()>>::measure(&mut clear, &fonts, WIDTH as f32).unwrap();
    assert_eq!((clear_measure.width, clear_measure.height), (20.0, 20.0));
    let clear_rect = Rect::from_xywh(4.0, 4.0, clear_measure.width, clear_measure.height);
    let glyph_rect = clear_rect;
    let independent_pixels = paint(&mut independent, &fonts, BUTTON_RECT);
    let mut previous = None;

    for appearance in [
        Appearance::Dark,
        Appearance::Light,
        Appearance::Dark,
        Appearance::Light,
    ] {
        owner.set(appearance);

        for recording in [false, true] {
            handle.set_recording(recording);
            let mut style = reference_style(appearance);

            if recording {
                style.colors.text = Color::RED;
            }

            let expected = measure_button(&fonts, &style, &caption);
            let actual =
                <HotkeyButtonWidget as Widget<()>>::measure(&mut button, &fonts, WIDTH as f32)
                    .expect("hotkey measurement uses only supplied fonts");

            assert_eq!(
                (actual.width, actual.height),
                (expected.width, expected.height)
            );

            let pixels = paint(&mut button, &fonts, BUTTON_RECT);

            assert!(pixels == reference_button(&fonts, &style, &caption));
            assert!(LabelHit::inspect(
                BUTTON_RECT.center(),
                &fonts,
                |hit| {
                    let _: Update<()> = button.handle_event(Event::InspectLabel(hit));
                },
                |rect, text| {
                    assert_eq!(rect, BUTTON_RECT);
                    assert_eq!(text, caption);
                },
            ));

            if !recording {
                if let Some(previous) = previous.replace(pixels.clone()) {
                    assert_ne!(
                        pixels, previous,
                        "both palettes must reach the real control"
                    );
                }

                assert_eq!(
                    paint(&mut independent, &fonts, BUTTON_RECT),
                    independent_pixels
                );
            }
        }

        for hovered in [false, true] {
            let position = if hovered {
                clear_rect.center()
            } else {
                Point::new(-1.0, -1.0)
            };

            let _: Update<()> = clear.handle_event(Event::PointerPosition { position });
            let mut reference = Icon::from_definition(&TRASH_ICON)
                .expect("the static trash icon has valid geometry")
                .with_style(IconStyle {
                    size: glyph_rect.width(),
                    color: if hovered {
                        appearance.text_color()
                    } else {
                        appearance.muted_text_color()
                    },
                    stroke_width: 2.5,
                    absolute_stroke_width: true,
                    fit: IconFit::Geometry,
                });

            assert_eq!(
                paint(&mut clear, &fonts, clear_rect),
                paint(&mut reference, &fonts, glyph_rect)
            );
        }

        let mut fresh = HotkeyButtonWidget::new(
            "fixture.action",
            handle.clone(),
            owner.reader(),
            Lang::English,
        );

        assert_eq!(
            paint(&mut fresh, &fonts, BUTTON_RECT),
            paint(&mut button, &fonts, BUTTON_RECT)
        );
    }

    drop(owner);
    other.set(Appearance::Light);
    handle.set_value(None);
    handle.set_recording(true);
    let recording = paint(&mut button, &fonts, BUTTON_RECT);
    let center = ((BUTTON_RECT.center_y() as usize * WIDTH as usize)
        + BUTTON_RECT.center_x() as usize)
        * PIXEL_BYTES;
    assert_eq!(&recording[center..center + PIXEL_BYTES], &[255, 0, 0, 255]);

    assert!(
        paint(&mut clear, &fonts, clear_rect)
            .iter()
            .all(|&byte| byte == 0)
    );

    handle.set_value(Some(hotkey));
    // Native mouse dispatch requires a real Window. Exercise the shared selection
    // handle and focus-loss path without fabricating a platform window instead.
    assert!(handle.set_value(None));
    let cleared: Update<()> = button.handle_event(Event::Focused(false));
    assert!(cleared.needs_redraw);
    assert_eq!(handle.value(), None);
    assert!(!handle.recording());

    assert_eq!(
        paint(&mut button, &fonts, BUTTON_RECT),
        reference_button(&fonts, &reference_style(Appearance::Light), "")
    );
}

#[test]
fn settings_panel_assembly_delivers_live_readers_and_keeps_other_rows_captured() {
    let fonts = FontContext::new(FontMgr::new());
    let fields = [
        Field::new("fixture.hotkey".into(), "".into(), Value::Hotkey(None)),
        Field::new(
            "fixture.background".into(),
            "".into(),
            Value::LayoutBackground(SettingsLayoutBackground::Image(
                SettingsBackgroundImage::default(),
            )),
        ),
        Field::new("fixture.cached".into(), "".into(), Value::Bool(true)),
    ];

    // Render each live route independently so forwarding the reader to only one
    // kind cannot satisfy the test. The ordinary toggle is a captured-style control.
    for field in fields {
        let live = !matches!(field.value, Value::Bool(_));
        let description = SettingsDescription::with_fields(vec![field]);
        let mut owner = LiveAppearance::new(Appearance::Dark);
        let other = LiveAppearance::new(Appearance::Dark);

        let build = |appearance: &AppearanceHandle| {
            build_settings_panel(
                &description,
                SettingsPanelMessages::new((), |_, _| ()),
                None,
                Lang::English,
                &SettingsUiContext::new(&EditorControls::for_tests()),
                // This fixture isolates live buttons while keeping surrounding
                // chrome fixed; snapshot/rebuild behavior has separate coverage.
                SettingsPanelAppearance {
                    captured: Appearance::Dark,
                    live: appearance,
                },
            )
        };

        let mut panel = build(&owner.reader());
        let mut independent = build(&other.reader());
        let rect = Rect::from_wh(WIDTH as f32, HEIGHT as f32);
        let measure = panel
            .panel
            .measure(&fonts, WIDTH as f32)
            .expect("the table measures on CPU");
        let captured = paint(&mut panel.panel, &fonts, rect);
        let independent_pixels = paint(&mut independent.panel, &fonts, rect);

        for appearance in [Appearance::Light, Appearance::Dark, Appearance::Light] {
            owner.set(appearance);
            let current_measure = panel
                .panel
                .measure(&fonts, WIDTH as f32)
                .expect("the retained table measures");

            assert_eq!(
                (current_measure.width, current_measure.height),
                (measure.width, measure.height)
            );

            let pixels = paint(&mut panel.panel, &fonts, rect);

            if appearance == Appearance::Dark || !live {
                assert_eq!(pixels, captured);
            } else {
                assert_ne!(pixels, captured);
            }

            let mut fresh = build(&owner.reader());
            assert_eq!(paint(&mut fresh.panel, &fonts, rect), pixels);

            assert_eq!(
                paint(&mut independent.panel, &fonts, rect),
                independent_pixels
            );

            match &panel.bindings[..] {
                [
                    SettingBinding {
                        index: 0,
                        control: SettingControl::Hotkey { handle },
                    },
                ] => {
                    assert!(handle.value().is_none());
                    assert!(!handle.recording());
                }
                [
                    SettingBinding {
                        index: 0,
                        control: SettingControl::LayoutBackground { control },
                    },
                ] => {
                    assert!(control.image.image_id().is_empty());
                    assert!(control.image.selected_image().is_none());
                }
                [
                    SettingBinding {
                        index: 0,
                        control: SettingControl::Bool { handle },
                    },
                ] => assert!(handle.get()),
                _ => panic!("row assembly must preserve the fixture binding and index"),
            }
        }

        drop(owner);

        assert_eq!(
            paint(&mut panel.panel, &fonts, rect),
            paint(
                &mut build(&LiveAppearance::new(Appearance::Light).reader()).panel,
                &fonts,
                rect
            )
        );
    }
}

#[track_caller]
fn pixel(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
    let index = y * ROW_BYTES + x * PIXEL_BYTES;
    pixels[index..index + PIXEL_BYTES].try_into().unwrap()
}

#[derive(Clone, Copy, Debug)]
enum Interaction {
    Idle,
    Hover,
    Focus,
}

impl Interaction {
    const STATES: [Self; 3] = [Self::Idle, Self::Hover, Self::Focus];

    #[track_caller]
    fn render(self, field: &mut dyn Widget<()>, fonts: &FontContext, bounds: Rect) -> Vec<u8> {
        match self {
            Self::Idle => {}
            Self::Hover => {
                field.handle_event(Event::PointerPosition {
                    position: bounds.center(),
                });
            }
            Self::Focus => {
                field.handle_event(Event::CursorLeft);
                field.focus_first();
            }
        }
        paint(field, fonts, bounds)
    }
}

fn picker_row(
    value: Value,
    lang: Lang,
    owner: &LiveAppearance,
    controls: &EditorControls,
) -> Box<dyn Widget<()>> {
    build_setting_row(
        &Field::new("fixture".into(), "".into(), value),
        &SettingsPanelMessages::new((), |_, _| ()),
        None,
        lang,
        &SettingsUiContext::new(controls),
        &SettingsPanelAppearance::capture(&owner.reader()),
    )
    .0
    .value
}

#[test]
fn a_narrow_dropdown_shows_the_same_slice_of_its_value_as_a_wide_one() {
    let fonts = FontContext::new(FontMgr::new());
    let owner = LiveAppearance::new(Appearance::Dark);
    let controls = EditorControls::for_tests();
    let lang = Lang::German;
    let style = owner.get().dropdown_style();
    let wide = Rect::from_xywh(10.0, 10.0, 200.0, style.min_height);
    let narrow = Rect::from_xywh(wide.left, wide.top, 60.0, wide.height());
    let value = DropdownLayout::new(narrow, &style).value_rect;
    let dropdown = Dropdown::new_with_style(
        DropdownHandle::new([tr(Label::NotSpecified, lang)], Some(0)),
        "",
        style,
        &controls.popups,
    );
    let fields: [Box<dyn Widget<()>>; 3] = [
        Box::new(dropdown),
        picker_row(Value::OptionalColor(None), lang, &owner, &controls),
        picker_row(Value::Font(None), lang, &owner, &controls),
    ];
    for (mut field, label) in
        fields
            .into_iter()
            .zip([Label::NotSpecified, Label::NotSpecified, Label::DefaultFont])
    {
        let full = paint(field.as_mut(), &fonts, wide);
        assert!(!LabelHit::inspect(
            wide.center(),
            &fonts,
            |hit| {
                field.handle_event(Event::InspectLabel(hit));
            },
            |_, _| {}
        ));
        let clipped = paint(field.as_mut(), &fonts, narrow);
        assert!(LabelHit::inspect(
            narrow.center(),
            &fonts,
            |hit| {
                field.handle_event(Event::InspectLabel(hit));
            },
            |anchor, text| {
                assert_eq!(anchor, narrow);
                assert_eq!(text, tr(label, lang));
            }
        ));
        // Only compare the value area: the border and disclosure move when
        // the field shrinks. An ellipsis or second line changes this crop.
        for y in value.top as usize + 2..value.bottom as usize - 2 {
            for x in value.left as usize..value.right as usize {
                assert_eq!(
                    pixel(&clipped, x, y),
                    pixel(&full, x, y),
                    "label at {x}, {y}"
                );
            }
        }
    }
}

#[test]
fn unset_colors_and_fonts_paint_the_same_field_as_a_dropdown() {
    let fonts = FontContext::new(FontMgr::new());
    let lang = Lang::German;
    let label = tr(Label::NotSpecified, lang);
    let controls = EditorControls::for_tests();
    for base in [Appearance::Light, Appearance::Dark] {
        for appearance in [base, base.with_contrast(Contrast::Increased)] {
            let owner = LiveAppearance::new(appearance);
            let style = appearance.dropdown_style();
            let bounds = Rect::from_xywh(10.0, 10.0, 200.0, style.min_height);
            let value = DropdownLayout::new(bounds, &style).value_rect;
            let mut reference = Dropdown::new_with_style(
                DropdownHandle::new([label], Some(0)),
                "",
                style,
                &controls.popups,
            );
            let mut unset = picker_row(Value::OptionalColor(None), lang, &owner, &controls);
            let mut font = picker_row(Value::Font(None), lang, &owner, &controls);

            for state in Interaction::STATES {
                let expected = state.render(&mut reference, &fonts, bounds);
                let actual = state.render(unset.as_mut(), &fonts, bounds);
                assert!(actual == expected, "unset dropdown field in {state:?}");

                // The font value has its own shaping. Compare the leading and
                // trailing edges, including the corners, border and chevron.
                let font = state.render(font.as_mut(), &fonts, bounds);
                let left = value.left as usize * PIXEL_BYTES;
                let right = value.right as usize * PIXEL_BYTES;
                let (font_rows, _) = font.as_chunks::<ROW_BYTES>();
                let (reference_rows, _) = expected.as_chunks::<ROW_BYTES>();
                for (row, reference) in font_rows.iter().zip(reference_rows) {
                    assert!(
                        row[..left] == reference[..left] && row[right..] == reference[right..],
                        "font dropdown field in {state:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn color_and_fill_rows_share_the_idle_hovered_and_focused_swatch() {
    let fonts = FontContext::new(FontMgr::new());
    let controls = EditorControls::for_tests();
    // Fractional placement catches a second frame that is inset or rounded
    // independently. Identical stops make differences at any edge observable.
    let bounds = Rect::from_xywh(10.25, 11.5, 196.5, 36.0);
    for base in [Appearance::Light, Appearance::Dark] {
        for appearance in [base, base.with_contrast(Contrast::Increased)] {
            let owner = LiveAppearance::new(appearance);
            let row = |value| picker_row(value, Lang::English, &owner, &controls);
            assert_eq!(
                appearance.color_picker_style().button_border_radius,
                appearance.dropdown_style().border_radius
            );
            for color in [
                SettingsColor::rgba(1.0, 0.0, 0.0, 1.0),
                SettingsColor::transparent(),
            ] {
                let mut reference = row(Value::Color(color));
                let mut fields = [
                    (Value::OptionalColor(Some(color)), false),
                    (Value::Gradient(SettingsGradient::Plain(color)), false),
                    (
                        Value::Gradient(SettingsGradient::Horizontal(color, color)),
                        true,
                    ),
                    (
                        Value::Gradient(SettingsGradient::Vertical(color, color)),
                        true,
                    ),
                    (
                        Value::ListGradient(SettingsListGradient::Alternating(color, color)),
                        false,
                    ),
                    (
                        Value::DeltaGradient(SettingsDeltaGradient::Gradient(
                            SettingsGradient::Plain(color),
                        )),
                        false,
                    ),
                    (
                        Value::LayoutBackground(SettingsLayoutBackground::Gradient(
                            SettingsGradient::Horizontal(color, color),
                        )),
                        true,
                    ),
                ]
                .map(|(value, shader)| (row(value), shader));
                for state in Interaction::STATES {
                    let expected = state.render(reference.as_mut(), &fonts, bounds);
                    for (index, (field, shader)) in fields.iter_mut().enumerate() {
                        let pixels = state.render(field.as_mut(), &fonts, bounds);
                        // Shader blending and edge coverage can each round a
                        // premultiplied byte differently from the solid-color
                        // raster path. Solid swatches use the same path and
                        // should match byte for byte, including the outline.
                        let tolerance = if *shader { 2 } else { 0 };
                        let mismatch = pixels
                            .iter()
                            .zip(&expected)
                            .position(|(a, b)| a.abs_diff(*b) > tolerance);
                        if let Some(i) = mismatch {
                            let x = i % ROW_BYTES / PIXEL_BYTES;
                            let y = i / ROW_BYTES;
                            panic!(
                                "field {index}, {state:?} at ({x},{y}): {:?} vs {:?}",
                                pixel(&pixels, x, y),
                                pixel(&expected, x, y)
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn changing_the_optional_color_mode_repaints_the_same_field_without_relayout() {
    let fonts = FontContext::new(FontMgr::new());
    let appearance = LiveAppearance::new(Appearance::Dark);
    let controls = EditorControls::for_tests();
    let row = |value| {
        build_setting_row(
            &Field::new("fixture".into(), "".into(), value),
            &SettingsPanelMessages::new((), |_, _| ()),
            None,
            Lang::English,
            &SettingsUiContext::new(&controls),
            &SettingsPanelAppearance::capture(&appearance.reader()),
        )
    };
    let color = SettingsColor::rgba(0.25, 0.5, 0.75, 0.5);
    let (mut ordinary, _) = row(Value::Color(color));
    let (mut optional, Some(SettingControl::OptionalColor { control })) =
        row(Value::OptionalColor(Some(color)))
    else {
        panic!("an optional field retains its color and mode");
    };
    let expected = paint(ordinary.value.as_mut(), &fonts, BUTTON_RECT);
    assert!(paint(optional.value.as_mut(), &fonts, BUTTON_RECT) == expected);
    let mut redraw = || rasterize(|canvas| optional.value.draw(canvas, &fonts, false).unwrap());
    control.mode.set_selected(0);
    let unset = redraw();
    assert!(unset != expected);
    control.mode.set_selected(1);
    assert!(redraw() == expected);
    control.mode.set_selected(0);
    assert!(redraw() == unset);
}
