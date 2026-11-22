//! Pixel and timing comparisons between incremental timer frames and a
//! complete repaint of the same core scene. All surfaces are offscreen.

use crate::layout::renderer::{
    Renderer, RendererState,
    layers::Layers,
    scene::{render_background, render_layer},
};
use livesplit_core::{
    Lang, Layout, Run, Segment, Timer,
    layout::{ComponentState, LayoutState},
    rendering::{Background, Entity, FillShader, Scene, Transform},
    settings::{Gradient, ImageCache, LayoutBackground},
};
use livesplit_gui::{
    FontContext,
    graphics::{Canvas, Color, ImageInfo, Surface, WindowFrame, surfaces, text::FontMgr},
};
use std::{hint::black_box, time::Instant};

const SIZE: (i32, i32) = (360, 720);

#[track_caller]
fn layout() -> (LayoutState, ImageCache) {
    let mut run = Run::new();
    for i in 0..20 {
        run.push_segment(Segment::new(format!("Segment {i}")));
    }
    let timer = Timer::new(run).unwrap();
    let mut images = ImageCache::new();
    let mut layout = Layout::default_layout(Lang::English);
    let mut state = layout.state(&mut images, &timer.snapshot(), Lang::English);
    state.background = LayoutBackground::Gradient(Gradient::Transparent);
    (state, images)
}

#[track_caller]
fn tick(state: &mut LayoutState, tick: usize, running: bool) {
    let timer = state
        .components
        .iter_mut()
        .find_map(|c| match c {
            ComponentState::Timer(t) => Some(t),
            _ => None,
        })
        .unwrap();
    timer.updates_frequently = running;
    timer.time = if tick.is_multiple_of(5) {
        "1:00:00"
    } else {
        "0:01"
    }
    .into();
    timer.fraction = format!(".{:02}", tick % 100);
}

#[track_caller]
fn full(canvas: &Canvas, renderer: &Renderer) {
    let scene = renderer.state.as_ref().unwrap().scene_manager.scene();
    canvas.clear(Color::TRANSPARENT);
    render_background(canvas, scene, &mut None);
    render_layer(canvas, scene.bottom_layer());
    render_layer(canvas, scene.top_layer());
}

#[track_caller]
fn pixels(surface: &mut Surface) -> Vec<u8> {
    surface.peek_pixels().unwrap().bytes().unwrap().to_vec()
}

#[test]
fn retained_frames_match_full_repaints_across_buffer_and_scene_changes() {
    let fonts = FontContext::new(FontMgr::new());
    let (mut state, images) = layout();
    let mut renderer = Renderer::new();
    let mut buffers = [0, 1].map(|_| surfaces::raster_n32_premul(SIZE).unwrap());
    let mut reference = surfaces::raster_n32_premul(SIZE).unwrap();
    for (frame, (index, age)) in [
        (0, 0),
        (0, 1),
        (1, 0),
        (0, 2),
        (1, 2),
        (1, 1),
        (0, 3),
        (1, 2),
        (0, 2),
        (0, 1),
        (1, 0),
        (0, 2),
        (1, 2),
        (1, 1),
        (0, 3),
    ]
    .into_iter()
    .enumerate()
    {
        // Resize the logical window while retaining its physical dimensions.
        // Selection adds/removes the top outline, and pausing moves the time
        // to the bottom. The last frame reuses an unchanged formatted time.
        let scale = if frame < 7 { 1.25 } else { 1.5 };
        let size = [SIZE.0 as f32 / scale, SIZE.1 as f32 / scale];
        state.selected_component = (frame == 5).then_some(1);
        tick(&mut state, frame.min(12), frame != 9);
        let canvas = buffers[index].canvas();
        if age == 0 {
            canvas.clear(Color::RED);
        }
        canvas.reset_matrix();
        canvas.scale((scale, scale));
        renderer.render(WindowFrame::new(canvas, age), &fonts, &state, &images, size);
        let canvas = reference.canvas();
        canvas.reset_matrix();
        canvas.scale((scale, scale));
        full(canvas, &renderer);
        let expected = pixels(&mut reference);
        let actual = pixels(&mut buffers[index]);
        assert_eq!(
            actual.iter().zip(expected).position(|(a, b)| *a != b),
            None,
            "frame {frame}, age {age}"
        );
    }
}

#[test]
fn moving_and_removing_ink_restores_the_gradient_under_both_positions() {
    let fonts = FontContext::new(FontMgr::new());
    let resources = RendererState::new(&fonts);
    let mut scene = Scene::new(resources.scene_manager.scene().rectangle());
    scene.set_background(Some(Background::Shader(FillShader::VerticalGradient(
        [0.1, 0.2, 1.0, 0.5],
        [0.5, 0.0, 0.2, 0.0],
    ))));
    let mut layers = Layers::default();
    // A fractional logical size exercises the background gradient bounds.
    let mut buffers = [(); 2].map(|_| surfaces::raster_n32_premul((100, 120)).unwrap());
    let mut expected = surfaces::raster_n32_premul((100, 120)).unwrap();
    let scale = 1.5;
    for (frame, y) in [Some(6.0), Some(43.0), Some(67.0), None, None, None]
        .into_iter()
        .enumerate()
    {
        let actual = &mut buffers[frame % 2];
        let age = if frame < 2 { 0 } else { 2 };
        scene.top_layer_mut().clear();
        if let Some(y) = y {
            let shape = Entity::FillPath(
                scene.rectangle(),
                FillShader::SolidColor([1.0, 0.0, 0.0, 0.7]),
                Transform {
                    x: 3.0,
                    y,
                    scale_x: 12.0,
                    scale_y: -4.0,
                },
            );
            let outline = Entity::StrokePath(
                scene.rectangle(),
                if frame == 1 { 0.0 } else { 0.25 },
                [1.0; 4],
                Transform {
                    x: 20.0,
                    y,
                    scale_x: 8.0,
                    scale_y: -7.0,
                },
            );
            scene.top_layer_mut().extend([shape, outline]);
        }
        // This stationary translucent foreground straddles the moving fill.
        // Restoring only the fill must still composite their intersection once.
        let foreground = Entity::FillPath(
            scene.rectangle(),
            FillShader::SolidColor([0.2, 1.0, 0.3, 0.4]),
            Transform {
                x: 12.5,
                y: 1.25,
                scale_x: 10.0,
                scale_y: 72.0,
            },
        );
        scene.top_layer_mut().push(foreground);
        if frame == 2 {
            scene.top_layer_mut().swap(0, 2);
        }
        scene.recalculate_if_bottom_layer_changed();
        let canvas = actual.canvas();
        canvas.reset_matrix();
        canvas.scale((scale, scale));
        layers.paint(
            WindowFrame::new(canvas, age),
            [100.0 / scale, 120.0 / scale],
            &scene,
            &mut None,
        );

        let canvas = expected.canvas();
        canvas.reset_matrix();
        canvas.scale((scale, scale));
        canvas.clear(Color::TRANSPARENT);
        render_background(canvas, &scene, &mut None);
        render_layer(canvas, scene.top_layer());
        let a = pixels(actual);
        let b = pixels(&mut expected);
        assert_eq!(
            a.iter().zip(b).position(|(a, b)| *a != b),
            None,
            "frame {frame}"
        );
    }
}

#[test]
fn replacing_overhanging_and_fallback_glyphs_erases_all_previous_ink() {
    use livesplit_core::settings::{Font, FontStyle};
    let fonts = FontContext::new(FontMgr::new());
    let (mut state, images) = layout();
    state.timer_font = Some(Font {
        family: "Fira Sans".into(),
        style: FontStyle::Italic,
        ..Default::default()
    });
    let mut renderer = Renderer::new();
    let mut surface = surfaces::raster_n32_premul(SIZE).unwrap();
    let scale = 1.25;
    let logical = [SIZE.0 as f32 / scale, SIZE.1 as f32 / scale];
    let canvas = surface.canvas();
    canvas.scale((scale, scale));
    for (i, text) in ["9:59", "ƒj", "a\u{301}", "אב", "⌚", "1"]
        .into_iter()
        .enumerate()
    {
        let timer = state
            .components
            .iter_mut()
            .find_map(|c| match c {
                ComponentState::Timer(t) => Some(t),
                _ => None,
            })
            .unwrap();
        timer.time = text.into();
        timer.updates_frequently = true;
        renderer.render(
            WindowFrame::new(canvas, u8::from(i > 0)),
            &fonts,
            &state,
            &images,
            logical,
        );
        let actual = canvas_pixels(canvas, SIZE);
        full(canvas, &renderer);
        let expected = canvas_pixels(canvas, SIZE);
        assert_eq!(
            actual.iter().zip(expected).position(|(a, b)| *a != b),
            None,
            "{text}"
        );
    }
}

#[track_caller]
fn canvas_pixels(canvas: &Canvas, size: (i32, i32)) -> Vec<u8> {
    let info = ImageInfo::new_n32_premul(size);
    let mut pixels = vec![0; info.compute_min_byte_size()];
    assert!(canvas.read_pixels(&info, &mut pixels, info.min_row_bytes(), (0, 0)));
    pixels
}

#[track_caller]
fn check_fraction_damage(canvas: &Canvas, expect_rows: bool) {
    let (mut state, images) = layout();
    let fonts = FontContext::new(FontMgr::new());
    let mut renderer = Renderer::new();
    let logical = [SIZE.0 as f32, SIZE.1 as f32];
    for i in 0..8 {
        tick(&mut state, i, true);
        renderer.render(
            WindowFrame::new(canvas, u8::from(i > 0)),
            &fonts,
            &state,
            &images,
            logical,
        );
        let actual = canvas_pixels(canvas, SIZE);
        full(canvas, &renderer);
        let expected = canvas_pixels(canvas, SIZE);
        assert_eq!(
            actual.iter().zip(expected).position(|(a, b)| *a != b),
            None,
            "frame {i}"
        );
    }

    // Mark every pixel so a silently disabled cache cannot pass the equality
    // checks by repainting everything. Only the fraction changes on this tick.
    canvas.clear(Color::RED);
    let marker = canvas_pixels(canvas, SIZE);
    tick(&mut state, 8, true);
    renderer.render(
        WindowFrame::new(canvas, 1),
        &fonts,
        &state,
        &images,
        logical,
    );
    let pixels = canvas_pixels(canvas, SIZE);
    const ROW_BYTES: usize = SIZE.0 as usize * 4;
    let mut repaired = 0;
    for (row, marked) in pixels
        .as_chunks::<ROW_BYTES>()
        .0
        .iter()
        .zip(marker.as_chunks::<ROW_BYTES>().0)
    {
        let changed = row
            .as_chunks::<4>()
            .0
            .iter()
            .zip(marked.as_chunks::<4>().0)
            .filter(|(a, b)| a != b)
            .count();
        if expect_rows {
            assert!(
                changed == 0 || changed == SIZE.0 as usize,
                "partial row: {changed} pixels"
            );
        } else {
            assert_eq!(row[..4], marked[..4], "the left edge should stay untouched");
        }
        repaired += changed;
    }
    assert!(repaired > 0 && repaired < (SIZE.0 * SIZE.1) as usize / 2);
    eprintln!("{repaired} pixels restored");

    canvas.clear(Color::RED);
    renderer.render(
        WindowFrame::new(canvas, 1),
        &fonts,
        &state,
        &images,
        logical,
    );
    assert!(
        canvas_pixels(canvas, SIZE) == marker,
        "an unchanged time should need no paint"
    );
}

#[test]
fn raster_repairs_only_the_changed_fraction() {
    let mut surface = surfaces::raster_n32_premul(SIZE).unwrap();
    check_fraction_damage(surface.canvas(), false);
}

#[cfg(target_os = "windows")]
#[test]
#[ignore = "requires a Windows hardware graphics adapter; uses an offscreen texture"]
fn gpu_timer_uses_its_measured_damage_policy() {
    livesplit_gui::with_test_gpu_canvas(SIZE, |canvas| {
        assert!(canvas.is_gpu_backed());
        check_fraction_damage(
            canvas,
            livesplit_gui::graphics::BACKEND == livesplit_gui::graphics::Backend::Skia,
        );
    });
}

#[test]
#[ignore = "offscreen timing comparison; run explicitly without other builds"]
fn time_running_timer_paint() {
    let fonts = FontContext::new(FontMgr::new());
    let (mut state, images) = layout();
    for incremental in [false, true] {
        let mut renderer = Renderer::new();
        let mut surface = surfaces::raster_n32_premul(SIZE).unwrap();
        let mut samples = Vec::new();
        for i in 0..180 {
            tick(&mut state, i, true);
            let start = Instant::now();
            let canvas = surface.canvas();
            let size = [SIZE.0 as f32, SIZE.1 as f32];
            if incremental {
                renderer.render(
                    WindowFrame::new(canvas, u8::from(i > 0)),
                    &fonts,
                    &state,
                    &images,
                    size,
                );
            } else {
                let r = renderer
                    .state
                    .get_or_insert_with(|| RendererState::new(&fonts));
                r.scene_manager
                    .update_scene(&mut r.allocator, size, &state, &images);
                full(canvas, &renderer);
            }
            // Finish deferred raster work without copying the pixels.
            black_box(surface.peek_pixels().unwrap());
            if i >= 20 {
                samples.push(start.elapsed());
            }
        }
        samples.sort_unstable();
        eprintln!(
            "incremental={incremental}, median={:?}",
            samples[samples.len() / 2]
        );
    }
}
