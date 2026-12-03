//! Graphics adapter for core layout scenes and their renderer-owned resource storage.
//!
//! This module owns the renderer state, shared private resource representations and
//! sizing probe. Child modules allocate resources, lay out labels and paint scenes;
//! the GUI backend owns surfaces and presentation. Callers keep this Rc-backed state
//! on its UI thread and supply the existing canvas, font context and image cache.
//! Preserve field/drop order, cache lifetimes and scene update/draw order.

mod background_sample;
mod damage;
mod labels;
mod layers;
mod resources;
mod scene;
mod shadows;
#[cfg(test)]
mod tests;

use crate::layout::fonts::DigitSpacing;
pub use background_sample::BackgroundSample;
use labels::PaintedParagraph;
use layers::Layers;
use livesplit_core::{
    layout::{ComponentState, LayoutState},
    rendering::{Entity, Scene, SceneManager},
    settings::ImageCache,
};
use livesplit_gui::{
    FontContext,
    graphics::{
        Image as RasterImage, Path, PathBuilder, Rect, WindowFrame,
        text::{FontCollection, TextStyle},
    },
};
use std::rc::Rc;

type RendererPath = Rc<Path>;
type TimerScene = Scene<RendererPath, RendererImage, RendererLabel>;
type TimerEntity = Entity<RendererPath, RendererImage, RendererLabel>;

struct RendererPathBuilder(PathBuilder);

#[derive(Clone)]
struct RendererImage(Rc<DecodedImage>);

struct RendererFont {
    shadow_scratch: shadows::Scratch,
    shader_vertical_bounds: [f32; 2],
    text_style: TextStyle,
    font_collection: FontCollection,
    digit_spacing: DigitSpacing,
}

#[derive(Clone)]
struct RendererLabel(Rc<RendererLabelData>);

struct RendererLabelData {
    foreground: PaintedParagraph,
    shadow: PaintedParagraph,
    shadow_image: shadows::Cache,
    text: String,
    font: Rc<RendererFont>,
    max_width: Option<f32>,
    width: f32,
    width_without_max_width: f32,
    vertical_bounds: [f32; 2],
    /// Conservative baseline-relative bounds for restoring the previous frame.
    /// A label with unbounded or color glyphs requests a whole-layer copy.
    damage_bounds: Option<Rect>,
    bounds: Rect,
    baseline: f32,
}

struct DecodedImage {
    image: RasterImage,
    pixels: Vec<u8>,
    width: u32,
    height: u32,
    aspect_ratio: f32,
}

struct Allocator {
    fonts: FontContext,
}

struct RendererState {
    allocator: Allocator,
    scene_manager: SceneManager<RendererPath, RendererImage, Rc<RendererFont>, RendererLabel>,
    /// The font locale the scene's fonts and labels were made for. The scene
    /// manager keeps both until their layout component changes, so a new UI
    /// language replaces the whole state (see `Renderer::render`).
    locale_generation: u64,
    /// The last blurred background, keyed partly by the scene's image ids. A
    /// new scene numbers its images from the start again, so the cache must
    /// not outlive the scene: a different image could get a cached image's id
    /// and show the old blur.
    blurred_background_image: Option<(u64, RasterImage)>,
    layers: Layers,
}

impl RendererState {
    fn new(fonts: &FontContext) -> Self {
        let mut allocator = Allocator::new(fonts);
        let scene_manager = SceneManager::new(&mut allocator);
        Self {
            allocator,
            scene_manager,
            locale_generation: fonts.locale_generation(),
            blurred_background_image: None,
            layers: Layers::default(),
        }
    }
}

pub struct Renderer {
    state: Option<RendererState>,
}

/// Scheduling and sizing information from the scene that was just rendered.
pub struct RenderOutput {
    /// Core's optional sizing recommendation, independent of animation demand.
    pub recommended_size: Option<[f32; 2]>,
    /// Whether time alone can change this layout without an external command.
    pub animation: bool,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer {
    pub fn new() -> Self {
        Self { state: None }
    }

    pub fn render(
        &mut self,
        frame: WindowFrame<'_>,
        fonts: &FontContext,
        state: &LayoutState,
        image_cache: &ImageCache,
        logical_size: [f32; 2],
    ) -> RenderOutput {
        // Fonts and labels keep the locale they were shaped for. Rebuilding the
        // scene once per language change is cheap next to keeping glyph forms
        // of the previous language (Han characters differ by locale).
        if self
            .state
            .as_ref()
            .is_some_and(|state| state.locale_generation != fonts.locale_generation())
        {
            self.state = None;
        }

        let stateful_renderer = self.state.get_or_insert_with(|| RendererState::new(fonts));

        // Core sizes a changed layout relative to the current canvas. On a
        // scaled display a whole physical pixel can be a fraction of a logical
        // pixel. Rounding here can make undoing a preview resize lose a pixel.
        let new_resolution = stateful_renderer.scene_manager.update_scene(
            &mut stateful_renderer.allocator,
            logical_size,
            state,
            image_cache,
        );

        let scene = stateful_renderer.scene_manager.scene();
        stateful_renderer.layers.paint(
            frame,
            logical_size,
            scene,
            &mut stateful_renderer.blurred_background_image,
        );

        // Drawing order is not animation demand: core also places static editor
        // selection and scrolled-split outlines in its top layer. Read the
        // component states' frequency flags instead, without changing the scene
        // or losing those overlays. Cache the result in the main window so event
        // loop deadline scans remain constant-time and allocation-free.
        RenderOutput {
            recommended_size: new_resolution,
            animation: components_animate(&state.components),
        }
    }
}

/// Core exposes per-value frequency flags but keeps its aggregate query private.
/// Keep this scheduling adapter exhaustive so a new component requires an explicit
/// decision here. The component owns timing policy; this only combines its flags
/// and preserves wall-clock carousel rotation even when the children are static.
fn components_animate(components: &[ComponentState]) -> bool {
    components.iter().any(|component| match component {
        ComponentState::Timer(state) => state.updates_frequently,
        ComponentState::DetailedTimer(state) => {
            state.timer.updates_frequently || state.segment_timer.updates_frequently
        }
        ComponentState::Graph(state) => state.updates_frequently,
        ComponentState::KeyValue(state) => state.updates_frequently,
        ComponentState::Splits(state) => state
            .splits
            .iter()
            .any(|split| split.columns.iter().any(|column| column.updates_frequently)),
        ComponentState::Group(state) => components_animate(&state.components),
        ComponentState::Carousel(state) => {
            state.components.len() > 1 || components_animate(&state.components)
        }
        ComponentState::BlankSpace(_)
        | ComponentState::Separator(_)
        | ComponentState::Text(_)
        | ComponentState::Title(_) => false,
    })
}

/// Ask core's scene manager for the same sizing recommendation used by drawing.
/// A separate manager keeps this one-off layout replacement probe from changing
/// the live renderer's cached size (and causing a second resize next frame).
/// Supply the same runtime font context as drawing; no runtime lookup or new
/// system-font discovery occurs while probing.
pub fn recommended_layout_resolution(
    fonts: &FontContext,
    previous: &LayoutState,
    resolution: [f32; 2],
    next: &LayoutState,
    image_cache: &ImageCache,
) -> Option<[f32; 2]> {
    let mut renderer = RendererState::new(fonts);
    renderer
        .scene_manager
        .update_scene(&mut renderer.allocator, resolution, previous, image_cache);
    renderer
        .scene_manager
        .update_scene(&mut renderer.allocator, resolution, next, image_cache)
}
