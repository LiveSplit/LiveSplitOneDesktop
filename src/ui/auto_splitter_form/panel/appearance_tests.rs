//! CPU baselines for captured settings labels and disclosure style contracts.
//!
//! These fixtures own fonts and bounded raster storage, not runtime bindings or
//! native tooltips. Independent text widgets keep the expected wrapping, font
//! hierarchy and top inset; no process preference is published.
//! Disclosure chrome inherits ordinary button focus metrics, pinned by theme tests.

use crate::ui::{
    auto_splitter_form::tests::FormAction,
    auto_splitter_form::{
        panel::{
            auto_splitter_setting_collapsible_body_indent, build_auto_splitter_setting_label,
            build_auto_splitter_setting_title_header,
        },
        style::auto_splitter_setting_section_style,
    },
};
use livesplit_gui::{
    FontContext, PopupCommandQueue,
    graphics::{AlphaType, Color, ColorType, ImageInfo, surfaces, text::FontMgr},
    theme::{Appearance, FONT_SIZE_BODY, FONT_SIZE_CONTROL, FONT_SIZE_MENU, FONT_SIZE_TEXT_BOX},
    widgets::{Column, Insets, Padding, RenderState, TextBlock, TextBlockStyle, Widget},
};

// Wide enough for authored text and tall enough for the largest heading token.
const WIDTH: i32 = 600;
const HEIGHT: i32 = 100;
const ROW_BYTES: usize = WIDTH as usize * 4;

fn paint(widget: &mut impl Widget<FormAction>, fonts: &FontContext) -> Vec<u8> {
    let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT))
        .expect("the bounded label CPU surface allocates");
    surface.canvas().clear(Color::TRANSPARENT);
    widget
        .render(
            surface.canvas(),
            fonts,
            WIDTH as f32,
            HEIGHT as f32,
            RenderState::default(),
        )
        .expect("the label renders without native resources");
    let mut pixels = vec![0; ROW_BYTES * HEIGHT as usize];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new((WIDTH, HEIGHT), ColorType::RGBA8888, AlphaType::Premul),
        &mut pixels,
        ROW_BYTES,
        (0, 0),
    ));
    pixels
}

#[test]
fn settings_labels_keep_their_metrics_and_disclosures_share_button_focus_style() {
    let fonts = FontContext::new(FontMgr::new());
    const AUTHORED: &str = "  module: <tag> 選択  ";

    for appearance in [Appearance::Dark, Appearance::Light] {
        let mut actual = build_auto_splitter_setting_label(
            AUTHORED,
            Some("module.help"),
            appearance,
            &PopupCommandQueue::new().producer(),
        );

        let mut reference = Column::new().push(TextBlock::new(
            AUTHORED,
            TextBlockStyle {
                wrap: true,
                ..appearance.body_text_style()
            },
        ));
        assert_eq!(paint(&mut actual, &fonts), paint(&mut reference, &fonts));

        for (level, size) in [
            (0, FONT_SIZE_TEXT_BOX),
            (1, FONT_SIZE_MENU),
            (2, FONT_SIZE_CONTROL),
            (3, FONT_SIZE_BODY),
            (u32::MAX, FONT_SIZE_BODY),
        ] {
            let mut actual = build_auto_splitter_setting_title_header(
                AUTHORED,
                None,
                level,
                appearance,
                &PopupCommandQueue::new().producer(),
            );

            let mut reference = Padding::new(
                Insets {
                    top: if level == 0 { 4.0 } else { 0.0 },
                    ..Insets::default()
                },
                Column::new().push(TextBlock::new(
                    AUTHORED,
                    TextBlockStyle {
                        wrap: true,
                        ..appearance.heading_text_style(size)
                    },
                )),
            );

            assert_eq!(paint(&mut actual, &fonts), paint(&mut reference, &fonts));
        }

        let section = auto_splitter_setting_section_style(appearance);
        let button = &section.button_style;

        assert_eq!(
            [
                button.min_width,
                button.min_height,
                button.padding_x,
                button.padding_y,
                button.border_width,
                button.border_radius
            ],
            [
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                appearance.button_style().border_radius
            ]
        );

        assert_eq!(
            [
                button.colors.fill_top,
                button.colors.fill_bottom,
                button.colors.disabled_fill_top,
                button.colors.disabled_fill_bottom,
                button.colors.border
            ],
            [Color::TRANSPARENT; 5]
        );

        assert_eq!(
            [
                button.colors.hover_fill_top,
                button.colors.hover_fill_bottom
            ],
            [appearance.light_row_color(); 2]
        );

        assert_eq!(
            [
                button.colors.pressed_fill_top,
                button.colors.pressed_fill_bottom
            ],
            [appearance.hover_row_color(); 2]
        );

        let base = appearance.button_style();

        assert_eq!(
            [button.font_size, button.focused_border_width],
            [base.font_size, base.focused_border_width]
        );

        assert_eq!(
            [
                button.colors.text,
                button.colors.disabled_text,
                button.colors.focused_border
            ],
            [
                base.colors.text,
                base.colors.disabled_text,
                base.colors.focused_border
            ]
        );

        assert_eq!(button.font_families, base.font_families);
        assert_eq!(section.icon_style.color, appearance.text_color());

        assert_eq!(
            [
                section.icon_style.size,
                section.icon_style.stroke_width,
                section.header_spacing
            ],
            [16.0, 2.5, 8.0]
        );

        assert!(section.icon_style.absolute_stroke_width);

        assert_eq!(
            [
                section.content_padding.left,
                section.content_padding.top,
                section.content_padding.right,
                section.content_padding.bottom
            ],
            [0.0, 8.0, 0.0, 4.0]
        );

        assert_eq!(
            auto_splitter_setting_collapsible_body_indent(&auto_splitter_setting_section_style(
                appearance
            )),
            24.0
        );
    }
}
