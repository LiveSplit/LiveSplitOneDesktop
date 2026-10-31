//! CPU coverage for the settings table's live button appearance inputs.
//!
//! Keep real handles, row assembly and pointer/recording state, but never open a
//! chooser or native window, publish global preferences or decode an image. Cached
//! row styles are compared separately from controls that already paint live colors.

use crate::windows::{editor_common::TRASH_ICON, settings_table::*};
use livesplit_gui::{
    PopupCommandQueue,
    skia_safe::{AlphaType, ColorType, FontMgr, ImageInfo, surfaces},
    theme::LiveAppearance,
    widgets::{ButtonStyle, Icon, IconFit, IconStyle},
};

// A logical viewport large enough for both table rows, including image options.
pub const WIDTH: i32 = 480;
pub const HEIGHT: i32 = 300;
// Packed RGBA readback excludes native N32 byte order and row padding.
const PIXEL_BYTES: usize = 4;
const ROW_BYTES: usize = WIDTH as usize * PIXEL_BYTES;
// The fixed rectangle leaves transparent space around the compact chrome.
const BUTTON_RECT: Rect = Rect {
    left: 4.0,
    top: 4.0,
    right: 184.0,
    bottom: 32.0,
};

fn rasterize(draw: impl FnOnce(&Canvas)) -> Vec<u8> {
    let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT))
        .expect("the small CPU fixture surface can be allocated");
    surface.canvas().clear(Color::TRANSPARENT);
    draw(surface.canvas());
    let mut pixels = vec![0; ROW_BYTES * HEIGHT as usize];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new(
            (WIDTH, HEIGHT),
            ColorType::RGBA8888,
            AlphaType::Premul,
            None
        ),
        &mut pixels,
        ROW_BYTES,
        (0, 0),
    ));
    pixels
}

pub fn paint(widget: &mut impl Widget<()>, fonts: &FontContext, rect: Rect) -> Vec<u8> {
    widget.layout(fonts, rect).expect("CPU controls lay out");
    rasterize(|canvas| {
        widget
            .draw(canvas, fonts, false)
            .expect("CPU controls draw");
    })
}

fn reference_style(appearance: Appearance, image: bool) -> ButtonStyle {
    // Expected compact-control metrics in logical pixels. The
    // pure palette supplies all other fields, independently of any live reader.
    let mut style = appearance.dialog_button_style();
    style.min_width = if image { 150.0 } else { 132.0 };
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
    let hotkey = "F1".parse().expect("F1 is a valid fixture hotkey");
    let handle = HotkeyButtonHandle::new(Some(hotkey), None);
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let mut other = LiveAppearance::new(Appearance::Dark);
    let mut button = HotkeyButtonWidget::new(handle.clone(), owner.reader(), Lang::English);
    let commands = PopupCommandQueue::new();

    let mut clear = HotkeyClearWidget::new(
        handle.clone(),
        owner.reader(),
        resolve(Label::ClearHotkey, Lang::English),
        &commands.producer(),
    );

    let mut independent = HotkeyButtonWidget::new(handle.clone(), other.reader(), Lang::English);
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
            let mut style = reference_style(appearance, false);

            if recording {
                style.colors.text = Color::RED;
            }

            let expected = measure_button(&fonts, &style, &hotkey.to_string());
            let actual =
                <HotkeyButtonWidget as Widget<()>>::measure(&mut button, &fonts, WIDTH as f32)
                    .expect("hotkey measurement uses only supplied fonts");

            assert_eq!(
                (actual.width, actual.height),
                (expected.width, expected.height)
            );

            let pixels = paint(&mut button, &fonts, BUTTON_RECT);

            assert_eq!(
                pixels,
                reference_button(&fonts, &style, &hotkey.to_string())
            );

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

        let mut fresh = HotkeyButtonWidget::new(handle.clone(), owner.reader(), Lang::English);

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
        reference_button(&fonts, &reference_style(Appearance::Light, false), "")
    );
}

#[test]
fn image_buttons_follow_owner_appearance_without_changing_language_or_image_state() {
    let fonts = FontContext::new(FontMgr::new());
    let handle = ImageSelectButtonHandle::new(ImageId::default());
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let mut other = LiveAppearance::new(Appearance::Dark);

    let mut button = ImageSelectButtonWidget::new(
        handle.clone(),
        Lang::German,
        owner.reader(),
        SettingsPanelMessages::new((), |_| ()),
    );

    let mut independent = ImageSelectButtonWidget::new(
        handle.clone(),
        Lang::German,
        other.reader(),
        SettingsPanelMessages::new((), |_| ()),
    );

    let label = resolve(Label::ChooseImage, Lang::German);
    let independent_pixels = paint(&mut independent, &fonts, BUTTON_RECT);
    let mut previous = None;

    for appearance in [
        Appearance::Dark,
        Appearance::Light,
        Appearance::Dark,
        Appearance::Light,
    ] {
        owner.set(appearance);
        let style = reference_style(appearance, true);
        let expected = measure_button(&fonts, &style, label);
        let actual =
            <ImageSelectButtonWidget<()> as Widget<()>>::measure(&mut button, &fonts, WIDTH as f32)
                .expect("image-button measurement uses only supplied fonts");

        assert_eq!(
            (actual.width, actual.height),
            (expected.width, expected.height)
        );

        let pixels = paint(&mut button, &fonts, BUTTON_RECT);
        assert_eq!(pixels, reference_button(&fonts, &style, label));

        if let Some(previous) = previous.replace(pixels.clone()) {
            assert_ne!(pixels, previous);
        }

        assert_eq!(
            paint(&mut independent, &fonts, BUTTON_RECT),
            independent_pixels
        );

        let mut fresh = ImageSelectButtonWidget::new(
            handle.clone(),
            Lang::German,
            owner.reader(),
            SettingsPanelMessages::new((), |_| ()),
        );

        assert_eq!(paint(&mut fresh, &fonts, BUTTON_RECT), pixels);
        assert!(handle.image_id().is_empty());
        assert!(handle.selected_image().is_none());
    }

    drop(owner);
    other.set(Appearance::Light);

    assert_eq!(
        paint(&mut button, &fonts, BUTTON_RECT),
        reference_button(&fonts, &reference_style(Appearance::Light, true), label)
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
                SettingsPanelMessages::new((), |_| ()),
                None,
                Lang::English,
                &SettingsUiContext::new(&PopupCommandQueue::new().producer()),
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
                [SettingBinding::Hotkey { index: 0, handle }] => {
                    assert!(handle.value().is_none());
                    assert!(!handle.recording());
                }
                [
                    SettingBinding::LayoutBackground {
                        index: 0, control, ..
                    },
                ] => {
                    assert!(control.image.image_id().is_empty());
                    assert!(control.image.selected_image().is_none());
                }
                [SettingBinding::Bool { index: 0, handle }] => assert!(handle.get()),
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
