//! Hermetic renderer regressions for sampling, labels and replacement-layout sizing.
//!
//! Owns raster fixtures and independent geometry assertions, not production allocation
//! or presentation. Tests supply font managers and use embedded fonts without a desktop.

use crate::scene_renderer::{
    labels::{build_label, build_render_paragraph},
    scene::{draw_layout_image, solid_paint, with_transform},
    *,
};
use image::ImageBuffer;
use livesplit_core::{
    component::{detailed_timer, graph, group, key_value, timer},
    rendering::{
        FontKind, Label as RendererLabelTrait, ResourceAllocator, SharedOwnership, Transform,
    },
};
use livesplit_gui::graphics::{AlphaType, ColorType, ImageInfo, Paint, surfaces, text::FontMgr};
use std::io::{self, Cursor};

#[test]
fn each_time_dependent_state_keeps_nested_layouts_animated() {
    // These values are supplied by core, including its timing-method and pause
    // policy. Exercise every independent flag rather than assuming that an
    // active attempt always needs animation (a title-only layout does not).
    let states = [
        ComponentState::Timer(timer::State {
            updates_frequently: true,
            ..Default::default()
        }),
        ComponentState::DetailedTimer(Box::new(detailed_timer::State {
            timer: timer::State {
                updates_frequently: true,
                ..Default::default()
            },
            ..Default::default()
        })),
        ComponentState::DetailedTimer(Box::new(detailed_timer::State {
            segment_timer: timer::State {
                updates_frequently: true,
                ..Default::default()
            },
            ..Default::default()
        })),
        ComponentState::Graph(graph::State {
            updates_frequently: true,
            ..Default::default()
        }),
        ComponentState::KeyValue(key_value::State {
            updates_frequently: true,
            ..Default::default()
        }),
    ];

    for state in states {
        let nested = ComponentState::Group(group::State {
            components: vec![state],
            ..Default::default()
        });
        assert!(components_animate(&[nested]));
    }
}

#[test]
fn a_split_column_animates_independently_of_static_scroll_outlines() {
    use livesplit_core::{Lang, Layout, Run, Segment, Timer};

    let mut run = Run::new();
    run.push_segment(Segment::new("fixture.segment"));
    let timer = Timer::new(run).unwrap();
    let mut images = ImageCache::new();
    let mut layout = Layout::default_layout(Lang::English);
    let mut state = layout.state(&mut images, &timer.snapshot(), Lang::English);

    let fonts = FontContext::new(FontMgr::new());
    let mut surface = surfaces::raster_n32_premul((300, 500)).unwrap();
    let mut renderer = Renderer::new();

    for frequent in [false, true, false] {
        let splits = state
            .components
            .iter_mut()
            .find_map(|component| match component {
                ComponentState::Splits(state) => Some(state),
                _ => None,
            })
            .unwrap();
        let split = splits.splits.iter_mut().next().unwrap();
        split.is_scrolled_to_split = true;
        let column = split.columns.iter_mut().next().unwrap();
        column.updates_frequently = frequent;
        column.value = "fixture.value".into();

        assert_eq!(
            renderer
                .render(surface.canvas(), &fonts, &state, &images, [300, 500])
                .animation,
            frequent,
        );
    }
}

#[test]
fn a_new_text_locale_rebuilds_the_scene_s_fonts_and_labels() {
    use livesplit_core::{Lang, Layout, Run, Segment, Timer};

    let mut run = Run::new();
    run.push_segment(Segment::new("fixture.segment"));
    let timer = Timer::new(run).unwrap();
    let mut images = ImageCache::new();
    let mut layout = Layout::default_layout(Lang::English);
    let state = layout.state(&mut images, &timer.snapshot(), Lang::English);

    let fonts = FontContext::new(FontMgr::new());
    let mut surface = surfaces::raster_n32_premul((300, 500)).unwrap();
    let mut renderer = Renderer::new();
    let mut render = |renderer: &mut Renderer| {
        renderer.render(surface.canvas(), &fonts, &state, &images, [300, 500]);
        renderer.state.as_ref().unwrap().locale_generation
    };

    let first = render(&mut renderer);
    assert_eq!(
        render(&mut renderer),
        first,
        "an unchanged locale keeps the scene"
    );
    // The blur cache belongs to the scene: its key uses the scene's image
    // ids, which a new scene hands out again from the start.
    let pixel = ImageInfo::new((1, 1), ColorType::RGBA8888, AlphaType::Premul);
    let cached = RasterImage::from_pixels(&pixel, &[0, 0, 0, 255], 4).unwrap();
    renderer.state.as_mut().unwrap().blurred_background_image = Some((1, cached));
    fonts.set_locale("ja-JP");
    assert_eq!(render(&mut renderer), fonts.locale_generation());
    assert!(
        renderer
            .state
            .as_ref()
            .unwrap()
            .blurred_background_image
            .is_none(),
        "a new scene starts without the old scene's blur"
    );
    assert_ne!(fonts.locale_generation(), first);
}

#[test]
fn supplied_fonts_probe_layout_resize_without_changing_live_renderer_size()
-> livesplit_gui::GuiResult<()> {
    use livesplit_core::{Lang, Layout, Run, Segment, Timer, component::timer};

    let fonts = FontContext::new(FontMgr::new());
    let mut run = Run::new();
    run.push_segment(Segment::new("fixture.segment"));
    let timer = Timer::new(run).expect("a fixture run with one segment is a valid timer");
    let snapshot = timer.snapshot();
    let mut images = ImageCache::new();
    let mut layout = Layout::new();
    layout.push(timer::Component::new());
    let previous = layout.state(&mut images, &snapshot, Lang::English);
    layout.push(timer::Component::new());
    let next = layout.state(&mut images, &snapshot, Lang::English);

    // Two identical vertically stacked timers need twice the height. A probe
    // must not replace the live scene's remembered one-timer geometry.
    const SIZE: [u32; 2] = [300, 100];
    let mut surface = surfaces::raster_n32_premul((SIZE[0] as i32, SIZE[1] as i32))
        .ok_or_else(|| io::Error::other("sizing fixture surface allocation failed"))?;
    let mut renderer = Renderer::new();

    assert_eq!(
        renderer
            .render(surface.canvas(), &fonts, &previous, &images, SIZE)
            .recommended_size,
        None
    );

    let resolution = SIZE.map(|value| value as f32);

    assert_eq!(
        recommended_layout_resolution(&fonts, &previous, resolution, &previous, &images),
        None
    );

    assert_eq!(
        recommended_layout_resolution(&fonts, &previous, resolution, &next, &images),
        Some([300.0, 200.0])
    );

    assert_eq!(
        renderer
            .render(surface.canvas(), &fonts, &previous, &images, SIZE)
            .recommended_size,
        None
    );

    assert_eq!(
        renderer
            .render(surface.canvas(), &fonts, &next, &images, SIZE)
            .recommended_size,
        Some([300.0, 200.0])
    );

    Ok(())
}

#[test]
fn small_icons_average_fine_detail() {
    // A fine black/white pattern should approach gray when reduced
    // far below its original size. Sampling only the full-size image makes
    // this alias into dark and light patches depending on the scale.
    let source = ImageBuffer::from_fn(64, 64, |x, y| {
        let value = if (x / 2 + y / 2) % 2 == 0 { 0 } else { 255 };
        image::Rgba([value, value, value, 255u8])
    });
    let mut encoded = Cursor::new(Vec::new());
    source
        .write_to(&mut encoded, image::ImageFormat::Png)
        .unwrap();
    let mut allocator = Allocator::new(&FontContext::new(FontMgr::new()));
    let icon = allocator.create_image(encoded.get_ref()).unwrap();

    for size in [7, 11, 13] {
        let info = ImageInfo::new((size, size), ColorType::RGBA8888, AlphaType::Premul);
        let mut pixels = vec![0; size as usize * size as usize * 4];
        let mut surface = surfaces::raster_n32_premul((size, size)).unwrap();
        surface.canvas().scale((size as f32, size as f32));
        draw_layout_image(surface.canvas(), &icon.image, &Paint::default());
        assert!(surface.read_pixels(&info, &mut pixels, size as usize * 4, (0, 0)));

        // Fractional mip-level blending can retain some contrast; require
        // the result to stay close to the average rather than demanding an
        // exact area-resampling result. Unfiltered sampling spans 0..255.
        assert!(
            pixels.as_chunks::<4>().0.iter().all(|pixel| {
                pixel[..3].iter().all(|value| (96..=160).contains(value)) && pixel[3] == 255
            }),
            "fine detail should approach gray at {size}x{size}: {pixels:?}"
        );
    }
}

fn painted_rows(scale: f32, crop_right: usize, draw: impl FnOnce(&Canvas)) -> (usize, usize) {
    let info = ImageInfo::new((256, 512), ColorType::RGBA8888, AlphaType::Premul);
    let mut pixels = vec![0; 256 * 512 * 4];
    let mut surface = surfaces::raster_n32_premul((256, 512)).unwrap();

    // Keep enough space above the baseline to observe the regression
    // without the surface edge clipping away the displaced text.
    with_transform(
        surface.canvas(),
        &Transform {
            scale_x: scale,
            scale_y: scale,
            x: 16.0,
            y: 350.0,
        },
        draw,
    );
    assert!(surface.read_pixels(&info, &mut pixels, 256 * 4, (0, 0)));

    let mut occupied_rows = pixels
        .as_chunks::<{ 256 * 4 }>()
        .0
        .iter()
        .enumerate()
        .filter_map(|(y, row)| {
            row.as_chunks::<4>().0[..crop_right]
                .iter()
                .any(|pixel| pixel[3] != 0)
                .then_some(y)
        });
    let top = occupied_rows
        .next()
        .expect("the first glyph must be visible");
    (top, occupied_rows.next_back().unwrap_or(top))
}

fn first_glyph_rows(label: RendererLabel, scale: f32, crop_right: usize) -> (usize, usize) {
    let paragraph = build_render_paragraph(&label.0, &solid_paint([1.0; 4]));
    painted_rows(scale, crop_right, |canvas| {
        paragraph.paint(canvas, (0.0, -label.0.baseline));
    })
}

#[test]
fn label_vertical_bounds_match_painted_outlines() {
    let mut allocator = Allocator::new(&FontContext::new(FontMgr::new()));

    for kind in [FontKind::Text, FontKind::Times, FontKind::Timer] {
        let font = allocator.create_font(None, kind);

        for text in ["0", "8", ".", "g", "Égj"] {
            let label = build_label(text, &font, None);

            for scale in [24.0, 63.5, 100.0] {
                let [top, bottom] = label.vertical_bounds(scale);
                let rows = first_glyph_rows(label.clone(), scale, 256);

                // Compare against independently rasterized pixels, allowing for
                // antialiasing at the outline edges. The paint helper's baseline
                // is at row 350, and its last occupied row is inclusive.
                assert!(
                    (350.0 + top - rows.0 as f32).abs() <= 2.0,
                    "{text:?}: {top}, {rows:?}"
                );

                assert!(
                    (350.0 + bottom - (rows.1 + 1) as f32).abs() <= 2.0,
                    "{text:?}: {bottom}, {rows:?}"
                );
            }

            let truncated = build_label(text, &font, Some(label.width(1.0) * 0.25));
            assert_eq!(truncated.vertical_bounds(1.0), label.vertical_bounds(1.0));
        }

        for text in ["", " ", "   "] {
            assert_eq!(
                build_label(text, &font, None).vertical_bounds(100.0),
                [0.0; 2]
            );
        }
    }
}

#[test]
fn changing_label_contents_does_not_move_existing_glyphs_vertically() {
    // Compare actual painted pixels, not the implementation's chosen
    // baseline value. Appending digits must not move a preceding glyph:
    // the old unit-sized SkFont ink measurement rounded some strings to
    // one pixel high and others to two, moving the whole label by an em.
    // Embedded fonts keep this reproducible without installed fonts or a
    // display server; fractional scales exercise normal DPI scaling too.
    let mut allocator = Allocator::new(&FontContext::new(FontMgr::new()));

    for (name, kind, prefix) in [
        ("text", FontKind::Text, "H"),
        ("times", FontKind::Times, "H"),
        ("timer", FontKind::Timer, "1"),
    ] {
        let mut font = allocator.create_font(None, kind);

        for scale in [24.0, 63.5, 100.0] {
            let mut label = allocator.create_label(prefix, &mut font, None);
            // Crop inside the first character's advance so suffix pixels
            // do not affect the bounds we compare.
            let crop_right = (16.0 + label.width(scale)).floor() as usize - 2;
            let before = first_glyph_rows(label.share(), scale, crop_right);
            allocator.update_label(&mut label, &format!("{prefix}1:23.45"), &mut font, None);
            let after = first_glyph_rows(label, scale, crop_right);

            assert_eq!(
                before, after,
                "{name} at scale {scale}: the first glyph moved"
            );
        }
    }
}
