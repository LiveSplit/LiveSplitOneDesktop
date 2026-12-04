//! Header text snapshots and live background without replacing comparison state.
//!
//! The header owns its ordinary drag/menu state. These CPU cases never dispatch
//! native clicks or publish a popup; local reference text uses the expected metrics
//! independently of the production header factories.

use crate::{
    localization::{Label, LiveLanguage, resolve},
    ui::{
        editor_controls::fixed_size::FixedSize,
        windows::editors::splits::{
            segments::table::{
                SegmentsTableData, TimeColumns,
                appearance_tests::{assert_color, draw, layout, rasterize},
                header::segments_table_header,
                row_height,
            },
            shell::{
                action::SplitsEditorAction,
                style::{PANEL_SCROLLBAR_LANE_WIDTH, segment_cell_input_style},
            },
        },
    },
};
use livesplit_core::Lang;
use livesplit_gui::{
    FontContext, FrameRequest, PopupCommandQueue, PopupSourceId,
    graphics::{Paint, Point, Rect, text::FontMgr},
    input::CursorIcon,
    text_input::{TextInput, TextInputCaption, TextInputContent, measure_text_input_height},
    theme::{Appearance, FONT_SIZE_BODY, LiveAppearance, TextScale},
    widgets::{
        Align, Event, Flexible, HorizontalAlign, Insets, Padding, PopupMenuHandle, Row, TextBlock,
        TextBlockStyle, VerticalAlign, Widget,
    },
};
use std::{cell::RefCell, rc::Rc};

// Reference geometry for the icon, flexible name and three timing columns.
const NAME_MIN_WIDTH: f32 = 140.0;
const FIRST_COMPARISON_X: f32 = 52.0 + NAME_MIN_WIDTH + 110.0 * 3.0;
const COLUMNS_WIDTH: f32 = FIRST_COMPARISON_X + 120.0 * 2.0;
// The header also spans the trailing inset under the vertical scrollbar.
const HEADER_WIDTH: f32 = COLUMNS_WIDTH + PANEL_SCROLLBAR_LANE_WIDTH;
const HEADER_HEIGHT: f32 = 32.0;
const COMPARISONS: [&str; 2] = ["  authored.比較 <tag>  ", "second.comparison"];

fn reference_text(
    text: &str,
    align: HorizontalAlign,
    appearance: Appearance,
) -> Padding<SplitsEditorAction> {
    Padding::new(
        Insets::symmetric(8.0, 6.0),
        Align::new(TextBlock::new(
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
        FixedSize::new(reference_text(text, align, captured), width, HEADER_HEIGHT)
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
            .min_width(NAME_MIN_WIDTH),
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
    layout(&mut row, fonts, Rect::from_wh(COLUMNS_WIDTH, HEADER_HEIGHT));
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
    let language = LiveLanguage::new(Lang::Japanese);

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
            &PopupCommandQueue::new().producer(),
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
    let start = Point::new(FIRST_COMPARISON_X + 1.0, HEADER_HEIGHT / 2.0);
    assert_eq!(header.comparison_index_at_position(start), Some(0));
    let update = header.handle_event(Event::PointerPosition { position: start });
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
        assert_eq!(header.frame_request(), FrameRequest::default());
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

#[test]
fn comparison_headings_are_hit_where_they_are_laid_out_in_a_wide_table() {
    // A table wider than its columns grows the name column, which moves the
    // comparisons right; they used to be hit as if the name column kept its
    // minimum width, so drags and menus picked the wrong comparison.
    const EXTRA: f32 = 100.0;
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::English);
    let appearance = LiveAppearance::new(Appearance::Dark);
    let data = SegmentsTableData {
        comparison_names: COMPARISONS.map(str::to_owned).to_vec(),
        rows: Vec::new(),
    };
    let mut header = segments_table_header(
        &data,
        PopupMenuHandle::new(Vec::new()),
        PopupSourceId::new(),
        Rc::new(RefCell::new(None)),
        language.reader(),
        appearance.reader(),
        &PopupCommandQueue::new().producer(),
    );
    layout(
        &mut header,
        &fonts,
        Rect::from_wh(HEADER_WIDTH + EXTRA, HEADER_HEIGHT),
    );

    let first = FIRST_COMPARISON_X + EXTRA;
    let hit = |x: f32| header.comparison_index_at_position(Point::new(x, HEADER_HEIGHT / 2.0));
    assert_eq!(hit(first - 1.0), None, "best segment heading");
    assert_eq!(hit(first + 1.0), Some(0));
    assert_eq!(hit(first + 121.0), Some(1));
    assert_eq!(hit(first + 239.0), Some(1));
    assert_eq!(
        hit(first + 241.0),
        None,
        "trailing inset under the scrollbar"
    );
}

#[test]
fn enlarged_translated_headings_grow_without_letting_an_authored_name_consume_the_table() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::Japanese);
    let measure = |factor, comparison: String| {
        let appearance =
            LiveAppearance::new(Appearance::Dark.with_text_scale(TextScale::new(factor).unwrap()));
        let data = SegmentsTableData {
            comparison_names: vec![comparison],
            rows: Vec::new(),
        };
        let mut header = segments_table_header(
            &data,
            PopupMenuHandle::new(Vec::new()),
            PopupSourceId::new(),
            Rc::new(RefCell::new(None)),
            language.reader(),
            appearance.reader(),
            &PopupCommandQueue::new().producer(),
        );
        header.measure(&fonts, HEADER_WIDTH).unwrap().height
    };
    let normal = measure(1.0, "A".into());
    let enlarged = measure(2.25, "A".into());
    assert_eq!(normal, HEADER_HEIGHT);
    assert!(enlarged > normal);
    assert_eq!(measure(2.25, "長い比較名\n".repeat(200)), enlarged);
}

#[test]
fn hour_long_times_fit_the_enlarged_numeric_columns() {
    let fonts = FontContext::new(FontMgr::new());
    let time = "1:23:45.67";
    // Let the real editor shaper wrap at the cell's width. A second line
    // means the ordinary single-line field would have hidden some digits.
    let probe = TextInput::new(time.into(), true);
    let single = TextInput::new(time.into(), false);
    for factor in [1.0, 1.25, 2.25, 3.0] {
        let appearance = Appearance::Dark.with_text_scale(TextScale::new(factor).unwrap());
        let style = segment_cell_input_style(TextInputContent::Number, appearance);
        let columns = TimeColumns::new(appearance);
        for width in [columns.time, columns.comparison] {
            let measure = |input| {
                measure_text_input_height(&fonts, input, &style, TextInputCaption::None, width)
            };
            assert_eq!(
                measure(&probe),
                measure(&single),
                "time at {factor}×, width {width}"
            );
            assert!(measure(&single) <= row_height(appearance));
        }
    }
}
