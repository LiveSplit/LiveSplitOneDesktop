//! CPU coverage for live decorative icon colors and independent appearance owners.
//!
//! Icons have no text or native resources; an empty font manager satisfies the
//! widget contract. Tests retain real enabled/appearance handles without globals,
//! windows or editor workflows, keeping geometry and reference painting identical.

use crate::windows::layout_editor_window::view::*;
use livesplit_gui::{
    skia_safe::{AlphaType, Color, ColorType, FontMgr, ImageInfo, surfaces},
    theme::LiveAppearance,
};

// Five logical pixels of transparent margin expose the entire absolute stroke.
const MARGIN: f32 = 5.0;
const SIDE: i32 = ACTION_ICON_SIZE as i32 + 2 * MARGIN as i32;
// Packed RGBA readback avoids native N32 byte order and padding.
const PIXEL_BYTES: usize = 4;
const ROW_BYTES: usize = SIDE as usize * PIXEL_BYTES;

fn rasterize(icon: &mut impl Widget<LayoutEditorAction>, fonts: &FontContext) -> Vec<u8> {
    let mut surface = surfaces::raster_n32_premul((SIDE, SIDE))
        .expect("the small CPU icon surface can be allocated");
    surface.canvas().clear(Color::TRANSPARENT);
    icon.layout(
        fonts,
        Rect::from_xywh(MARGIN, MARGIN, ACTION_ICON_SIZE, ACTION_ICON_SIZE),
    )
    .expect("the icon lays out without fonts");
    icon.draw(surface.canvas(), fonts, false)
        .expect("the icon draws on a CPU surface");
    let mut pixels = vec![0; ROW_BYTES * SIDE as usize];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new((SIDE, SIDE), ColorType::RGBA8888, AlphaType::Premul, None),
        &mut pixels,
        ROW_BYTES,
        (0, 0),
    ));
    pixels
}

#[test]
fn action_icons_follow_only_their_live_reader_and_current_enabled_state() {
    let fonts = FontContext::new(FontMgr::empty());
    let expected = |appearance: Appearance, enabled| {
        let mut reference = IconWidget::from_definition(&TRASH_ICON)
            .expect("the static trash icon has valid geometry")
            .with_style(IconStyle {
                size: ACTION_ICON_SIZE,
                color: if enabled {
                    appearance.text_color()
                } else {
                    appearance.button_disabled_text_color()
                },
                stroke_width: ACTION_ICON_STROKE_WIDTH,
                absolute_stroke_width: true,
            });
        rasterize(&mut reference, &fonts)
    };

    let mut owner = LiveAppearance::new(Appearance::Dark);
    let mut other = LiveAppearance::new(Appearance::Dark);
    let enabled = ButtonEnabledHandle::new(false);
    let mut icon = ActionIcon::new(&TRASH_ICON, Some(enabled.clone()), owner.reader());
    let mut independent = ActionIcon::new(&TRASH_ICON, None, other.reader());

    for appearance in [
        Appearance::Dark,
        Appearance::Light,
        Appearance::Dark,
        Appearance::Light,
    ] {
        owner.set(appearance);

        for state in [false, true] {
            enabled.set(state);
            assert_eq!(rasterize(&mut icon, &fonts), expected(appearance, state));
            assert_eq!(
                rasterize(&mut independent, &fonts),
                expected(Appearance::Dark, true)
            );
        }

        let mut fresh = ActionIcon::new(&TRASH_ICON, None, owner.reader());
        assert_eq!(rasterize(&mut fresh, &fonts), expected(appearance, true));
    }

    drop(owner);
    other.set(Appearance::Light);
    enabled.set(false);
    assert_eq!(
        rasterize(&mut icon, &fonts),
        expected(Appearance::Light, false)
    );
    assert_eq!(
        rasterize(&mut independent, &fonts),
        expected(Appearance::Light, true)
    );
}
