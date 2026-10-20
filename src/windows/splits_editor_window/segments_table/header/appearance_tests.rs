//! Header text snapshots and live background without replacing comparison state.
//!
//! The header owns its ordinary drag/menu state. These CPU cases never dispatch
//! native clicks or publish a popup; local reference text uses the expected metrics
//! independently of the production header factories.

use crate::{
    localization::{Label, LiveLanguage, resolve},
    windows::splits_editor_window::{
        action::SplitsEditorAction,
        segments_table::{
            SegmentsTableData,
            appearance_tests::{assert_color, draw, layout, rasterize},
            header::segments_table_header,
        },
    },
};
use livesplit_gui::{
    FontContext, PopupSourceId,
    skia_safe::{FontMgr, Paint, Point, Rect},
    theme::{Appearance, FONT_SIZE_BODY, LiveAppearance},
    widgets::{
        Align, Flexible, HorizontalAlign, Insets, Padding, PopupMenuHandle, Row, TextBlockStyle,
        TextBlockWidget, VerticalAlign, Widget, WidgetEvent,
    },
    winit::cursor::CursorIcon,
};
use std::{cell::RefCell, rc::Rc};

// Minimum width of five fixed headings plus one flexible name and two comparisons.
// Using that width keeps the comparison hit-test coordinates unambiguous.
const HEADER_WIDTH: f32 = 52.0 + 180.0 + 110.0 * 3.0 + 120.0 * 2.0;
const HEADER_HEIGHT: f32 = 32.0;
const COMPARISONS: [&str; 2] = ["  authored.比較 <tag>  ", "second.comparison"];

fn reference_text(
    text: &str,
    align: HorizontalAlign,
    appearance: Appearance,
) -> Padding<SplitsEditorAction> {
    Padding::new(
        Insets::symmetric(8.0, 6.0),
        Align::new(TextBlockWidget::new(
            text,
            TextBlockStyle {
                font_size: FONT_SIZE_BODY,
                wrap: false,
                ..appearance.body_text_style()
            },
        ))
        .horizontal(align)
        .vertical(VerticalAlign::Center),
    )
}

fn reference(
    fonts: &FontContext,
    captured: Appearance,
    live: Appearance,
    lang: livesplit_core::Lang,
) -> Vec<u8> {
    let fixed = |text: &str, width, align| {
        crate::windows::splits_editor_window::layout::FixedSize::new(
            reference_text(text, align, captured),
            width,
            HEADER_HEIGHT,
        )
    };
    let mut row = Row::new()
        .spacing(0.0)
        .vertical_align(VerticalAlign::Center)
        .push(fixed(
            resolve(Label::Icon, lang),
            52.0,
            HorizontalAlign::Center,
        ))
        .push(
            Flexible::new(reference_text(
                resolve(Label::SegmentName, lang),
                HorizontalAlign::Start,
                captured,
            ))
            .grow(1.0)
            .min_width(180.0),
        )
        .push(fixed(
            resolve(Label::SplitTime, lang),
            110.0,
            HorizontalAlign::End,
        ))
        .push(fixed(
            resolve(Label::SegmentTime, lang),
            110.0,
            HorizontalAlign::End,
        ))
        .push(fixed(
            resolve(Label::BestSegment, lang),
            110.0,
            HorizontalAlign::End,
        ));
    for text in COMPARISONS {
        row = row.push(fixed(text, 120.0, HorizontalAlign::End));
    }
    let bounds = Rect::from_wh(HEADER_WIDTH, HEADER_HEIGHT);
    layout(&mut row, fonts, bounds);
    rasterize(|canvas| {
        let mut background = Paint::default();
        background.set_anti_alias(true);
        background.set_color(live.dark_row_color());
        canvas.draw_rect(bounds, &background);
        row.draw(canvas, fonts, false)
            .expect("the independent heading row draws");
    })
}

#[test]
fn header_captures_text_but_paints_live_owner_without_resetting_drag_or_menu_targets() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(livesplit_core::Lang::Japanese);
    let data = SegmentsTableData {
        comparison_names: COMPARISONS.map(str::to_owned).to_vec(),
        rows: Vec::new(),
    };
    let target = Rc::new(RefCell::new(Some("unchanged.target".to_owned())));
    let build = |reader| {
        segments_table_header(
            &data,
            PopupMenuHandle::new(Vec::new()),
            PopupSourceId::new(),
            target.clone(),
            language.reader(),
            reader,
            &livesplit_gui::PopupCommandQueue::new().producer(),
        )
    };
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let mut other = LiveAppearance::new(Appearance::Light);
    let mut header = build(owner.reader());
    let mut independent = build(other.reader());
    let bounds = Rect::from_wh(HEADER_WIDTH, HEADER_HEIGHT);
    layout(&mut header, &fonts, bounds);
    layout(&mut independent, &fonts, bounds);
    let measure = header
        .measure(&fonts, HEADER_WIDTH)
        .expect("the real header measures");
    assert_eq!(
        (measure.width, measure.height),
        (HEADER_WIDTH, HEADER_HEIGHT)
    );
    let independent_pixels = draw(&mut independent, &fonts);
    let start = Point::new(563.0, 16.0);
    assert_eq!(header.comparison_index_at_position(start), Some(0));
    let update = header.handle_event(WidgetEvent::PointerPosition { position: start });
    assert!(update.message.is_none());
    assert_eq!(header.cursor_icon(), CursorIcon::Pointer);
    // Keep an in-flight drag while publishing; no native event/window is needed
    // to verify that painting cannot reset or reinterpret this retained state.
    header.pointer_down = true;
    header.pressed_comparison = Some(0);
    header.drag_start_position = Some(start);
    header.drag_origin = Some(0);
    for appearance in [
        Appearance::Dark,
        Appearance::Light,
        Appearance::Dark,
        Appearance::Light,
    ] {
        owner.set(appearance);
        assert_eq!(
            draw(&mut header, &fonts),
            reference(&fonts, Appearance::Dark, appearance, language.get())
        );
        assert!(header.pointer_down);
        assert_eq!(header.pressed_comparison, Some(0));
        assert_eq!(header.drag_start_position, Some(start));
        assert_eq!(header.drag_origin, Some(0));
        assert_eq!(header.hovered_comparison, Some(0));
        assert_eq!(header.cursor_icon(), CursorIcon::Grabbing);
        assert_eq!(header.rect, bounds);
        assert_eq!(
            header.frame_request(),
            livesplit_gui::FrameRequest::default()
        );
        assert_eq!(target.borrow().as_deref(), Some("unchanged.target"));
        assert_eq!(draw(&mut independent, &fonts), independent_pixels);
        let mut rebuilt = build(owner.reader());
        layout(&mut rebuilt, &fonts, bounds);
        assert_eq!(
            draw(&mut rebuilt, &fonts),
            reference(&fonts, appearance, appearance, language.get())
        );
    }
    let retained = draw(&mut header, &fonts);
    drop(owner);
    other.set(Appearance::Dark);
    assert_eq!(draw(&mut header, &fonts), retained);
    let independent_pixels = draw(&mut independent, &fonts);
    assert_color(
        &independent_pixels,
        (1, 1),
        Appearance::Dark.dark_row_color(),
    );
    assert_eq!(
        independent_pixels,
        reference(&fonts, Appearance::Light, Appearance::Dark, language.get())
    );
}
