//! Text layout: font selection, styled runs, paragraphs and their geometry.
//!
//! Plain values used to configure and query paragraphs (alignment, decoration,
//! font style, hit-test results, line metrics) are defined here; fonts, styles
//! and paragraphs are backend resources re-exported from the selected backend.
//! Word boundaries are not a paragraph query: editing finds them in the text
//! itself with the shared ICU4X analysis in `crate::text::words`, under each
//! platform's movement policy, independently of the renderer.
//!
//! Paragraph offsets follow the Skia paragraph API the GUI was written against,
//! and callers convert explicitly: range queries ([`Paragraph::get_rects_for_range`]),
//! hit tests ([`Paragraph::get_glyph_position_at_coordinate`]) and
//! [`LineMetrics`] indices use UTF-16 code units, while
//! [`Paragraph::get_line_number_at`] takes a UTF-8 byte offset. A backend must
//! keep both.

use crate::graphics::{Rect, backend::text::FamilyMatcher};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ops::{BitOr, BitOrAssign},
    rc::Rc,
};

pub use crate::graphics::backend::text::{
    FontCollection, FontContext, FontMgr, Paragraph, ParagraphBuilder, ParagraphStyle, TextStyle,
    Typeface,
};

impl FontContext {
    /// Lay out text for `locale`, a BCP 47 tag such as `ja-JP` or `zh-Hant`:
    /// the application's UI language. It becomes the default locale of the
    /// font collections this context hands out from now on; paragraphs built
    /// from a collection obtained earlier, and text styles that set their own
    /// locale, are unaffected. The backend passes the locale to its paragraph
    /// layout (DirectWrite's text format, Skia's paragraph styles), where it
    /// decides font fallback and so the glyph forms of Han characters shared
    /// by Chinese, Japanese and Korean. Paragraphs already built keep their
    /// locale: the GUI's caches of shaped text compare
    /// [`FontContext::locale_generation`] and shape again, while an
    /// application rebuilds the paragraphs it keeps itself.
    pub fn set_locale(&self, locale: &str) {
        self.layout_locale().set(locale);
    }

    /// The locale new paragraphs are laid out for, as last set.
    pub fn locale(&self) -> Rc<str> {
        self.layout_locale().tag()
    }

    /// Changes whenever [`FontContext::set_locale`] changes the locale, so a
    /// cache can tell that its paragraphs were laid out for another language.
    pub fn locale_generation(&self) -> u64 {
        self.layout_locale().generation()
    }

    /// Styles advertised by the selected family, with bundled aliases resolved
    /// in paragraph lookup order. Missing or invalid names have no faces.
    pub fn family_styles(&self, family: &str) -> Vec<FontStyle> {
        self.match_family(family)
            .map_or_else(Vec::new, |f| f.advertised)
    }

    /// Resolve a named family in paragraph lookup order. Missing families
    /// have no variants even when their characters can use a fallback font.
    pub fn match_family(&self, family: &str) -> Option<FamilyStyles> {
        // A saved layout can contain a NUL that a native name lookup would
        // truncate or reject. It must not match a different family.
        if family.is_empty() || family.as_bytes().contains(&0) {
            return None;
        }

        let mut matcher = self.family_matcher(family)?;
        Some(FamilyStyles {
            advertised: matcher.advertised_styles(),
            matcher,
        })
    }
}

/// Independent style choices for one named family on the active backend.
/// Retains the native family so a chooser can query its options together.
pub struct FamilyStyles {
    advertised: Vec<FontStyle>,
    matcher: FamilyMatcher,
}

impl FamilyStyles {
    /// A matching weight from the family or its backend. A synthetic Bold
    /// satisfies Bold even if several other weight requests fall back to it.
    pub fn supports_weight(&mut self, weight: Weight) -> bool {
        self.advertised.iter().any(|f| f.weight() == weight)
            || self
                .matcher
                .rendered_style(FontStyle::new(weight, Width::NORMAL, Slant::Upright))
                .is_some_and(|f| f.weight() == weight)
    }

    /// Italic and oblique may substitute for each other. Both produce
    /// visibly slanted text, including when the backend synthesizes it.
    pub fn supports_slant(&mut self, slant: Slant) -> bool {
        self.advertised.iter().any(|f| f.slant() == slant)
            || self
                .matcher
                .rendered_style(FontStyle::new(Weight::NORMAL, Width::NORMAL, slant))
                .is_some_and(|f| (f.slant() == Slant::Upright) == (slant == Slant::Upright))
    }

    /// A stretch requires a matching width from the family or its matcher.
    pub fn supports_width(&mut self, width: Width) -> bool {
        self.advertised.iter().any(|f| f.width() == width)
            || self
                .matcher
                .rendered_style(FontStyle::new(Weight::NORMAL, width, Slant::Upright))
                .is_some_and(|f| f.width() == width)
    }
}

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

/// How a window may antialias its text.
///
/// Subpixel (ClearType) antialiasing tints glyph edges per color channel for
/// the display's subpixel layout. It is only correct on opaque pixels shown at
/// their native resolution, so it is a preference: backends that cannot
/// honor it, and transparent surfaces, use grayscale. Windows that are
/// captured or scaled elsewhere (a timer on a stream) should ask for grayscale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextAntialiasing {
    Grayscale,
    Subpixel,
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

    /// SkParagraph's OneLineShaper requests synthetic bold for semibold and
    /// heavier text when the matched face is at least two weight steps lighter.
    /// The DirectWrite backend follows this policy for explicitly bound faces.
    pub(crate) fn needs_emboldening(self, matched: Self) -> bool {
        const TWO_WEIGHT_STEPS: i32 = 200;
        self >= Self::SEMI_BOLD && self.0.saturating_sub(matched.0) >= TWO_WEIGHT_STEPS
    }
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

impl From<i32> for Width {
    fn from(width: i32) -> Self {
        Self(width.clamp(1, 9))
    }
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

    /// The normal-width style for text that is bold, italic, both or
    /// neither, for styles that keep the two emphases as separate flags.
    /// Weight and slant are one value, so setting them one at a time would
    /// let the second replace the first.
    pub const fn from_emphasis(bold: bool, italic: bool) -> Self {
        Self::new(
            if bold { Weight::BOLD } else { Weight::NORMAL },
            Width::NORMAL,
            if italic {
                Slant::Italic
            } else {
                Slant::Upright
            },
        )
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
    /// Distance from the baseline to the top of the line's font extent (positive).
    pub ascent: f64,
    /// Distance from the baseline to the bottom of the line (positive).
    pub descent: f64,
    pub unscaled_ascent: f64,
    /// Allocated line height after layout rounding. The line ends at
    /// `baseline + descent` and starts one allocated height above that edge.
    pub height: f64,
    pub width: f64,
    pub left: f64,
    /// The baseline's distance from the paragraph top.
    pub baseline: f64,
    pub line_number: usize,
}

/// The right edge of one line's text without its trailing whitespace, or
/// negative infinity for a line with no other text. Backends cache only lines
/// requested by callers: a caret in a long field must not query every line.
///
/// It comes from the lines' glyph boxes, not from line widths: Skia measures
/// a line of nothing but whitespace with the whitespace, and the widest line
/// says nothing about the others. Text editing limits a line's caret and
/// selection with it on every frame (see `text_input::geometry`), so it is
/// computed on demand, once per requested line and layout.
pub(crate) fn visible_line_right(paragraph: &Paragraph, line: usize) -> Option<f32> {
    let line = paragraph.get_line_metrics_at(line)?;
    Some(
        paragraph
            .get_rects_for_range(
                line.start_index..line.end_excluding_whitespaces,
                RectHeightStyle::Tight,
                RectWidthStyle::Tight,
            )
            .iter()
            .fold(f32::NEG_INFINITY, |right, text_box| {
                right.max(text_box.rect.right)
            }),
    )
}

/// Sparse, per-layout line edges. The common caret-only query fits inline,
/// without allocating another cache when Skia prepares a fresh field paragraph.
/// Selections allocate only for additional queried lines, never all document
/// lines. Callers invalidate this storage whenever their layout changes.
#[derive(Default)]
pub(crate) struct LineRightCache {
    first: Cell<Option<(usize, f32)>>,
    additional: RefCell<HashMap<usize, f32>>,
}

impl LineRightCache {
    pub(crate) fn get_or_compute(
        &self,
        line: usize,
        compute: impl FnOnce() -> Option<f32>,
    ) -> Option<f32> {
        match self.first.get() {
            Some((cached, right)) if cached == line => return Some(right),
            None => {
                let right = compute()?;
                self.first.set(Some((line, right)));
                return Some(right);
            }
            Some(_) => {}
        }
        if let Some(&right) = self.additional.borrow().get(&line) {
            return Some(right);
        }
        // Release the cache borrow before querying the paragraph: its range
        // geometry may itself consult other retained layout resources.
        let right = compute()?;
        self.additional.borrow_mut().insert(line, right);
        Some(right)
    }

    #[cfg(skia_backend)]
    pub(crate) fn clear(&mut self) {
        self.first.set(None);
        self.additional.get_mut().clear();
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        usize::from(self.first.get().is_some()) + self.additional.borrow().len()
    }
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

/// Paragraph contracts every backend must keep, checked through the shared
/// API with the bundled fonts, so they need no installed fonts or display.
/// The locale paragraphs are laid out for until the application sets one:
/// the locale DirectWrite has always used here. Skia only takes it as a hint
/// for font fallback.
const DEFAULT_LOCALE: &str = "en-US";

/// The language paragraphs are laid out for, as a BCP 47 tag, shared by the
/// handles of one font context.
///
/// Font fallback and shaping depend on it: Japanese, Simplified and
/// Traditional Chinese and Korean share Han code points whose glyphs differ,
/// and a renderer only picks the right font and forms when it knows the
/// language. Each change bumps a generation that paragraph caches compare
/// (see [`LayoutFonts`]); the font context's identity stays the same.
pub(crate) struct LayoutLocale {
    tag: RefCell<Rc<str>>,
    generation: Cell<u64>,
}

impl LayoutLocale {
    pub(crate) fn new() -> Self {
        Self {
            tag: RefCell::new(DEFAULT_LOCALE.into()),
            generation: Cell::new(0),
        }
    }

    /// The current tag. Cloning it shares the allocation.
    pub(crate) fn tag(&self) -> Rc<str> {
        self.tag.borrow().clone()
    }

    /// Lay out new paragraphs for `tag`. An unchanged tag keeps the
    /// generation, so caches stay valid.
    pub(crate) fn set(&self, tag: &str) {
        if *self.tag.borrow().as_ref() != *tag {
            *self.tag.borrow_mut() = tag.into();
            self.generation.set(self.generation.get() + 1);
        }
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation.get()
    }
}

/// The font inputs a cache's paragraphs were built with: the font context
/// (resource identity) and its locale generation. A locale change keeps the
/// context but invalidates paragraphs shaped for the previous language.
#[derive(Clone)]
pub struct LayoutFonts {
    fonts: FontContext,
    locale_generation: u64,
}

impl LayoutFonts {
    pub fn new(fonts: &FontContext) -> Self {
        Self {
            fonts: fonts.clone(),
            locale_generation: fonts.locale_generation(),
        }
    }

    /// The font context the paragraphs were built with.
    pub(crate) fn fonts(&self) -> &FontContext {
        &self.fonts
    }

    /// Whether paragraphs built with these inputs are still valid for `fonts`.
    pub fn matches(&self, fonts: &FontContext) -> bool {
        self.fonts.shares_resources(fonts) && self.locale_generation == fonts.locale_generation()
    }
}

#[cfg(test)]
mod tests {
    use crate::graphics::{
        Canvas, surfaces,
        text::{
            FontContext, FontMgr, FontStyle, Paragraph, ParagraphBuilder, ParagraphStyle,
            RectHeightStyle, RectWidthStyle, Slant, TextStyle, Typeface, Weight, Width,
        },
    };

    /// Values reported by SkParagraph, which layout code was written against,
    /// match to this precision (logical units).
    const METRIC_TOLERANCE: f32 = 0.01;

    #[test]
    fn emphasis_flags_pick_the_matching_named_style() {
        assert_eq!(FontStyle::from_emphasis(false, false), FontStyle::normal());
        assert_eq!(FontStyle::from_emphasis(true, false), FontStyle::bold());
        assert_eq!(FontStyle::from_emphasis(false, true), FontStyle::italic());
        assert_eq!(
            FontStyle::from_emphasis(true, true),
            FontStyle::bold_italic()
        );
    }

    #[track_caller]
    fn paragraph(fonts: &FontContext, family: &str, size: f32, text: &str) -> Paragraph {
        let mut text_style = TextStyle::new();
        text_style.set_font_families(&[family]).set_font_size(size);
        let mut paragraph_style = ParagraphStyle::new();
        paragraph_style.set_text_style(&text_style);
        let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
        builder.add_text(text);
        let mut paragraph = builder.build();
        paragraph.layout(1000.0);
        paragraph
    }

    #[track_caller]
    fn assert_near(actual: f32, expected: f32, what: &str) {
        assert!(
            (actual - expected).abs() <= METRIC_TOLERANCE,
            "{what}: {actual} instead of {expected}"
        );
    }

    #[test]
    fn lines_follow_each_other_and_end_before_their_line_breaks() {
        // Each line starts where the one before it ends, its break included,
        // and a line's end index stops before the break that ends it, on
        // every renderer: (start, end, end with the break) per line.
        let fonts = FontContext::new(FontMgr::new());

        for (text, lines) in [
            ("a\nb\n", &[(0, 1, 2), (2, 3, 4), (4, 4, 4)][..]),
            ("a\nb", &[(0, 1, 2), (2, 3, 3)]),
            ("a\n", &[(0, 1, 2), (2, 2, 2)]),
            ("\n", &[(0, 0, 1), (1, 1, 1)]),
            ("a\r\nb\r\n", &[(0, 1, 3), (3, 4, 6), (6, 6, 6)]),
            ("a\u{2028}b\u{2028}", &[(0, 1, 2), (2, 3, 4), (4, 4, 4)]),
            ("ab\n\n", &[(0, 2, 3), (3, 3, 4), (4, 4, 4)]),
        ] {
            let paragraph = paragraph(&fonts, "Fira Sans", 14.0, text);
            let actual: Vec<_> = paragraph
                .get_line_metrics()
                .iter()
                .map(|line| (line.start_index, line.end_index, line.end_including_newline))
                .collect();
            assert_eq!(actual, lines, "{text:?}");

            // Line by line, as navigation reads them, the same.
            for (number, line) in paragraph.get_line_metrics().iter().enumerate() {
                assert_eq!(paragraph.get_line_metrics_at(number).as_ref(), Some(line));
            }
        }
    }

    #[test]
    fn line_metric_indices_are_utf16_while_line_lookup_takes_utf8() {
        // "é" is two UTF-8 bytes but one UTF-16 unit, so the units differ on
        // the second line. Text navigation converts each accordingly.
        let fonts = FontContext::new(FontMgr::new());
        let paragraph = paragraph(&fonts, "Fira Sans", 14.0, "é\nb");
        let lines = paragraph.get_line_metrics();
        let indices: Vec<_> = lines
            .iter()
            .map(|line| {
                (
                    line.start_index,
                    line.end_index,
                    line.end_excluding_whitespaces,
                    line.end_including_newline,
                    line.hard_break,
                )
            })
            .collect();
        assert_eq!(indices, [(0, 1, 1, 2, true), (2, 3, 3, 3, true)]);

        let lookups: Vec<_> = (0..5)
            .map(|index| paragraph.get_line_number_at(index))
            .collect();
        assert_eq!(lookups, [Some(0), Some(0), Some(0), Some(1), None]);
    }

    #[test]
    fn lines_are_as_tall_as_rounded_font_extents() {
        // Fira Sans at 14 units: ascent 13.09 and descent 3.71 round to a
        // 17-unit line whose baseline sits 3.71 above its bottom, while the
        // paragraph's alphabetic baseline stays at the raw ascent.
        let fonts = FontContext::new(FontMgr::new());
        let paragraph = paragraph(&fonts, "Fira Sans", 14.0, "Hg\nx");
        assert_near(paragraph.height(), 34.0, "paragraph height");
        assert_near(
            paragraph.alphabetic_baseline(),
            13.09,
            "alphabetic baseline",
        );
        assert_near(paragraph.longest_line(), 16.8, "longest line");

        let lines = paragraph.get_line_metrics();
        assert_eq!(lines.len(), 2);
        assert_near(lines[0].height as f32, 17.0, "line height");
        assert_near(lines[0].baseline as f32, 13.29, "first baseline");
        assert_near(lines[1].baseline as f32, 30.29, "second baseline");
        assert_near(lines[0].ascent as f32, 13.09, "line ascent");
        assert_near(lines[0].descent as f32, 3.71, "line descent");

        let boxes =
            paragraph.get_rects_for_range(0..2, RectHeightStyle::Tight, RectWidthStyle::Tight);
        assert_eq!(boxes.len(), 1);
        assert_near(boxes[0].rect.top, 0.2, "tight top");
        assert_near(boxes[0].rect.bottom, 17.0, "tight bottom");
        assert_near(boxes[0].rect.width(), 16.8, "tight width");
    }

    #[test]
    fn each_line_is_as_tall_as_its_own_fonts() {
        // A 14-unit line above a 28-unit one: each line takes its own fonts'
        // rounded extents (17, then 26.18 + 7.42 rounded to 34), not the
        // tallest font of the whole paragraph, and hit tests, baselines and
        // painting follow those lines.
        let fonts = FontContext::new(FontMgr::new());
        let mut small = TextStyle::new();
        small.set_font_families(&["Fira Sans"]).set_font_size(14.0);
        let mut large = small.clone();
        large.set_font_size(28.0);
        let mut paragraph_style = ParagraphStyle::new();
        paragraph_style.set_text_style(&small);
        let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
        builder.push_style(&small).add_text("Hg\n").pop();
        builder.push_style(&large).add_text("Hg").pop();
        let mut paragraph = builder.build();
        paragraph.layout(1000.0);

        let lines = paragraph.get_line_metrics();
        assert_eq!(lines.len(), 2);
        assert_near(lines[0].height as f32, 17.0, "small line height");
        assert_near(lines[1].height as f32, 34.0, "large line height");
        assert_near(lines[0].baseline as f32, 13.29, "small baseline");
        assert_near(lines[1].baseline as f32, 43.58, "large baseline");
        assert_near(lines[1].ascent as f32, 26.18, "large ascent");
        assert_near(lines[1].descent as f32, 7.42, "large descent");
        assert_near(paragraph.height(), 51.0, "paragraph height");

        // Just below the small line lies the large one.
        let hit = paragraph.get_glyph_position_at_coordinate((1.0, 20.0));
        assert_eq!(hit.position, 3, "hit below the small line");

        let boxes =
            paragraph.get_rects_for_range(3..5, RectHeightStyle::Max, RectWidthStyle::Tight);
        assert_eq!(boxes.len(), 1);
        // The tallest run's box around the baseline, not the rounded line.
        assert_near(boxes[0].rect.top, 17.4, "large line box top");
        assert_near(boxes[0].rect.bottom, 51.0, "large line box bottom");

        // The large line's glyphs paint on its own baseline: "H" reaches
        // from about its cap height above the baseline down to it.
        let (top, bottom) = painted_rows(1.0, |canvas| {
            let mut large_only = ParagraphBuilder::new(&paragraph_style, fonts.collection());
            large_only.push_style(&small).add_text("\n").pop();
            large_only.push_style(&large).add_text("H").pop();
            let mut large_only = large_only.build();
            large_only.layout(1000.0);
            large_only.paint(canvas, (0.0, 0.0));
        });
        let baseline = 350 + 44;
        assert!(
            bottom.abs_diff(baseline - 1) <= 1 && top > 350 + 17,
            "the large line painted rows {top}..={bottom}, its baseline is row {baseline}",
        );
    }

    #[test]
    fn ellipsized_lines_keep_text_in_the_style_they_end_with() {
        // Timer labels push a unit-sized style onto a default paragraph and
        // ellipsize a single line. The ellipsis must take that style's size:
        // one in the paragraph's 14-unit default would not fit, and the line
        // would lose every character instead of ending in an ellipsis.
        let fonts = FontContext::new(FontMgr::new());
        let mut text_style = TextStyle::new();
        text_style
            .set_font_families(&["Fira Sans"])
            .set_font_size(1.0);
        let layout = |width: Option<f32>| {
            let mut paragraph_style = ParagraphStyle::new();
            if width.is_some() {
                paragraph_style
                    .set_max_lines(Some(1))
                    .set_ellipsis("\u{2026}");
            }
            let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
            builder.push_style(&text_style);
            builder.add_text("Sum of Best Segments");
            builder.pop();
            let mut paragraph = builder.build();
            paragraph.layout(width.unwrap_or(f32::INFINITY));
            paragraph
        };

        let full = layout(None).longest_line();
        let limit = full / 2.0;
        let mut ellipsized = layout(Some(limit));
        assert!(ellipsized.is_truncated());
        assert!(!layout(Some(full + 1.0)).is_truncated());
        let width = ellipsized.longest_line();
        assert!(
            width > limit / 2.0 && width <= limit + METRIC_TOLERANCE,
            "an ellipsized line {width} wide for a limit of {limit} (full width {full})"
        );
        assert_eq!(ellipsized.line_number(), 1);
        let baseline = ellipsized.painted_baseline().unwrap();

        // The ellipsis itself must be painted at the end of the line: ink
        // reaches into its last fraction of an em. Without it, the ink
        // would stop a whole ellipsis advance earlier.
        const SCALE: f32 = 40.0;
        const ELLIPSIS_INK_REACH: f32 = 0.3;
        let rightmost = painted_columns(SCALE, |canvas| {
            ellipsized.paint(canvas, (0.0, -baseline));
        })
        .1 as f32;
        let expected = INK_ORIGIN_COLUMN + SCALE * (width - ELLIPSIS_INK_REACH);
        assert!(
            rightmost >= expected,
            "ink ends at column {rightmost}, before the ellipsis at {expected}"
        );
    }

    /// The first column of [`painted_columns`]'s layout origin.
    const INK_ORIGIN_COLUMN: f32 = 16.0;

    /// Columns (first and last, inclusive) with any painted pixel after
    /// `draw` runs under a transform that puts the origin at column
    /// [`INK_ORIGIN_COLUMN`], row 350, and scales by `scale`.
    #[track_caller]
    fn painted_columns(scale: f32, draw: impl FnOnce(&Canvas)) -> (usize, usize) {
        const WIDTH: usize = 512;
        let mut surface = surfaces::raster_n32_premul((WIDTH as i32, 512)).unwrap();
        let canvas = surface.canvas();
        canvas.translate((INK_ORIGIN_COLUMN, 350.0));
        canvas.scale((scale, scale));
        draw(canvas);

        let pixels = surface.peek_pixels().unwrap();
        let bytes = pixels.bytes().unwrap();
        let inked = |x: usize| {
            bytes
                .chunks_exact(pixels.row_bytes())
                .any(|row| row[x * 4 + 3] != 0)
        };
        let first = (0..WIDTH)
            .find(|&x| inked(x))
            .expect("the text must be visible");
        let last = (0..WIDTH).rev().find(|&x| inked(x)).unwrap_or(first);
        (first, last)
    }

    #[test]
    fn text_lands_on_whole_device_pixel_rows() {
        // Glyph baselines snap to whole device rows, so hinted stems stay
        // crisp instead of smearing across two rows: text painted a fraction
        // of a pixel lower paints exactly the same pixels.
        let fonts = FontContext::new(FontMgr::new());
        let paragraph = paragraph(&fonts, "Fira Sans", 14.0, "Hxg");
        let render = |y: f32| {
            let mut surface = surfaces::raster_n32_premul((80, 40)).unwrap();
            let canvas = surface.canvas();
            canvas.translate((0.0, 0.25));
            paragraph.paint(canvas, (5.0, y));
            let pixels = surface.peek_pixels().unwrap();
            pixels.bytes().unwrap().to_vec()
        };

        assert_eq!(render(10.0), render(10.2));
    }

    #[test]
    fn bold_requests_embolden_the_regular_bundled_faces() {
        // Only regular faces are bundled, yet layout times and Markdown's
        // strong text ask for bold of them, by family or by typeface. Bold
        // must then be synthesized, painting more ink than regular.
        //
        // Without synthesis both paint the same face, exactly the same ink.
        // Synthetic bold strength differs by rasterizer: here it adds about
        // 39% (Skia on Windows), 31% (Direct2D) and 8% (Skia on macOS), so a
        // 3% gain separates the two cases on every platform.
        const MIN_BOLD_INK_RATIO: f64 = 1.03;

        let fonts = FontContext::new(FontMgr::new());
        let typeface = fonts
            .manager()
            .new_from_bytes(livesplit_core::rendering::TEXT_FONT, None)
            .unwrap();
        let ink = |weight: Weight, typeface: Option<&Typeface>| {
            let mut text_style = TextStyle::new();
            text_style
                .set_font_families(&["Fira Sans"])
                .set_font_size(20.0)
                .set_font_style(FontStyle::new(weight, Width::NORMAL, Slant::Upright))
                .set_typeface(typeface.cloned());
            let mut paragraph_style = ParagraphStyle::new();
            paragraph_style.set_text_style(&text_style);
            let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
            builder.add_text("Rules 1:23.45");
            let mut paragraph = builder.build();
            paragraph.layout(1000.0);

            let mut surface = surfaces::raster_n32_premul((200, 40)).unwrap();
            paragraph.paint(surface.canvas(), (5.0, 5.0));
            let pixels = surface.peek_pixels().unwrap();
            let bytes = pixels.bytes().unwrap();
            bytes
                .iter()
                .skip(3)
                .step_by(4)
                .map(|&alpha| u32::from(alpha))
                .sum::<u32>()
        };

        for typeface in [None, Some(&typeface)] {
            let regular = ink(Weight::NORMAL, typeface);
            let bold = ink(Weight::BOLD, typeface);
            let ratio = f64::from(bold) / f64::from(regular);
            assert!(
                ratio >= MIN_BOLD_INK_RATIO,
                "bold paints {ratio:.3} times regular's ink (typeface given: {})",
                typeface.is_some(),
            );
        }
    }

    /// Rows (first and last, inclusive) with any painted pixel after `draw`
    /// runs under a transform that puts the origin at row 350 and scales by
    /// `scale`.
    #[track_caller]
    fn painted_rows(scale: f32, draw: impl FnOnce(&Canvas)) -> (usize, usize) {
        const WIDTH: usize = 256;
        const ORIGIN_ROW: f32 = 350.0;
        let mut surface = surfaces::raster_n32_premul((WIDTH as i32, 512)).unwrap();
        let canvas = surface.canvas();
        canvas.translate((16.0, ORIGIN_ROW));
        canvas.scale((scale, scale));
        draw(canvas);

        let pixels = surface.peek_pixels().unwrap();
        let bytes = pixels.bytes().unwrap();
        let mut rows = bytes
            .chunks_exact(pixels.row_bytes())
            .enumerate()
            .filter_map(|(y, row)| {
                row[..WIDTH * 4]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[3] != 0)
                    .then_some(y)
            });
        let top = rows.next().expect("the glyph must be visible");
        (top, rows.next_back().unwrap_or(top))
    }

    #[test]
    fn glyphs_paint_at_the_painted_baseline() {
        // Unit-sized timer labels position text by `painted_baseline` and size
        // it by the glyph outlines, which differ from the unrounded alphabetic
        // baseline (0.8125 versus a painted 1.0 for the timer font). Painting
        // at minus the painted baseline must therefore put ink exactly where
        // the outlines say, at large scales where any offset shows.
        const ORIGIN_ROW: f32 = 350.0;
        let fonts = FontContext::new(FontMgr::new());

        for family in ["Fira Sans", "LiveSplit Timer"] {
            for text in ["0", "8", ".", "g"] {
                let mut paragraph = paragraph(&fonts, family, 1.0, text);
                let baseline = paragraph.painted_baseline().unwrap();
                let [top, bottom] = paragraph.glyph_outline_vertical_bounds().unwrap();

                for scale in [24.0, 63.5, 100.0] {
                    let actual =
                        painted_rows(scale, |canvas| paragraph.paint(canvas, (0.0, -baseline)));
                    let expected = (
                        (ORIGIN_ROW + scale * (top - baseline)).floor() as usize,
                        (ORIGIN_ROW + scale * (bottom - baseline)).ceil() as usize - 1,
                    );

                    // Allow one pixel for antialiased coverage at the edges.
                    assert!(
                        actual.0.abs_diff(expected.0) <= 1 && actual.1.abs_diff(expected.1) <= 1,
                        "{family} {text:?} at scale {scale}: painted rows {actual:?}, \
                         outline rows {expected:?}",
                    );
                }
            }
        }
    }

    #[test]
    fn locale_changes_invalidate_cached_layout_inputs() {
        use crate::graphics::text::{DEFAULT_LOCALE, LayoutFonts};

        let fonts = FontContext::new(FontMgr::new());
        let other = FontContext::new(FontMgr::new());
        let cached = LayoutFonts::new(&fonts);
        assert!(cached.matches(&fonts.clone()));
        assert!(!cached.matches(&other));

        // Setting the same locale again keeps every cache valid.
        fonts.set_locale(DEFAULT_LOCALE);
        assert!(cached.matches(&fonts));

        let before = fonts.locale_generation();
        fonts.set_locale("ja-JP");
        assert_ne!(fonts.locale_generation(), before);
        assert!(!cached.matches(&fonts));
        assert!(LayoutFonts::new(&fonts).matches(&fonts));
    }

    #[test]
    #[ignore = "needs the system's Japanese and Simplified Chinese fonts"]
    fn han_characters_take_the_glyph_forms_of_the_locale() {
        // Both characters are unified in Unicode but drawn differently in
        // Japanese and Chinese typography. Fira Sans has neither, so they come
        // from the system's fallback for the locale.
        const TEXT: &str = "直骨";

        let render = |fonts: &FontContext| {
            let paragraph = paragraph(fonts, "Fira Sans", 40.0, TEXT);
            let mut surface = surfaces::raster_n32_premul((120, 60)).unwrap();
            paragraph.paint(surface.canvas(), (5.0, 5.0));
            surface.peek_pixels().unwrap().bytes().unwrap().to_vec()
        };

        let fonts = FontContext::new(FontMgr::new());
        fonts.set_locale("ja-JP");
        let japanese = render(&fonts);
        fonts.set_locale("zh-CN");
        let chinese = render(&fonts);
        assert_ne!(japanese, chinese, "the locale picks the glyph forms");

        // An equal paragraph shaped earlier must not be reused for another
        // locale (Direct2D shares layouts between equal paragraphs).
        fonts.set_locale("ja-JP");
        assert_eq!(render(&fonts), japanese);
    }

    #[test]
    #[ignore = "needs the system's Japanese fonts"]
    fn a_style_s_own_locale_overrides_the_context_s() {
        // A symbol from a fallback font, which Japanese fonts draw as wide
        // as an ideograph (see the text input's secret masks).
        let render = |fonts: &FontContext, style_locale: Option<&str>| {
            let mut text_style = TextStyle::new();
            text_style
                .set_font_families(&["Fira Sans"])
                .set_font_size(30.0);
            if let Some(locale) = style_locale {
                text_style.set_locale(locale);
            }
            let mut paragraph_style = ParagraphStyle::new();
            paragraph_style.set_text_style(&text_style);
            let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
            builder.add_text("●●●");
            let mut paragraph = builder.build();
            paragraph.layout(1000.0);
            let mut surface = surfaces::raster_n32_premul((200, 60)).unwrap();
            paragraph.paint(surface.canvas(), (5.0, 5.0));
            surface.peek_pixels().unwrap().bytes().unwrap().to_vec()
        };

        let fonts = FontContext::new(FontMgr::new());
        fonts.set_locale("en-US");
        let english = render(&fonts, None);
        fonts.set_locale("ja-JP");
        assert_ne!(
            render(&fonts, None),
            english,
            "the context's locale applies"
        );
        // Direct2D must not reuse the layout shaped for the context's locale.
        assert_eq!(render(&fonts, Some("en-US")), english);
    }
}
