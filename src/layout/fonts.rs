//! Translate a core layout font into paragraph style for scenes and previews.
//! Callers shape with the surface's font collection and choose the display size.

use livesplit_core::{
    rendering::FontKind,
    settings::{Font as LayoutFont, FontStretch as LayoutStretch, FontStyle as LayoutStyle},
};
use livesplit_gui::{
    FontContext,
    graphics::text::{
        FontCollection, FontEdging, FontStyle, ParagraphBuilder, ParagraphStyle, PlaceholderStyle,
        Slant, TextStyle, Weight, Width,
    },
};

// Registered aliases in the GUI's paragraph font collection.
const TIMER_FAMILY: &str = "LiveSplit Timer";
pub const TEXT_FAMILY: &str = "Fira Sans";

/// The chooser sorts and deduplicates these names, including when a bundled
/// family is also installed on the machine.
pub fn families(fonts: &FontContext) -> impl Iterator<Item = String> + '_ {
    [TEXT_FAMILY, TIMER_FAMILY]
        .into_iter()
        .map(str::to_owned)
        .chain(fonts.manager().family_names())
}

/// Supply families in preference order. The paragraph collection knows both
/// the bundled and installed faces. Preselecting a fallback typeface through
/// the system manager would hide bundled families that are not installed.
pub fn text_style(font: Option<&LayoutFont>, kind: FontKind) -> TextStyle {
    let (family, weight) = match kind {
        FontKind::Timer => (TIMER_FAMILY, Weight::BOLD),
        FontKind::Times => (TEXT_FAMILY, Weight::BOLD),
        FontKind::Text => (TEXT_FAMILY, Weight::NORMAL),
    };
    let generic = if kind.is_monospaced() {
        "monospace"
    } else {
        "sans-serif"
    };
    let mut text_style = TextStyle::new();
    let style = if let Some(font) = font {
        text_style.set_font_families(&[font.family.as_str(), family, generic]);
        face_style(font)
    } else {
        text_style.set_font_families(&[family, generic]);
        FontStyle::new(weight, Width::NORMAL, Slant::Upright)
    };
    text_style.set_font_size(1.0);
    text_style.set_font_edging(FontEdging::AntiAlias);
    text_style.set_subpixel(true);
    text_style.set_font_style(style);

    if kind.is_monospaced() {
        text_style.add_font_feature("kern", 0);
        text_style.add_font_feature("liga", 0);
        text_style.add_font_feature("clig", 0);
        text_style.add_font_feature("tnum", 1);
    }

    text_style
}

fn face_style(font: &LayoutFont) -> FontStyle {
    FontStyle::new(
        Weight::from(font.weight.to_u16() as i32),
        width(font.stretch),
        slant(font.style),
    )
}

/// Horizontal insets for display-only time digits. Measure after OpenType face
/// selection and shaping: a font can accept a tabular-figures request yet
/// still supply proportional digits. Insets are in the given style's units.
#[derive(Default)]
pub struct DigitSpacing(Option<[f32; 10]>);

impl DigitSpacing {
    /// Text faces skip the probe. For numeric faces the paragraph builder must
    /// use this same collection, style and size when adding the sample or label.
    pub fn measure(kind: FontKind, style: &TextStyle, fonts: &FontCollection) -> Self {
        if !kind.is_monospaced() {
            return Self::default();
        }

        let paragraph = ParagraphStyle::new();
        let advances = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"].map(|digit| {
            let mut builder = ParagraphBuilder::new(&paragraph, fonts.clone());
            builder.push_style(style).add_text(digit).pop();
            let mut shaped = builder.build();
            shaped.layout(f32::INFINITY);
            shaped.longest_line()
        });
        let widest = advances.into_iter().fold(0.0, f32::max);
        Self(
            advances
                .iter()
                .any(|&width| width < widest)
                .then(|| advances.map(|width| (widest - width) * 0.5)),
        )
    }

    /// Add a label to the current style. Its digits stay in the same paragraph
    /// as the punctuation, so gradients, shadows and alignment all see one
    /// coordinate system. Adjacent half-insets share a single inline space.
    pub fn add_text(&self, builder: &mut ParagraphBuilder, text: &str) {
        let Some(insets) = &self.0 else {
            builder.add_text(text);
            return;
        };

        let leading_insets = text.char_indices().map(|(index, ch)| {
            let inset = ch.to_digit(10).map_or(0.0, |digit| insets[digit as usize]);
            (index, inset)
        });
        let mut start = 0;
        let mut trailing = 0.0;
        // Include the boundary after the last character so a final digit gets
        // the same right bearing as it would before a decimal separator.
        for (index, leading) in leading_insets.chain([(text.len(), 0.0)]) {
            let space = trailing + leading;
            trailing = leading;
            if space > 0.0 {
                builder
                    .add_text(&text[start..index])
                    .add_placeholder(&PlaceholderStyle {
                        width: space,
                        ..Default::default()
                    });
                start = index;
            }
        }

        builder.add_text(&text[start..]);
    }
}

pub fn slant(style: LayoutStyle) -> Slant {
    match style {
        LayoutStyle::Normal => Slant::Upright,
        LayoutStyle::Italic => Slant::Italic,
        LayoutStyle::Oblique => Slant::Oblique,
    }
}

pub fn width(stretch: LayoutStretch) -> Width {
    match stretch {
        LayoutStretch::UltraCondensed => Width::ULTRA_CONDENSED,
        LayoutStretch::ExtraCondensed => Width::EXTRA_CONDENSED,
        LayoutStretch::Condensed => Width::CONDENSED,
        LayoutStretch::SemiCondensed => Width::SEMI_CONDENSED,
        LayoutStretch::Normal => Width::NORMAL,
        LayoutStretch::SemiExpanded => Width::SEMI_EXPANDED,
        LayoutStretch::Expanded => Width::EXPANDED,
        LayoutStretch::ExtraExpanded => Width::EXTRA_EXPANDED,
        LayoutStretch::UltraExpanded => Width::ULTRA_EXPANDED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use livesplit_gui::graphics::text::FontMgr;

    #[test]
    fn native_tabular_figures_need_no_extra_spacing() {
        let fonts = FontContext::new(FontMgr::new()).collection();
        for kind in [FontKind::Timer, FontKind::Times] {
            let style = text_style(None, kind);
            assert!(DigitSpacing::measure(kind, &style, &fonts).0.is_none());
        }
    }
}
