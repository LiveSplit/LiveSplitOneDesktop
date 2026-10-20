//! Wrapped-label sizing and complete painting without native windows.
//!
//! The fixture owns text and styles; ordinary buttons must retain intrinsic
//! sizing, while wrapped buttons follow their current label and available width.

use super::*;
use skia_safe::{AlphaType, ColorType, FontMgr, ImageInfo, surfaces};

#[derive(Clone)]
struct Label(&'static str);

impl ButtonData for Label {
    fn label(&self) -> &str {
        self.0
    }
}

#[test]
fn wrapping_grows_to_paint_every_line_and_tracks_label_changes() {
    // Logical pixels: wide enough for one word with normal control padding,
    // deliberately too narrow for the three-word fixture on a single line.
    const WIDTH: f32 = 70.0;
    let fonts = FontContext::new(FontMgr::new());
    for appearance in [
        crate::theme::Appearance::Dark,
        crate::theme::Appearance::Light,
    ] {
        let mut style = appearance.button_style();
        style.min_width = 0.0;
        let label = "Test Test Test";
        let intrinsic = measure_button(&fonts, &style, label);
        let mut ordinary = ButtonWidget::with_style(Label(label), style.clone());
        let ordinary = ordinary.measure(&fonts, WIDTH).unwrap();
        assert_eq!(
            (ordinary.width, ordinary.height),
            (intrinsic.width, intrinsic.height)
        );
        let mut button = ButtonWidget::with_style(Label(label), style).wrap_label();
        let wrapped = button.measure(&fonts, WIDTH).unwrap();
        assert!(wrapped.width <= WIDTH && wrapped.height > ordinary.height);
        button
            .layout(&fonts, Rect::from_wh(WIDTH, wrapped.height))
            .unwrap();
        let mut surface =
            surfaces::raster_n32_premul((WIDTH as i32, wrapped.height.ceil() as i32)).unwrap();
        surface.canvas().clear(Color::TRANSPARENT);
        button.draw(surface.canvas(), &fonts, false).unwrap();
        // Compare against the same button without its text. Ink below the old
        // single-line height proves that later lines are painted inside the new
        // button bounds, independently of the platform's antialiasing values.
        let info = ImageInfo::new(
            (WIDTH as i32, wrapped.height.ceil() as i32),
            ColorType::RGBA8888,
            AlphaType::Premul,
            None,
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
