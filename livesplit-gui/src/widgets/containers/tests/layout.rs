//! Windowless geometry, cache reuse and measurement-failure coverage.
//!
//! Local probes expose content/flex changes and received layout rectangles without
//! text, input routing or native windows. Geometry comparisons use cold layouts
//! as well as explicit placement expectations; cache hits must lend the same
//! storage. No process allocator or mutable global instrumentation is needed.

use crate::{
    FontContext, GuiResult,
    appearance::theme::Appearance,
    graphics::{AlphaType, Canvas, Color, ColorType, ImageInfo, Rect, surfaces, text::FontMgr},
    widgets::{
        Event, FlexProperties, Measure, Update, Widget, WrapLayoutStyle,
        containers::{
            Column, Row, ScrollViewport, Table, TableColumn, VerticalAlign, Wrap,
            flex::layout::{FlexKind, FlexLayoutCache, compute_flex_child_rects},
            form_table::layout::{TableLayoutCache, compute_table_layout},
            layout::{
                child_measurement::{ChildMeasurement, child_measurements_match},
                geometry::inset_rect,
            },
        },
    },
};
use std::{array, cell::Cell, io, rc::Rc, slice};

// Logical pixels: asymmetric child sizes, a nonzero origin and narrow width
// expose column spacing, row shrink and wrapping without depending on text.
const CHILD_WIDTH: f32 = 36.0;
const CHILD_HEIGHT: f32 = 12.0;
const HEIGHT_STEP: f32 = 6.0;
const SPACING: f32 = 3.0;
const REPEATED_HITS: usize = 4;
// CPU surface dimensions and packed RGBA stride fit both rows inside the fixture.
const SURFACE_SIDE: i32 = 256;
const RGBA_BYTES: usize = 4;

#[test]
fn stretch_rows_measure_natural_height_before_stretching_children() {
    let fonts = FontContext::new(FontMgr::new());
    let short = Probe::new(0);
    let tall = Probe::new(1);
    let mut row = Row::new()
        .vertical_align(VerticalAlign::Stretch)
        .push(short.clone())
        .push(tall.clone());
    let measure = row.measure(&fonts, bounds().width()).unwrap();

    assert_eq!(measure.height, CHILD_HEIGHT + HEIGHT_STEP);

    row.layout(&fonts, Rect::from_wh(bounds().width(), measure.height))
        .unwrap();

    assert_eq!(short.placed.get().height(), measure.height);
    assert_eq!(tall.placed.get().height(), measure.height);
}

#[test]
fn fixed_scroll_viewport_excludes_the_external_gap_from_its_width() {
    let fonts = FontContext::new(FontMgr::new());
    let style = Appearance::Dark.panel_style();
    let mut filling = ScrollViewport::new(style.clone(), Probe::new(0));
    let mut compact = ScrollViewport::new(style, Probe::new(0))
        .fixed_width_with_external_scrollbar(CHILD_WIDTH, SPACING);

    for available in [SURFACE_SIDE as f32, SURFACE_SIDE as f32 * 2.0] {
        assert_eq!(filling.measure(&fonts, available).unwrap().width, available);

        assert_eq!(
            compact.measure(&fonts, available).unwrap().width,
            CHILD_WIDTH
        );
    }
}

#[derive(Clone, Copy)]
struct Input {
    size: Measure,
    flex: FlexProperties,
    fail: bool,
}

#[derive(Clone)]
struct Probe {
    input: Rc<Cell<Input>>,
    placed: Rc<Cell<Rect>>,
    draws: Rc<Cell<usize>>,
}

impl Probe {
    fn new(index: usize) -> Self {
        Self {
            input: Rc::new(Cell::new(Input {
                size: Measure {
                    width: CHILD_WIDTH,
                    height: CHILD_HEIGHT + HEIGHT_STEP * index as f32,
                },
                flex: FlexProperties::default(),
                fail: false,
            })),
            placed: Rc::new(Cell::new(Rect::new_empty())),
            draws: Rc::new(Cell::new(0)),
        }
    }

    fn change(&self, change: impl FnOnce(&mut Input)) {
        let mut input = self.input.get();
        change(&mut input);
        self.input.set(input);
    }
}

impl Widget for Probe {
    fn handle_event(&mut self, _: Event<'_>) -> Update<()> {
        Update::none()
    }

    fn flex_properties(&self) -> FlexProperties {
        self.input.get().flex
    }

    fn measure(&mut self, _: &FontContext, available_width: f32) -> GuiResult<Measure> {
        let input = self.input.get();

        if input.fail {
            return Err(io::Error::other("injected measurement failure").into());
        }

        Ok(Measure {
            width: input.size.width.min(available_width),
            // Reflow at narrow widths makes reuse of the recorded available
            // width significant, rather than merely comparing fixed sizes.
            height: if available_width < input.size.width {
                input.size.height * 2.0
            } else {
                input.size.height
            },
        })
    }

    fn layout(&mut self, _: &FontContext, rect: Rect) -> GuiResult<()> {
        self.placed.set(rect);
        Ok(())
    }

    fn draw(&mut self, _: &Canvas, _: &FontContext, _: bool) -> GuiResult<()> {
        self.draws.set(self.draws.get() + 1);
        Ok(())
    }
}

fn bounds() -> Rect {
    Rect::from_xywh(7.0, 11.0, 128.0, 180.0)
}

fn children(probes: &[Probe]) -> Vec<Box<dyn Widget>> {
    probes
        .iter()
        .map(|probe| Box::new(probe.clone()) as _)
        .collect()
}

fn kinds() -> [FlexKind; 3] {
    [
        FlexKind::Column { spacing: SPACING },
        FlexKind::Row {
            spacing: SPACING,
            vertical_align: VerticalAlign::Center,
        },
        FlexKind::Wrap {
            style: WrapLayoutStyle {
                space_evenly: false,
                column_gap: SPACING,
                row_gap: HEIGHT_STEP,
            },
        },
    ]
}

#[test]
fn flex_hits_borrow_geometry_and_changes_match_cold_layouts() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());

    for kind in kinds() {
        let probes = array::from_fn::<_, 4, _>(Probe::new);
        let mut children = children(&probes);
        let mut cache = FlexLayoutCache::default();
        let first = compute_flex_child_rects(&mut cache, &mut children, &fonts, bounds(), kind)?;
        let pointer = first.as_ptr();
        let expected = first.to_vec();

        for _ in 0..REPEATED_HITS {
            let hit = compute_flex_child_rects(&mut cache, &mut children, &fonts, bounds(), kind)?;
            assert_eq!(hit, expected);
            assert_eq!(hit.as_ptr(), pointer, "a cache hit must lend its geometry");
        }

        probes[0].change(|input| input.size.height += CHILD_HEIGHT);
        probes[1].change(|input| input.flex.min_width = Some(CHILD_WIDTH * 2.0));
        let changed =
            compute_flex_child_rects(&mut cache, &mut children, &fonts, bounds(), kind)?.to_vec();
        assert_ne!(changed, expected);
        let mut cold = FlexLayoutCache::default();

        assert_eq!(
            changed,
            compute_flex_child_rects(&mut cold, &mut children, &fonts, bounds(), kind)?
        );

        // The same cache must notice a new origin/width and layout kind.
        let resized = Rect::from_xywh(11.0, 7.0, CHILD_WIDTH * 2.0, bounds().height());

        for changed_kind in kinds() {
            let actual =
                compute_flex_child_rects(&mut cache, &mut children, &fonts, resized, changed_kind)?
                    .to_vec();

            assert_eq!(
                actual,
                compute_flex_child_rects(
                    &mut FlexLayoutCache::default(),
                    &mut children,
                    &fonts,
                    resized,
                    changed_kind
                )?
            );
        }

        children.clear();
        assert!(
            compute_flex_child_rects(&mut cache, &mut children, &fonts, bounds(), kind)?.is_empty()
        );
    }

    Ok(())
}

#[test]
fn table_hits_lend_both_geometry_slices_and_refresh_sizes_and_style() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());
    let probes = array::from_fn::<_, 4, _>(Probe::new);
    let mut children = children(&probes);
    let mut cache = TableLayoutCache::default();
    let mut style = Appearance::Dark.table_style();
    let (rows, cells) = compute_table_layout(&mut cache, &mut children, &fonts, bounds(), &style)?;
    let pointers = (rows.as_ptr(), cells.as_ptr());
    let expected = (rows.to_vec(), cells.to_vec());

    for _ in 0..REPEATED_HITS {
        let (rows, cells) =
            compute_table_layout(&mut cache, &mut children, &fonts, bounds(), &style)?;

        assert_eq!(
            (rows, cells),
            (expected.0.as_slice(), expected.1.as_slice())
        );

        assert_eq!((rows.as_ptr(), cells.as_ptr()), pointers);
    }

    probes[0].change(|input| input.size.height += bounds().height());
    style.constrained_column = TableColumn::Right(CHILD_WIDTH);
    style.left_cell_padding.top += HEIGHT_STEP;
    let resized = Rect::from_xywh(11.0, 7.0, CHILD_WIDTH * 2.0, bounds().height());
    let (rows, cells) = compute_table_layout(&mut cache, &mut children, &fonts, resized, &style)?;
    let actual = (rows.to_vec(), cells.to_vec());
    assert_ne!(actual, expected);
    let mut cold = TableLayoutCache::default();
    let (rows, cells) = compute_table_layout(&mut cold, &mut children, &fonts, resized, &style)?;
    assert_eq!((actual.0.as_slice(), actual.1.as_slice()), (rows, cells));
    assert_eq!(cache.row_rects(), actual.0);
    children.clear();
    let (rows, cells) = compute_table_layout(&mut cache, &mut children, &fonts, resized, &style)?;
    assert!(rows.is_empty() && cells.is_empty());
    assert!(cache.row_rects().is_empty());
    Ok(())
}

#[test]
fn measurement_errors_propagate_on_hits_and_misses_then_allow_retry() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());
    let probes = [Probe::new(0), Probe::new(1)];
    let mut children = children(&probes);
    let mut flex = FlexLayoutCache::default();
    let mut table = TableLayoutCache::default();
    let style = Appearance::Dark.table_style();
    let kind = FlexKind::Column { spacing: SPACING };
    compute_flex_child_rects(&mut flex, &mut children, &fonts, bounds(), kind)?;
    let rows = compute_table_layout(&mut table, &mut children, &fonts, bounds(), &style)?
        .0
        .to_vec();
    probes[1].change(|input| input.fail = true);
    let resized = Rect::from_xywh(0.0, 0.0, CHILD_WIDTH, bounds().height());

    for rect in [bounds(), resized] {
        assert!(compute_flex_child_rects(&mut flex, &mut children, &fonts, rect, kind).is_err());
        assert!(compute_table_layout(&mut table, &mut children, &fonts, rect, &style).is_err());

        assert_eq!(
            table.row_rects(),
            rows,
            "failed layout must keep the last painted rows"
        );
    }

    probes[1].change(|input| {
        input.fail = false;
        input.size.height += CHILD_HEIGHT;
    });
    let rects = compute_flex_child_rects(&mut flex, &mut children, &fonts, resized, kind)?.to_vec();

    assert_eq!(
        rects,
        compute_flex_child_rects(
            &mut FlexLayoutCache::default(),
            &mut children,
            &fonts,
            resized,
            kind
        )?
    );

    let (rows, cells) = compute_table_layout(&mut table, &mut children, &fonts, resized, &style)?;
    assert!(!rows.is_empty() && cells.len() == children.len());
    Ok(())
}

#[test]
fn shared_validation_preserves_signed_zero_and_nan_payload_comparisons() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());
    let probe = Probe::new(0);
    let mut children = children(slice::from_ref(&probe));

    for height in [
        0.0,
        -0.0,
        f32::from_bits(0x7fc0_0001),
        f32::from_bits(0x7fc0_0002),
    ] {
        probe.change(|input| input.size.height = height);
        let cached = [ChildMeasurement::new(CHILD_WIDTH, probe.input.get().size)];
        assert!(child_measurements_match(&cached, &mut children, &fonts)?);
        probe.change(|input| input.size.height = f32::from_bits(height.to_bits() ^ 1));
        assert!(!child_measurements_match(&cached, &mut children, &fonts)?);
        assert!(!child_measurements_match::<()>(&cached, &mut [], &fonts)?);
    }

    Ok(())
}

#[test]
fn flex_cache_notices_each_placement_input_independently() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());
    let probes = [Probe::new(0), Probe::new(1)];
    let mut children = children(&probes);
    let mut cache = FlexLayoutCache::default();
    let original = FlexKind::Column { spacing: 0.0 };
    let spaced = FlexKind::Column { spacing: SPACING };
    let first = compute_flex_child_rects(&mut cache, &mut children, &fonts, bounds(), original)?;
    let second_top = first[1].top;
    // Change one input per call: another change must not hide a missing key.
    let rects = compute_flex_child_rects(&mut cache, &mut children, &fonts, bounds(), spaced)?;
    assert_eq!(rects[1].top, second_top + SPACING);

    let moved = Rect::from_xywh(
        bounds().left + SPACING,
        bounds().top,
        bounds().width(),
        bounds().height(),
    );

    let rects = compute_flex_child_rects(&mut cache, &mut children, &fonts, moved, spaced)?;
    assert_eq!(rects[0].left, moved.left);
    probes[0].change(|input| input.flex.min_height = Some(CHILD_HEIGHT * 2.0));
    let rects = compute_flex_child_rects(&mut cache, &mut children, &fonts, moved, spaced)?;
    assert_eq!(rects[0].height(), CHILD_HEIGHT * 2.0);
    assert_eq!(rects[1].top, moved.top + CHILD_HEIGHT * 2.0 + SPACING);
    probes[0].change(|input| input.size.height = CHILD_HEIGHT * 3.0);
    let rects = compute_flex_child_rects(&mut cache, &mut children, &fonts, moved, spaced)?;
    assert_eq!(rects[0].height(), CHILD_HEIGHT * 3.0);
    children.pop();

    assert_eq!(
        compute_flex_child_rects(&mut cache, &mut children, &fonts, moved, spaced)?.len(),
        1
    );

    Ok(())
}

#[test]
fn table_cache_notices_each_style_bounds_and_content_change_independently() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());
    let probes = array::from_fn::<_, 4, _>(Probe::new);
    let mut children = children(&probes);
    let mut cache = TableLayoutCache::default();
    let mut style = Appearance::Dark.table_style();
    style.constrained_column = TableColumn::Right(CHILD_WIDTH + HEIGHT_STEP);
    let original_height =
        compute_table_layout(&mut cache, &mut children, &fonts, bounds(), &style)?.0[0].height();
    style.min_row_height = original_height + HEIGHT_STEP;
    let (rows, _) = compute_table_layout(&mut cache, &mut children, &fonts, bounds(), &style)?;
    assert_eq!(rows[0].height(), style.min_row_height);
    style.constrained_column = TableColumn::Right(CHILD_WIDTH);
    let (_, cells) = compute_table_layout(&mut cache, &mut children, &fonts, bounds(), &style)?;
    assert_eq!(cells[1].width(), CHILD_WIDTH);

    let moved = Rect::from_xywh(
        bounds().left,
        bounds().top + SPACING,
        bounds().width(),
        bounds().height(),
    );

    let (rows, _) = compute_table_layout(&mut cache, &mut children, &fonts, moved, &style)?;
    assert_eq!(rows[0].top, moved.top);
    let previous_height = rows[0].height();
    probes[0].change(|input| input.size.height += bounds().height());
    let (rows, _) = compute_table_layout(&mut cache, &mut children, &fonts, moved, &style)?;
    assert!(rows[0].height() > previous_height);
    // Keep a complete label/value pair when removing a row.
    children.truncate(2);
    let (rows, cells) = compute_table_layout(&mut cache, &mut children, &fonts, moved, &style)?;
    assert_eq!((rows.len(), cells.len()), (1, 2));
    Ok(())
}

#[test]
fn containers_deliver_cached_geometry_and_table_draws_current_rows() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());

    for mut container in [
        Box::new(Column::new().spacing(SPACING)) as Box<dyn Widget>,
        Box::new(Row::new().spacing(SPACING)),
        Box::new(Wrap::new(WrapLayoutStyle {
            space_evenly: false,
            column_gap: SPACING,
            row_gap: HEIGHT_STEP,
        })),
    ] {
        // Empty containers must accept a borrowed empty result as well.
        container.layout(&fonts, bounds())?;
    }

    let probes = array::from_fn::<_, 4, _>(Probe::new);
    let mut column = Column::new().spacing(SPACING);

    for probe in &probes {
        column = column.push(probe.clone());
    }

    let mut y = bounds().top;

    for _ in 0..REPEATED_HITS {
        column.layout(&fonts, bounds())?;

        for probe in &probes {
            let height = probe.input.get().size.height;

            assert_eq!(
                probe.placed.get(),
                Rect::from_xywh(bounds().left, y, bounds().width(), height)
            );

            y += height + SPACING;
        }

        y = bounds().top;
    }

    let mut style = Appearance::Dark.table_style();
    style.border_width = 0.0;
    style.odd_fill = Color::RED;
    style.even_fill = Color::BLUE;
    let mut table = Table::with_style(style.clone())
        .push_row(probes[0].clone(), probes[1].clone())
        .push_row(probes[2].clone(), probes[3].clone());
    // Bounded CPU pixels observe fills, not fonts or native presentation.
    let mut surface = surfaces::raster_n32_premul((SURFACE_SIDE, SURFACE_SIDE))
        .ok_or_else(|| io::Error::other("table fixture allocation failed"))?;

    for changed in [false, true] {
        if changed {
            probes[0].change(|input| input.size.height += CHILD_HEIGHT);
        }

        table.layout(&fonts, bounds())?;
        table.layout(&fonts, bounds())?;
        let mut expected_children = children(&probes);
        let mut cold = TableLayoutCache::default();
        let (rows, cells) =
            compute_table_layout(&mut cold, &mut expected_children, &fonts, bounds(), &style)?;

        for (index, (probe, cell)) in probes.iter().zip(cells).enumerate() {
            let padding = if index % 2 == 0 {
                style.left_cell_padding
            } else {
                style.right_cell_padding
            };

            assert_eq!(probe.placed.get(), inset_rect(*cell, padding));
        }

        let canvas = surface.canvas();
        canvas.clear(Color::TRANSPARENT);
        table.draw(canvas, &fonts, false)?;
        let info = ImageInfo::new((1, 1), ColorType::RGBA8888, AlphaType::Premul);

        for (row, expected) in rows.iter().zip([[255, 0, 0, 255], [0, 0, 255, 255]]) {
            let mut pixel = [0; RGBA_BYTES];
            assert!(canvas.read_pixels(
                &info,
                &mut pixel,
                RGBA_BYTES,
                (row.center_x() as i32, row.center_y() as i32)
            ));
            assert_eq!(pixel, expected);
        }
    }

    Ok(())
}

#[test]
fn moved_bounds_shift_the_cached_geometry_instead_of_recomputing() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());

    for kind in kinds() {
        let probes = array::from_fn::<_, 4, _>(Probe::new);
        let mut children = children(&probes);
        let mut cache = FlexLayoutCache::default();
        let pointer =
            compute_flex_child_rects(&mut cache, &mut children, &fonts, bounds(), kind)?.as_ptr();

        // A scrolled viewport moves its content by whole and fractional
        // offsets; both must lend the cached storage, shifted exactly.
        for (dx, dy) in [(0.0, -37.5), (2.0, 120.25), (-7.0, -11.0)] {
            let moved = bounds().with_offset((dx, dy));
            let rects =
                compute_flex_child_rects(&mut cache, &mut children, &fonts, moved, kind)?.to_vec();

            assert_eq!(
                compute_flex_child_rects(&mut cache, &mut children, &fonts, moved, kind)?.as_ptr(),
                pointer,
                "moving must reuse the cached geometry"
            );

            assert_eq!(
                rects,
                compute_flex_child_rects(
                    &mut FlexLayoutCache::default(),
                    &mut children,
                    &fonts,
                    moved,
                    kind
                )?
            );
        }

        // Moving by a fraction recomputes the size from both edges, which may
        // differ in its last bits. That still counts as the same size.
        let noisy = (1..100)
            .map(|step| {
                let dy = 4000.0 + step as f32 * 0.37;
                Rect::new(
                    bounds().left,
                    bounds().top + dy,
                    bounds().right,
                    bounds().bottom + dy,
                )
            })
            .find(|rect| rect.height().to_bits() != bounds().height().to_bits())
            .expect("some fractional move changes the computed height's last bits");

        assert_eq!(
            compute_flex_child_rects(&mut cache, &mut children, &fonts, noisy, kind)?.as_ptr(),
            pointer
        );

        // A content change while moving still recomputes.
        probes[0].change(|input| input.size.height += CHILD_HEIGHT);
        let moved = bounds().with_offset((0.0, SPACING));
        let changed =
            compute_flex_child_rects(&mut cache, &mut children, &fonts, moved, kind)?.to_vec();

        assert_eq!(
            changed,
            compute_flex_child_rects(
                &mut FlexLayoutCache::default(),
                &mut children,
                &fonts,
                moved,
                kind
            )?
        );
    }

    Ok(())
}

#[test]
fn containers_skip_children_outside_the_clip() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());
    // Tall children so the clip below holds only some of them.
    let probes = array::from_fn::<_, 8, _>(|index| {
        let probe = Probe::new(index);
        probe.change(|input| input.size.height = CHILD_HEIGHT * 4.0);
        probe
    });
    let mut column = Column::new();

    for probe in &probes {
        column = column.push(probe.clone());
    }

    let mut surface = surfaces::raster_n32_premul((SURFACE_SIDE, SURFACE_SIDE))
        .ok_or_else(|| io::Error::other("clip fixture allocation failed"))?;
    let canvas = surface.canvas();

    // Before any layout there is no geometry to cull by, so everything draws.
    column.draw(canvas, &fonts, false)?;
    assert!(probes.iter().all(|probe| probe.draws.take() == 1));

    column.layout(
        &fonts,
        Rect::from_wh(CHILD_WIDTH, SURFACE_SIDE as f32 * 2.0),
    )?;
    let clip = Rect::from_xywh(0.0, probes[2].placed.get().top, CHILD_WIDTH, CHILD_HEIGHT);
    canvas.save();
    canvas.clip_rect(clip, false);
    column.draw(canvas, &fonts, false)?;
    canvas.restore();

    for probe in &probes {
        let placed = probe.placed.get();
        // Children overlapping the clip draw, and so do neighbors within
        // reach of a focus ring; distant ones are skipped.
        let near = placed.bottom >= clip.top - CHILD_HEIGHT * 2.0
            && placed.top <= clip.bottom + CHILD_HEIGHT * 2.0;
        assert_eq!(probe.draws.take(), usize::from(near), "{placed:?}");
    }

    Ok(())
}
