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
        content::typography::{intrinsic_line, intrinsic_size, make_text_style},
    },
};
use std::rc::Rc;

/// A single line at its intrinsic width. The dropdown clips this label before
/// the disclosure arrow. Accepting only this type keeps custom picker faces
/// from introducing wrapping or ellipses through a caller-shaped paragraph.
pub struct DropdownLabel {
    line: Option<Paragraph>,
    text: Rc<str>,
}

impl DropdownLabel {
    /// Use the supplied font for the value, including its weight and slant.
    pub fn styled(fonts: &FontContext, text: &str, style: &TextStyle) -> Self {
        Self {
            line: (!text.is_empty()).then(|| intrinsic_line(fonts, text, style)),
            text: text.into(),
        }
    }

    pub(crate) fn measure(&self) -> Measure {
        self.line
            .as_ref()
            .map_or_else(Measure::default, intrinsic_size)
    }

    pub(crate) fn paint(&self, canvas: &Canvas, bounds: Rect) -> Option<Rc<str>> {
        if let Some(line) = &self.line {
            let save = canvas.save();
            canvas.clip_rect(bounds, true);
            let y = bounds.top + ((bounds.height() - line.height()) * 0.5).max(0.0);
            line.paint(canvas, Point::new(bounds.left, y));
            canvas.restore_to_count(save);
            if line.longest_line() > bounds.width() || line.is_truncated() {
                return Some(self.text.clone());
            }
        }
        None
    }
}

/// Reuses a standard dropdown label across measurements, paints and resizes.
/// The clip width belongs to the field and does not affect shaping.
#[derive(Default)]
pub struct DropdownLabelCache(Option<Cached>);

struct Cached {
    label: DropdownLabel,
    fonts: LayoutFonts,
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
            entry.label.text.as_ref() != text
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
                    size: style.font_size,
                    families: style.font_families,
                    color,
                }
            })
            .label
    }
}
