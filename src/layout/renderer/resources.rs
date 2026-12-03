//! Core resource allocation using the renderer's private graphics resource storage.
//!
//! Owns path building, image decoding/mipmaps and font selection/style setup, plus
//! the allocator's label creation/update forwarding. Label shaping belongs to
//! labels; scene drawing belongs to scene. Callers retain the parent module's
//! UI-thread confinement and must not reorder resource sharing or allocation.

use crate::layout::{
    fonts as layout_fonts,
    renderer::{
        Allocator, DecodedImage, RendererFont, RendererImage, RendererLabel, RendererPath,
        RendererPathBuilder, labels::build_label,
    },
};
use livesplit_core::{
    rendering::{
        FontKind, Image as RendererImageTrait, PathBuilder as RendererPathBuilderTrait,
        ResourceAllocator, SharedOwnership,
    },
    settings::Font as LayoutFont,
};
use livesplit_gui::{
    FontContext,
    graphics::{
        AlphaType, ColorType, Image, ImageInfo, PathBuilder,
        text::{FontCollection, TextStyle},
    },
};
use std::{ops::Deref, rc::Rc};

impl RendererImage {
    pub fn decode(data: &[u8], max_edge: Option<u32>) -> Option<Self> {
        let mut rgba = image::load_from_memory(data).ok()?.into_rgba8();
        let aspect_ratio = rgba.width() as f32 / rgba.height() as f32;

        for [r, g, b, a] in rgba.as_chunks_mut().0 {
            let alpha = *a as u16;
            *r = ((*r as u16 * alpha) / 255) as u8;
            *g = ((*g as u16 * alpha) / 255) as u8;
            *b = ((*b as u16 * alpha) / 255) as u8;
        }

        // Reduce the preview once, in premultiplied space so transparent edges
        // retain their color. Slider drags then filter at most this many pixels.
        if let Some(limit) = max_edge
            && rgba.width().max(rgba.height()) > limit
        {
            rgba = image::DynamicImage::ImageRgba8(rgba)
                .thumbnail(limit, limit)
                .into_rgba8();
        }

        let width = rgba.width();
        let height = rgba.height();
        let pixels = rgba.into_raw();

        let info = ImageInfo::new(
            (width as i32, height as i32),
            ColorType::RGBA8888,
            AlphaType::Premul,
        );

        let image = Image::from_pixels(&info, &pixels, width as usize * 4)?;
        // Icons often contain far more pixels than their on-screen size. Cache
        // a pyramid of filtered reductions once at decode time so both raster
        // and GPU drawing can average that detail instead of sampling only a
        // few full-resolution pixels. Keep the levels on the shared image so
        // resizing and repeated frames do not rebuild them. If the backend
        // cannot allocate the levels, the original image remains usable.
        let image = image.with_default_mipmaps();

        Some(RendererImage(Rc::new(DecodedImage {
            image,
            pixels,
            width,
            height,
            aspect_ratio,
        })))
    }
}

impl Deref for RendererImage {
    type Target = DecodedImage;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl SharedOwnership for RendererImage {
    fn share(&self) -> Self {
        self.clone()
    }
}

impl RendererImageTrait for RendererImage {
    fn aspect_ratio(&self) -> f32 {
        self.aspect_ratio
    }
}

impl RendererPathBuilderTrait for RendererPathBuilder {
    type Path = RendererPath;

    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((x, y));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to((x, y));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to((x1, y1), (x, y));
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to((x1, y1), (x2, y2), (x, y));
    }

    fn close(&mut self) {
        self.0.close();
    }

    fn finish(mut self) -> Self::Path {
        Rc::new(self.0.detach())
    }
}

impl Allocator {
    pub fn new(fonts: &FontContext) -> Self {
        Self {
            fonts: fonts.clone(),
        }
    }
}

impl RendererFont {
    /// All labels of this face share its digit metrics and gradient bounds.
    /// Resolve both with the same style and fallback collection used to paint.
    pub fn new(kind: FontKind, text_style: TextStyle, font_collection: FontCollection) -> Rc<Self> {
        Rc::new(Self {
            shadow_scratch: Default::default(),
            shader_vertical_bounds: font_collection.font_vertical_bounds(&text_style),
            digit_spacing: layout_fonts::DigitSpacing::measure(kind, &text_style, &font_collection),
            text_style,
            font_collection,
        })
    }
}

impl ResourceAllocator for Allocator {
    type PathBuilder = RendererPathBuilder;
    type Path = RendererPath;
    type Image = RendererImage;
    type Font = Rc<RendererFont>;
    type Label = RendererLabel;

    fn path_builder(&mut self) -> Self::PathBuilder {
        RendererPathBuilder(PathBuilder::new())
    }

    fn create_image(&mut self, data: &[u8]) -> Option<Self::Image> {
        RendererImage::decode(data, None)
    }

    fn create_font(&mut self, font: Option<&LayoutFont>, kind: FontKind) -> Self::Font {
        RendererFont::new(
            kind,
            layout_fonts::text_style(font, kind),
            self.fonts.collection(),
        )
    }

    fn create_label(
        &mut self,
        text: &str,
        font: &mut Self::Font,
        max_width: Option<f32>,
    ) -> Self::Label {
        build_label(text, font, max_width)
    }

    fn update_label(
        &mut self,
        label: &mut Self::Label,
        text: &str,
        font: &mut Self::Font,
        max_width: Option<f32>,
    ) {
        *label = build_label(text, font, max_width);
    }
}
