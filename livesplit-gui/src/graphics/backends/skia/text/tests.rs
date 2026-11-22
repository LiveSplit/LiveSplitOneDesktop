//! Font-resource lifetime, embedded registrations and paragraph-cache isolation.
//!
//! These exercise the Skia collection's own caches and fallback managers, so
//! they reach into the native objects. Tests own their contexts and use only
//! CPU shaping. No native window, clipboard,
//! process-global font cache or installed-family assumption participates.

use crate::graphics::{
    Canvas,
    backends::skia::text::*,
    surfaces,
    text::{FontEdging, ParagraphBuilder, ParagraphStyle, TextStyle},
};

#[track_caller]
fn shape(fonts: &FontContext) {
    // Logical-pixel dimensions are large enough for a nonempty shaped paragraph;
    // cache behavior must not depend on the current application theme or DPI.
    const FONT_SIZE: f32 = 18.0;
    const WIDTH: f32 = 240.0;
    let mut text_style = TextStyle::new();
    text_style.set_font_families(&["Fira Sans"]);
    text_style.set_font_size(FONT_SIZE);
    let mut paragraph_style = ParagraphStyle::new();
    paragraph_style.set_text_style(&text_style);
    let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
    builder.add_text("fixture paragraph cache");
    let mut paragraph = builder.build();
    paragraph.layout(WIDTH);
    assert!(paragraph.height() > 0.0);
}

#[test]
fn line_edges_are_queried_only_for_requested_lines_in_each_preparation() {
    let fonts = FontContext::new(FontMgr::new());
    let mut style = TextStyle::new();
    style.set_font_size(18.0);
    let mut paragraph_style = ParagraphStyle::new();
    paragraph_style.set_text_style(&style);
    const LINES: usize = 1_000;
    let text = "x\r\n".repeat(LINES);
    for _ in 0..2 {
        let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
        builder.add_text(&text);
        let mut paragraph = builder.build();
        paragraph.layout(200.0);
        let right = paragraph.visible_line_right(0).unwrap();
        assert_eq!(paragraph.visible_line_right(0), Some(right));
        assert_eq!(paragraph.2.len(), 1, "a caret must not query every line");
        paragraph.visible_line_right(LINES - 1).unwrap();
        assert_eq!(paragraph.2.len(), 2);
        paragraph.layout(100.0);
        assert!(paragraph.2.len() == 0);
    }
}

#[test]
fn construction_retains_supplied_manager_without_initializing_typography() {
    // An intentionally empty manager permits enumeration but cannot decode
    // embedded assets. Family-only consumers must not initialize typography.
    let fonts = FontContext::new(FontMgr::empty());
    assert_eq!(fonts.manager().family_names().count(), 0);
    assert!(fonts.0.collection.get().is_none());
    let reader = fonts.clone();
    drop(fonts);
    assert_eq!(reader.manager().family_names().count(), 0);
    assert!(reader.0.collection.get().is_none());
}

#[test]
fn clones_share_paragraph_cache_and_independent_contexts_keep_their_own_cache() {
    let fonts = FontContext::new(FontMgr::new());
    let reader = fonts.clone();
    let independent = FontContext::new(fonts.manager().clone());
    shape(&fonts);
    let mut retained_collection = fonts.collection();
    let populated_count = retained_collection.native.paragraph_cache_mut().count();
    assert!(populated_count > 0);

    assert_eq!(
        reader.collection().native.paragraph_cache_mut().count(),
        populated_count
    );

    assert_eq!(
        independent
            .collection()
            .native
            .paragraph_cache_mut()
            .count(),
        0
    );

    shape(&independent);
    let independent_count = independent
        .collection()
        .native
        .paragraph_cache_mut()
        .count();
    assert!(independent_count > 0);
    drop(fonts);

    assert_eq!(
        reader.collection().native.paragraph_cache_mut().count(),
        populated_count
    );

    reader.collection().native.paragraph_cache_mut().reset();
    assert_eq!(retained_collection.native.paragraph_cache_mut().count(), 0);

    assert_eq!(
        independent
            .collection()
            .native
            .paragraph_cache_mut()
            .count(),
        independent_count
    );

    shape(&reader);
    assert!(retained_collection.native.paragraph_cache_mut().count() > 0);
}

#[test]
fn collection_registers_embedded_families_and_retains_supplied_fallback_policy() {
    let fonts = FontContext::new(FontMgr::new());
    let mut collection = fonts.collection();
    assert!(collection.native.font_fallback_enabled());
    // One asset provider and the supplied default manager; no per-frame providers.
    assert_eq!(collection.native.font_managers_count(), 2);
    let fallback = collection
        .native
        .fallback_manager()
        .expect("the collection retains the explicitly supplied default manager");

    assert_eq!(
        fallback.family_names().collect::<Vec<_>>(),
        fonts.manager().family_names().collect::<Vec<_>>()
    );

    for (alias, data) in [("Fira Sans", TEXT_FONT), ("LiveSplit Timer", TIMER_FONT)] {
        let expected = fonts
            .manager()
            .new_from_bytes(data, None)
            .expect("bundled fixture font data is valid for the supplied decoder");
        let faces = collection
            .native
            .find_typefaces(&[alias], skia_safe::FontStyle::normal());
        assert_eq!(faces.len(), 1);
        assert_eq!(faces[0].family_name(), expected.family_name());
        assert_eq!(faces[0].count_glyphs(), expected.0.count_glyphs());
    }
}

/// Rows (first and last, inclusive) with any painted pixel after `draw` runs
/// under a transform that puts the baseline at row 350 and scales by `scale`.
#[track_caller]
fn painted_rows(scale: f32, draw: impl FnOnce(&Canvas)) -> (usize, usize) {
    const WIDTH: usize = 256;
    let mut surface = surfaces::raster_n32_premul((WIDTH as i32, 512)).unwrap();
    let canvas = surface.canvas();
    canvas.translate((16.0, 350.0));
    canvas.scale((scale, scale));
    draw(canvas);

    let pixels = surface.peek_pixels().unwrap();
    let bytes = pixels.bytes().unwrap();
    let mut rows = bytes
        .chunks_exact(pixels.row_bytes())
        .enumerate()
        .filter_map(|(y, row)| {
            row[..WIDTH * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] != 0)
                .then_some(y)
        });
    let top = rows.next().expect("the glyph must be visible");
    (top, rows.next_back().unwrap_or(top))
}

#[test]
fn painted_baseline_is_where_glyph_runs_are_painted() {
    // SkParagraph rounds a run's baseline when it builds paint data, while
    // alphabetic_baseline() keeps the unrounded value: 0.8125 versus a painted
    // 1.0 for the timer font. The timer's unit-sized labels position text by
    // `painted_baseline`, so painting at minus that value must put the glyphs
    // exactly where drawing the same shaped glyphs at the baseline does. The
    // embedded fonts have fractional metrics, so this reproduces without
    // installed fonts or a display server.
    let fonts = FontContext::new(FontMgr::new());

    for family in ["Fira Sans", "LiveSplit Timer"] {
        for text in ["0", "8", ".", "g"] {
            let mut text_style = TextStyle::new();
            text_style.set_font_families(&[family]);
            text_style.set_font_size(1.0);
            text_style.set_font_edging(FontEdging::AntiAlias);
            text_style.set_subpixel(true);
            let mut paragraph_style = ParagraphStyle::new();
            paragraph_style.set_text_style(&text_style);
            let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
            builder.push_style(&text_style);
            builder.add_text(text);
            builder.pop();
            let mut paragraph = builder.build();
            paragraph.layout(100_000.0);
            let baseline = paragraph.painted_baseline().unwrap();

            // Preserve shaped glyph IDs and font styling in the reference,
            // but discard the run origin: draw directly at the baseline.
            let mut runs = Vec::new();
            paragraph.0.visit(|_, run| {
                if let Some(run) = run {
                    runs.push((
                        run.font().clone(),
                        run.glyphs().to_vec(),
                        run.positions().to_vec(),
                    ));
                }
            });

            let mut paint = skia_safe::Paint::default();
            paint.set_anti_alias(true);
            for scale in [24.0, 63.5, 100.0] {
                let actual =
                    painted_rows(scale, |canvas| paragraph.paint(canvas, (0.0, -baseline)));
                let expected = painted_rows(scale, |canvas| {
                    for (font, glyphs, positions) in &runs {
                        canvas.native().draw_glyphs_at(
                            glyphs,
                            positions.as_slice(),
                            (0.0, 0.0),
                            font,
                            &paint,
                        );
                    }
                });

                // Allow one pixel for subpixel rasterization differences.
                assert!(
                    actual.0.abs_diff(expected.0) <= 1 && actual.1.abs_diff(expected.1) <= 1,
                    "{family} {text:?} at scale {scale}: paragraph rows {actual:?}, \
                     baseline-drawn glyph {expected:?}",
                );
            }
        }
    }
}
