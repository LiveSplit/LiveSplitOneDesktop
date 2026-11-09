//! Core resource allocation using the renderer's private graphics resource storage.
//!
//! Owns path building, image decoding/mipmaps and font selection/style setup, plus
//! the allocator's label creation/update forwarding. Label shaping belongs to
//! labels; scene drawing belongs to scene. Callers retain the parent module's
//! UI-thread confinement and must not reorder resource sharing or allocation.

use crate::scene_renderer::{
    Allocator, DecodedImage, RendererFont, RendererImage, RendererLabel, RendererPath,
    RendererPathBuilder, labels::build_label,
};
use livesplit_core::{
    rendering::{
        FontKind, Image as RendererImageTrait, PathBuilder as RendererPathBuilderTrait,
        ResourceAllocator, SharedOwnership, TEXT_FONT, TIMER_FONT,
    },
    settings::{Font as LayoutFont, FontStretch as LayoutStretch, FontStyle as LayoutStyle},
};
use livesplit_gui::{
    FontContext,
    graphics::{
        AlphaType, ColorType, Image, ImageInfo, PathBuilder,
        text::{FontEdging, FontStyle, Slant, TextStyle, Typeface, Weight, Width},
    },
};
use std::{ops::Deref, rc::Rc};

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
        let fonts = fonts.clone();
        let default_text_typeface = fonts
            .manager()
            .new_from_bytes(TEXT_FONT, None)
            .expect("embedded text font should load");
        let default_timer_typeface = fonts
            .manager()
            .new_from_bytes(TIMER_FONT, None)
            .expect("embedded timer font should load");

        Self {
            fonts,
            default_text_typeface,
            default_timer_typeface,
        }
    }

    fn fallback_family_name(kind: FontKind) -> &'static str {
        match kind {
            FontKind::Timer => "LiveSplit Timer",
            FontKind::Times | FontKind::Text => "Fira Sans",
        }
    }

    fn match_typeface(&self, font: Option<&LayoutFont>, kind: FontKind) -> Typeface {
        let fallback = match kind {
            FontKind::Timer => self.default_timer_typeface.clone(),
            FontKind::Times | FontKind::Text => self.default_text_typeface.clone(),
        };

        let Some(font) = font else {
            return fallback;
        };

        let slant = match font.style {
            LayoutStyle::Normal => Slant::Upright,
            LayoutStyle::Italic => Slant::Italic,
            LayoutStyle::Oblique => Slant::Oblique,
        };

        let width = match font.stretch {
            LayoutStretch::UltraCondensed => Width::ULTRA_CONDENSED,
            LayoutStretch::ExtraCondensed => Width::EXTRA_CONDENSED,
            LayoutStretch::Condensed => Width::CONDENSED,
            LayoutStretch::SemiCondensed => Width::SEMI_CONDENSED,
            LayoutStretch::Normal => Width::NORMAL,
            LayoutStretch::SemiExpanded => Width::SEMI_EXPANDED,
            LayoutStretch::Expanded => Width::EXPANDED,
            LayoutStretch::ExtraExpanded => Width::EXTRA_EXPANDED,
            LayoutStretch::UltraExpanded => Width::ULTRA_EXPANDED,
        };

        let style = FontStyle::new(Weight::from(font.weight.to_u16() as i32), width, slant);

        self.fonts
            .manager()
            .match_family_style(&font.family, style)
            .unwrap_or(fallback)
    }

    fn build_text_style(
        &self,
        font: Option<&LayoutFont>,
        kind: FontKind,
        typeface: &Typeface,
    ) -> TextStyle {
        let mut text_style = TextStyle::new();
        let fallback_family = Self::fallback_family_name(kind);
        let generic_family = if kind.is_monospaced() {
            "monospace"
        } else {
            "sans-serif"
        };

        text_style.set_typeface(Some(typeface.clone()));
        text_style.set_font_size(1.0);
        text_style.set_font_edging(FontEdging::AntiAlias);
        text_style.set_subpixel(true);

        let (font_style, families) = if let Some(font) = font {
            let slant = match font.style {
                LayoutStyle::Normal => Slant::Upright,
                LayoutStyle::Italic => Slant::Italic,
                LayoutStyle::Oblique => Slant::Oblique,
            };

            let width = match font.stretch {
                LayoutStretch::UltraCondensed => Width::ULTRA_CONDENSED,
                LayoutStretch::ExtraCondensed => Width::EXTRA_CONDENSED,
                LayoutStretch::Condensed => Width::CONDENSED,
                LayoutStretch::SemiCondensed => Width::SEMI_CONDENSED,
                LayoutStretch::Normal => Width::NORMAL,
                LayoutStretch::SemiExpanded => Width::SEMI_EXPANDED,
                LayoutStretch::Expanded => Width::EXPANDED,
                LayoutStretch::ExtraExpanded => Width::EXTRA_EXPANDED,
                LayoutStretch::UltraExpanded => Width::ULTRA_EXPANDED,
            };

            (
                FontStyle::new(Weight::from(font.weight.to_u16() as i32), width, slant),
                vec![
                    font.family.clone(),
                    fallback_family.to_owned(),
                    generic_family.to_owned(),
                ],
            )
        } else {
            let default_weight = match kind {
                FontKind::Text => Weight::NORMAL,
                FontKind::Timer | FontKind::Times => Weight::BOLD,
            };

            (
                FontStyle::new(default_weight, Width::NORMAL, Slant::Upright),
                vec![fallback_family.to_owned(), generic_family.to_owned()],
            )
        };

        text_style.set_font_style(font_style);
        text_style.set_font_families(&families);

        if kind.is_monospaced() {
            text_style.add_font_feature("kern", 0);
            text_style.add_font_feature("liga", 0);
            text_style.add_font_feature("clig", 0);
            text_style.add_font_feature("tnum", 1);
        }

        text_style
    }
}

impl ResourceAllocator for Allocator {
    type PathBuilder = RendererPathBuilder;
    type Path = RendererPath;
    type Image = RendererImage;
    type Font = RendererFont;
    type Label = RendererLabel;

    fn path_builder(&mut self) -> Self::PathBuilder {
        RendererPathBuilder(PathBuilder::new())
    }

    fn create_image(&mut self, data: &[u8]) -> Option<Self::Image> {
        let mut rgba = image::load_from_memory(data).ok()?.to_rgba8();

        for [r, g, b, a] in rgba.as_chunks_mut().0 {
            let alpha = *a as u16;
            *r = ((*r as u16 * alpha) / 255) as u8;
            *g = ((*g as u16 * alpha) / 255) as u8;
            *b = ((*b as u16 * alpha) / 255) as u8;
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
            aspect_ratio: width as f32 / height as f32,
        })))
    }

    fn create_font(&mut self, font: Option<&LayoutFont>, kind: FontKind) -> Self::Font {
        let typeface = self.match_typeface(font, kind);
        let text_style = self.build_text_style(font, kind, &typeface);
        let font_collection = self.fonts.collection();

        RendererFont {
            text_style,
            font_collection,
        }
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
