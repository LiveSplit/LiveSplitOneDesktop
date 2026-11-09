//! Text layout: font selection, styled runs, paragraphs and their geometry.
//!
//! Plain values used to configure and query paragraphs (alignment, decoration,
//! font style, hit-test results, line metrics) are defined here; fonts, styles
//! and paragraphs are backend resources re-exported from the selected backend.
//!
//! Paragraph offsets follow the Skia paragraph API the GUI was written against,
//! and callers convert explicitly: range queries ([`Paragraph::get_rects_for_range`]),
//! hit tests ([`Paragraph::get_glyph_position_at_coordinate`]) and word
//! boundaries and [`LineMetrics`] indices use UTF-16 code units, while
//! [`Paragraph::get_line_number_at`] takes a UTF-8 byte offset. A backend must
//! keep both.

use crate::graphics::Rect;
use std::ops::{BitOr, BitOrAssign};

pub use crate::graphics::skia::text::{
    FontCollection, FontContext, FontMgr, Paragraph, ParagraphBuilder, ParagraphStyle, TextStyle,
    Typeface,
};

/// Horizontal alignment of lines within the paragraph's layout width.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextAlign {
    #[default]
    Left,
    Right,
    Center,
    Justify,
    Start,
    End,
}

/// Lines drawn through or along text, combinable with `|`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextDecoration(u8);

impl TextDecoration {
    pub const NO_DECORATION: Self = Self(0);
    pub const UNDERLINE: Self = Self(1);
    pub const OVERLINE: Self = Self(2);
    pub const LINE_THROUGH: Self = Self(4);

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl BitOr for TextDecoration {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for TextDecoration {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

/// How glyph coverage is antialiased.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FontEdging {
    Alias,
    #[default]
    AntiAlias,
    SubpixelAntiAlias,
}

/// A font weight from 100 (thin) to 1000 (extra black); 400 is normal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Weight(i32);

impl Weight {
    pub const INVISIBLE: Self = Self(0);
    pub const THIN: Self = Self(100);
    pub const EXTRA_LIGHT: Self = Self(200);
    pub const LIGHT: Self = Self(300);
    pub const NORMAL: Self = Self(400);
    pub const MEDIUM: Self = Self(500);
    pub const SEMI_BOLD: Self = Self(600);
    pub const BOLD: Self = Self(700);
    pub const EXTRA_BOLD: Self = Self(800);
    pub const BLACK: Self = Self(900);
    pub const EXTRA_BLACK: Self = Self(1000);
}

impl From<i32> for Weight {
    fn from(weight: i32) -> Self {
        Self(weight)
    }
}

impl From<Weight> for i32 {
    fn from(weight: Weight) -> Self {
        weight.0
    }
}

/// A font width (stretch) from 1 (ultra condensed) to 9 (ultra expanded).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Width(i32);

impl Width {
    pub const ULTRA_CONDENSED: Self = Self(1);
    pub const EXTRA_CONDENSED: Self = Self(2);
    pub const CONDENSED: Self = Self(3);
    pub const SEMI_CONDENSED: Self = Self(4);
    pub const NORMAL: Self = Self(5);
    pub const SEMI_EXPANDED: Self = Self(6);
    pub const EXPANDED: Self = Self(7);
    pub const EXTRA_EXPANDED: Self = Self(8);
    pub const ULTRA_EXPANDED: Self = Self(9);
}

impl From<Width> for i32 {
    fn from(width: Width) -> Self {
        width.0
    }
}

/// Upright, italic or oblique glyphs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Slant {
    #[default]
    Upright,
    Italic,
    Oblique,
}

/// The weight, width and slant used to pick a face from a family.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FontStyle {
    weight: Weight,
    width: Width,
    slant: Slant,
}

impl Default for FontStyle {
    fn default() -> Self {
        Self::normal()
    }
}

impl FontStyle {
    pub const fn new(weight: Weight, width: Width, slant: Slant) -> Self {
        Self {
            weight,
            width,
            slant,
        }
    }

    pub const fn normal() -> Self {
        Self::new(Weight::NORMAL, Width::NORMAL, Slant::Upright)
    }

    pub const fn bold() -> Self {
        Self::new(Weight::BOLD, Width::NORMAL, Slant::Upright)
    }

    pub const fn italic() -> Self {
        Self::new(Weight::NORMAL, Width::NORMAL, Slant::Italic)
    }

    pub const fn bold_italic() -> Self {
        Self::new(Weight::BOLD, Width::NORMAL, Slant::Italic)
    }

    pub const fn weight(self) -> Weight {
        self.weight
    }

    pub const fn width(self) -> Width {
        self.width
    }

    pub const fn slant(self) -> Slant {
        self.slant
    }
}

/// Vertical metrics of a font at a size, in logical units with y down: the
/// ascent and top are negative above the baseline.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FontMetrics {
    /// The greatest extent above the baseline of any glyph.
    pub top: f32,
    /// The recommended distance above the baseline.
    pub ascent: f32,
    /// The recommended distance below the baseline.
    pub descent: f32,
    /// The greatest extent below the baseline of any glyph.
    pub bottom: f32,
    /// The recommended gap between lines.
    pub leading: f32,
}

/// How tall the rectangles from a range query are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RectHeightStyle {
    /// The glyphs' own ascent and descent.
    #[default]
    Tight,
    /// The tallest run on each line.
    Max,
    /// The full line height, with the spacing split above and below.
    IncludeLineSpacingMiddle,
    /// The full line height, with the spacing above.
    IncludeLineSpacingTop,
    /// The full line height, with the spacing below.
    IncludeLineSpacingBottom,
    /// The strut's height.
    Strut,
}

/// How wide the rectangles from a range query are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RectWidthStyle {
    /// Exactly the glyphs' advances.
    #[default]
    Tight,
    /// Extended to the paragraph edge on lines the range continues past.
    Max,
}

/// The writing direction of a run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextDirection {
    RTL,
    #[default]
    LTR,
}

/// A rectangle covering part of a paragraph, with its run direction.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextBox {
    pub rect: Rect,
    pub direct: TextDirection,
}

/// Which side of a position a hit belongs to at a line or direction break.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Affinity {
    Upstream,
    #[default]
    Downstream,
}

/// A hit-test result: a UTF-16 offset into the paragraph text and its affinity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PositionWithAffinity {
    pub position: i32,
    pub affinity: Affinity,
}

/// One laid-out line. Indices are UTF-16 offsets into the paragraph text;
/// distances are logical units, kept in `f64` like the native metrics. The
/// last line reports a hard break, as if the text ended with a newline.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LineMetrics {
    pub start_index: usize,
    pub end_index: usize,
    pub end_excluding_whitespaces: usize,
    pub end_including_newline: usize,
    pub hard_break: bool,
    /// Distance from the baseline to the top of the line (positive).
    pub ascent: f64,
    /// Distance from the baseline to the bottom of the line (positive).
    pub descent: f64,
    pub unscaled_ascent: f64,
    pub height: f64,
    pub width: f64,
    pub left: f64,
    /// The baseline's distance from the paragraph top.
    pub baseline: f64,
    pub line_number: usize,
}

/// Which baseline a placeholder aligns with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextBaseline {
    #[default]
    Alphabetic,
    Ideographic,
}

/// Where an inline placeholder sits vertically within its line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PlaceholderAlignment {
    #[default]
    Baseline,
    AboveBaseline,
    BelowBaseline,
    Top,
    Bottom,
    Middle,
}

/// An inline box reserved in a paragraph, e.g. for an image.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlaceholderStyle {
    pub width: f32,
    pub height: f32,
    pub alignment: PlaceholderAlignment,
    pub baseline: TextBaseline,
    /// The distance from the box top to its baseline, for baseline alignment.
    pub baseline_offset: f32,
}

impl PlaceholderStyle {
    pub const fn new(
        width: f32,
        height: f32,
        alignment: PlaceholderAlignment,
        baseline: TextBaseline,
        offset: f32,
    ) -> Self {
        Self {
            width,
            height,
            alignment,
            baseline,
            baseline_offset: offset,
        }
    }
}
