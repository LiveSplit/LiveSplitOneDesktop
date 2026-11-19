//! Translate a core layout font into paragraph style for scenes and previews.
//! Callers shape with the surface's font collection and choose the display size.

use livesplit_core::{
    rendering::FontKind,
    settings::{Font as LayoutFont, FontStretch as LayoutStretch, FontStyle as LayoutStyle},
};
use livesplit_gui::{
    FontContext,
    graphics::text::{FontEdging, FontStyle, Slant, TextStyle, Weight, Width},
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
