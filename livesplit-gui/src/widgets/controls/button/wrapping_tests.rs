//! Wrapped-label sizing and complete painting without native windows.
//!
//! The fixture owns text and styles; ordinary buttons must retain intrinsic
//! sizing, while wrapped buttons follow their current label and available width.

use crate::{
    appearance::theme::Appearance,
    graphics::{AlphaType, ColorType, ImageInfo, surfaces, text::FontMgr},
    widgets::{content::typography::build_ellipsized_line, controls::button::*},
};

#[derive(Clone)]
struct Label(&'static str);

impl ButtonData for Label {
    fn label(&self) -> &str {
        self.0
    }
}

#[track_caller]
fn pixels(draw: impl FnOnce(&Canvas)) -> Vec<u8> {
    // Leave space around the button to catch ink from a wrapped second line.
    let size = (120, 80);
    let mut surface = surfaces::raster_n32_premul(size).unwrap();
    surface.canvas().clear(Color::TRANSPARENT);
    draw(surface.canvas());
    let info = ImageInfo::new(size, ColorType::RGBA8888, AlphaType::Premul);
    let mut pixels = vec![0; info.compute_min_byte_size()];
    assert!(
        surface
            .canvas()
            .read_pixels(&info, &mut pixels, info.min_row_bytes(), (0, 0))
    );
    pixels
}

#[test]
fn a_fixed_height_button_paints_one_ellipsized_line() {
    let fonts = FontContext::new(FontMgr::new());
    let style = Appearance::Dark.dialog_button_style();
    let text = "Control + Shift + Numpad Enter";
    let rect = Rect::from_xywh(8.0, 8.0, 95.0, style.min_height);
    let width = rect.width() - 2.0 * style.padding_x;
    let line = build_ellipsized_line(
        &fonts,
        text,
        style.font_size,
        style.font_families,
        style.colors.text,
        width,
    );
    let expected = pixels(|canvas| {
        let mut empty = Button::with_style(Label(""), style.clone());
        empty.layout(&fonts, rect).unwrap();
        empty.draw(canvas, &fonts, false).unwrap();
        line.paint(
            canvas,
            Point::new(
                rect.center_x() - line.longest_line() * 0.5,
                rect.center_y() - line.height() * 0.5,
            ),
        );
    });
    for mut button in [
        Button::with_style(Label(text), style.clone()),
        Button::with_style(Label(text), style).wrap_label(),
    ] {
        button.layout(&fonts, rect).unwrap();
        assert!(pixels(|canvas| button.draw(canvas, &fonts, false).unwrap()) == expected);
        assert_eq!(button.data.label(), text);
        assert_eq!(button.clipped_label(), Some(text));
    }
}

#[test]
fn bounded_wrapping_uses_one_line_only_when_the_full_caption_cannot_fit() {
    let fonts = FontContext::new(FontMgr::new());
    let style = Appearance::Dark.dialog_button_style();
    let label = Label("Test Test Test");
    let width = style.min_width;
    let single = measure_button(&fonts, &style, label.label());
    let mut button = Button::with_style(label.clone(), style.clone()).wrap_label();
    let wrapped = button.measure(&fonts, width).unwrap();
    assert!(wrapped.height > single.height);
    for (limit, expected_height, clipped) in [
        (wrapped.height, wrapped.height, false),
        (single.height, single.height, true),
    ] {
        let mut button = Button::with_style(label.clone(), style.clone()).wrap_label_up_to(limit);
        let size = button.measure(&fonts, width).unwrap();
        assert_eq!(size.width, wrapped.width);
        assert_eq!(size.height, expected_height);
        button
            .layout(&fonts, Rect::from_wh(width, size.height))
            .unwrap();
        pixels(|canvas| button.draw(canvas, &fonts, false).unwrap());
        assert_eq!(button.clipped_label(), clipped.then_some(label.label()));
    }
}

#[test]
fn wrapping_grows_to_paint_every_line_and_tracks_label_changes() {
    // Logical pixels: wide enough for one word with normal control padding,
    // deliberately too narrow for the three-word fixture on a single line.
    const WIDTH: f32 = 70.0;
    let fonts = FontContext::new(FontMgr::new());

    for appearance in [Appearance::Dark, Appearance::Light] {
        let mut style = appearance.button_style();
        style.min_width = 0.0;
        let label = "Test Test Test";
        let intrinsic = measure_button(&fonts, &style, label);
        let mut ordinary = Button::with_style(Label(label), style.clone());
        let ordinary = ordinary.measure(&fonts, WIDTH).unwrap();

        assert_eq!(
            (ordinary.width, ordinary.height),
            (intrinsic.width, intrinsic.height)
        );

        let mut button = Button::with_style(Label(label), style).wrap_label();
        let wrapped = button.measure(&fonts, WIDTH).unwrap();
        assert!(wrapped.width <= WIDTH && wrapped.height > ordinary.height);
        button
            .layout(&fonts, Rect::from_wh(WIDTH, wrapped.height))
            .unwrap();
        let mut surface =
            surfaces::raster_n32_premul((WIDTH as i32, wrapped.height.ceil() as i32)).unwrap();
        surface.canvas().clear(Color::TRANSPARENT);
        button.draw(surface.canvas(), &fonts, false).unwrap();
        assert_eq!(button.clipped_label(), None);

        // Compare against the same button without its text. Ink below the old
        // single-line height proves that later lines are painted inside the new
        // button bounds, independently of the platform's antialiasing values.
        let info = ImageInfo::new(
            (WIDTH as i32, wrapped.height.ceil() as i32),
            ColorType::RGBA8888,
            AlphaType::Premul,
        );

        let mut actual = vec![0; info.compute_min_byte_size()];

        assert!(
            surface
                .canvas()
                .read_pixels(&info, &mut actual, info.min_row_bytes(), (0, 0))
        );

        button.data.0 = "";
        surface.canvas().clear(Color::TRANSPARENT);
        button.draw(surface.canvas(), &fonts, false).unwrap();
        let mut background = vec![0; actual.len()];

        assert!(
            surface
                .canvas()
                .read_pixels(&info, &mut background, info.min_row_bytes(), (0, 0))
        );

        let lower = ordinary.height.ceil() as usize * info.min_row_bytes();
        assert_ne!(actual[lower..], background[lower..]);
        button.data.0 = "Test";
        let shorter = button.measure(&fonts, WIDTH).unwrap();
        assert_eq!(shorter.height, ordinary.height);
    }
}
