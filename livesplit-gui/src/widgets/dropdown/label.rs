//! The selected value of a closed dropdown. Font previews can supply a text
//! style, but only the field decides how a label fits. Open lists lay out
//! their option rows independently.

use crate::{
    FontContext,
    graphics::{
        Canvas, Color, Point, Rect,
        text::{LayoutFonts, Paragraph, TextStyle},
    },
    widgets::{
        DropdownStyle, Measure,
        text::{intrinsic_line, intrinsic_size, make_text_style},
    },
};

/// A single line at its intrinsic width. The dropdown clips this label before
/// the disclosure arrow. Accepting only this type keeps custom picker faces
/// from introducing wrapping or ellipses through a caller-shaped paragraph.
pub struct DropdownLabel(Option<Paragraph>);

impl DropdownLabel {
    /// Use the supplied font for the value, including its weight and slant.
    pub fn styled(fonts: &FontContext, text: &str, style: &TextStyle) -> Self {
        Self((!text.is_empty()).then(|| intrinsic_line(fonts, text, style)))
    }

    pub(crate) fn measure(&self) -> Measure {
        self.0
            .as_ref()
            .map_or_else(Measure::default, intrinsic_size)
    }

    pub(crate) fn paint(&self, canvas: &Canvas, bounds: Rect) {
        if let Some(line) = &self.0 {
            let save = canvas.save();
            canvas.clip_rect(bounds, true);
            let y = bounds.top + ((bounds.height() - line.height()) * 0.5).max(0.0);
            line.paint(canvas, Point::new(bounds.left, y));
            canvas.restore_to_count(save);
        }
    }
}

/// Reuses a standard dropdown label across measurements, paints and resizes.
/// The clip width belongs to the field and does not affect shaping.
#[derive(Default)]
pub struct DropdownLabelCache(Option<Cached>);

struct Cached {
    label: DropdownLabel,
    fonts: LayoutFonts,
    text: String,
    size: f32,
    families: &'static [&'static str],
    color: Color,
}

impl DropdownLabelCache {
    /// Shape the value again only if its text, paint or font context changed.
    pub fn get(
        &mut self,
        fonts: &FontContext,
        text: &str,
        style: &DropdownStyle,
        color: Color,
    ) -> &DropdownLabel {
        self.0.take_if(|entry| {
            entry.text != text
                || entry.size != style.font_size
                || entry.families != style.font_families
                || entry.color != color
                || !entry.fonts.matches(fonts)
        });
        &self
            .0
            .get_or_insert_with(|| {
                let run = make_text_style(style.font_size, style.font_families, color);
                Cached {
                    label: DropdownLabel::styled(fonts, text, &run),
                    fonts: LayoutFonts::new(fonts),
                    text: text.to_owned(),
                    size: style.font_size,
                    families: style.font_families,
                    color,
                }
            })
            .label
    }
}
