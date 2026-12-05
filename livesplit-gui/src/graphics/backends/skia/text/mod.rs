//! Skia paragraph layout behind [`crate::graphics::text`], and the UI thread's
//! font resources.
//!
//! [`FontContext`] owns font discovery and the shared paragraph collection;
//! callers supply the manager, so this module never chooses system fonts or
//! application styles. Clones share one lazily initialized collection and
//! paragraph cache. Keep a context on its owning UI thread and preserve the
//! collection's registered font sources and fallback policy.

use crate::graphics::{
    Canvas, Color, Paint, Point, Rect,
    backends::skia,
    text::{
        self, Affinity, FontEdging, FontMetrics, FontStyle, LayoutLocale, LineMetrics,
        PlaceholderAlignment, PlaceholderStyle, PositionWithAffinity, RectHeightStyle,
        RectWidthStyle, Slant, TextAlign, TextBaseline, TextBox, TextDecoration, TextDirection,
        Weight,
    },
};
use livesplit_core::rendering::{TEXT_FONT, TIMER_FONT};
use skia_safe::{self as sk, textlayout as sk_text};
use std::{cell::OnceCell, ops::Range, rc::Rc, slice};

#[cfg(test)]
mod tests;

/// The system's font discovery and matching. Cloning shares the manager.
#[derive(Clone)]
pub struct FontMgr(sk::FontMgr);

impl Default for FontMgr {
    fn default() -> Self {
        Self::new()
    }
}

impl FontMgr {
    /// The platform's installed fonts.
    pub fn new() -> Self {
        Self(sk::FontMgr::new())
    }

    /// A manager without any fonts, for tests that must not depend on the
    /// machine's fonts. It cannot decode font data either.
    pub fn empty() -> Self {
        Self(sk::FontMgr::empty())
    }

    /// Every installed family name, in the platform's order.
    pub fn family_names(&self) -> impl Iterator<Item = String> + '_ {
        self.0.family_names()
    }

    /// The installed face of `family` closest to `style`, if the family exists.
    pub fn match_family_style(&self, family: &str, style: FontStyle) -> Option<Typeface> {
        self.0
            .match_family_style(family, font_style(style))
            .map(Typeface)
    }

    /// Decode a font file (TrueType, OpenType or a collection, picking face
    /// `index`). `None` when the data is not a font this manager can decode.
    pub fn new_from_bytes(&self, bytes: &[u8], index: Option<u32>) -> Option<Typeface> {
        self.0
            .new_from_data(sk::Data::new_copy(bytes), index)
            .map(Typeface)
    }

    /// The face the platform uses when no family is requested, or `None`
    /// when the manager has no usable fonts at all.
    pub fn default_typeface(&self, style: FontStyle) -> Option<Typeface> {
        self.0
            .legacy_make_typeface(None, font_style(style))
            .map(Typeface)
    }
}

/// One font face. Cloning shares the face.
#[derive(Clone)]
pub struct Typeface(sk::Typeface);

impl Typeface {
    pub fn family_name(&self) -> String {
        self.0.family_name()
    }
}

/// Fonts available to paragraphs: the bundled faces first, then the system's,
/// with fallback for characters neither covers. Cloning shares the collection
/// and its shaping cache. Paragraphs built with it are laid out for the locale
/// its font context had when it was obtained.
#[derive(Clone)]
pub struct FontCollection {
    native: sk_text::FontCollection,
    locale: Rc<str>,
}

impl FontCollection {
    /// The top and bottom of the primary face's glyph box relative to the
    /// baseline, at the requested size. Both are zero if no face resolves.
    pub fn font_vertical_bounds(&self, style: &TextStyle) -> [f32; 2] {
        // A family list is resolved by SkParagraph's collection, including
        // its asset aliases. TextStyle alone only knows an explicit typeface.
        let face = style.0.typeface().or_else(|| {
            let families = style.0.font_families();
            self.native
                .clone()
                .find_typefaces(&families.iter().collect::<Vec<_>>(), style.0.font_style())
                .into_iter()
                .next()
        });
        face.map_or([0.0; 2], |face| {
            let (_, metrics) = sk::Font::new(face, style.0.font_size()).metrics();
            [metrics.top, metrics.bottom]
        })
    }
}

/// The same family style set that SkParagraph uses to choose its primary face.
pub(crate) struct FamilyMatcher(sk::FontStyleSet);

impl FamilyMatcher {
    pub(crate) fn advertised_styles(&mut self) -> Vec<FontStyle> {
        (0..self.0.count())
            .map(|index| face_style(self.0.style(index).0))
            .collect()
    }

    pub(crate) fn rendered_style(&mut self, requested: FontStyle) -> Option<FontStyle> {
        let face = self.0.match_style(font_style(requested))?;
        let matched = face_style(face.font_style());
        // SkParagraph's OneLineShaper applies these simulations *after* the
        // platform manager matches a face. Its embolden flag produces a
        // single bold treatment for every weight that triggers it. It skews
        // italic requests only.
        let weight = if requested.weight().needs_emboldening(matched.weight()) {
            Weight::BOLD
        } else {
            matched.weight()
        };
        let slant = if requested.slant() == Slant::Italic {
            Slant::Italic
        } else {
            matched.slant()
        };
        Some(FontStyle::new(weight, matched.width(), slant))
    }
}

fn face_style(native: sk::FontStyle) -> FontStyle {
    FontStyle::new(
        (*native.weight()).into(),
        (*native.width()).into(),
        match native.slant() {
            sk::font_style::Slant::Upright => Slant::Upright,
            sk::font_style::Slant::Italic => Slant::Italic,
            sk::font_style::Slant::Oblique => Slant::Oblique,
        },
    )
}

/// Font manager and cached paragraph resources for one UI resource domain.
///
/// Clones share resources without discovering or decoding fonts again; constructing
/// another context creates an independent collection, even with the same manager.
/// `Rc` keeps the collection and its shaping cache confined to the UI thread.
#[derive(Clone)]
pub struct FontContext(Rc<FontResources>);

struct FontResources {
    manager: FontMgr,
    collection: OnceCell<ParagraphFonts>,
    locale: LayoutLocale,
}

struct ParagraphFonts {
    native: sk_text::FontCollection,
    assets: sk::FontMgr,
}

impl FontContext {
    /// Retain an explicitly supplied manager without scanning fonts or decoding
    /// assets. Typography users must supply a manager that can decode bundled fonts.
    pub fn new(manager: FontMgr) -> Self {
        Self(Rc::new(FontResources {
            manager,
            collection: OnceCell::new(),
            locale: LayoutLocale::new(),
        }))
    }

    /// Lay out paragraphs built from now on for `locale`, a BCP 47 tag such as
    /// `ja-JP` or `zh-Hant`: the application's UI language. Skia picks fallback
    /// fonts for it, which decides the glyph forms of Han characters shared by
    /// Chinese, Japanese and Korean. Paragraphs already built keep their
    /// locale: the GUI's caches of shaped text compare
    /// [`FontContext::locale_generation`] and shape again, while an application
    /// rebuilds the paragraphs it keeps itself.
    pub fn set_locale(&self, locale: &str) {
        self.0.locale.set(locale);
    }

    /// The locale new paragraphs are laid out for, as last set.
    pub fn locale(&self) -> Rc<str> {
        self.0.locale.tag()
    }

    /// Changes whenever [`FontContext::set_locale`] changes the locale, so a
    /// cache can tell that its paragraphs were laid out for another language.
    pub fn locale_generation(&self) -> u64 {
        self.0.locale.generation()
    }

    /// Borrow the originating manager for family enumeration and typeface matching.
    /// These operations do not initialize the paragraph collection.
    pub fn manager(&self) -> &FontMgr {
        &self.0.manager
    }

    /// Immutable resource identity for layout caches. Equal managers in separate
    /// contexts still have independent fallback collections and shaping caches.
    pub(crate) fn shares_resources(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    pub(crate) fn family_matcher(&self, family: &str) -> Option<FamilyMatcher> {
        let mut set = self.paragraph_fonts().assets.match_family(family);
        if set.count() == 0 {
            set = self.manager().0.match_family(family);
        }
        (set.count() != 0).then_some(FamilyMatcher(set))
    }

    /// Share the paragraph collection, initializing embedded families once.
    ///
    /// Returned native clones share the paragraph cache. Consumers must not replace
    /// font managers or fallback policy; paragraph shaping may populate the cache.
    /// No application callback runs during initialization or retains a cache borrow.
    ///
    /// # Panics
    /// Panics if the supplied manager cannot decode the valid bundled font assets.
    /// The runtime validates its manager before warming this resource.
    pub fn collection(&self) -> FontCollection {
        FontCollection {
            native: self.paragraph_fonts().native.clone(),
            locale: self.0.locale.tag(),
        }
    }

    fn paragraph_fonts(&self) -> &ParagraphFonts {
        self.0.collection.get_or_init(|| {
            let font_manager = self.manager();
            let default_text_typeface = embedded_typeface(font_manager, TEXT_FONT, "Fira Sans");
            let default_timer_typeface =
                embedded_typeface(font_manager, TIMER_FONT, "LiveSplit Timer");
            let mut asset_font_manager = sk_text::TypefaceFontProvider::new();
            asset_font_manager.register_typeface(default_text_typeface.0, Some("Fira Sans"));
            asset_font_manager.register_typeface(default_timer_typeface.0, Some("LiveSplit Timer"));

            let mut font_collection = sk_text::FontCollection::new();
            let assets: sk::FontMgr = asset_font_manager.into();
            font_collection.set_asset_font_manager(Some(assets.clone()));
            font_collection.set_default_font_manager(font_manager.0.clone(), None);
            font_collection.enable_font_fallback();
            ParagraphFonts {
                native: font_collection,
                assets,
            }
        })
    }
}

fn embedded_typeface(font_manager: &FontMgr, font_data: &[u8], family_name: &str) -> Typeface {
    font_manager
        .new_from_bytes(font_data, None)
        .unwrap_or_else(|| panic!("embedded {family_name} font should load"))
}

fn font_style(style: FontStyle) -> sk::FontStyle {
    sk::FontStyle::new(
        sk::font_style::Weight::from(i32::from(style.weight())),
        match i32::from(style.width()) {
            1 => sk::font_style::Width::ULTRA_CONDENSED,
            2 => sk::font_style::Width::EXTRA_CONDENSED,
            3 => sk::font_style::Width::CONDENSED,
            4 => sk::font_style::Width::SEMI_CONDENSED,
            6 => sk::font_style::Width::SEMI_EXPANDED,
            7 => sk::font_style::Width::EXPANDED,
            8 => sk::font_style::Width::EXTRA_EXPANDED,
            9 => sk::font_style::Width::ULTRA_EXPANDED,
            _ => sk::font_style::Width::NORMAL,
        },
        match style.slant() {
            Slant::Upright => sk::font_style::Slant::Upright,
            Slant::Italic => sk::font_style::Slant::Italic,
            Slant::Oblique => sk::font_style::Slant::Oblique,
        },
    )
}

/// The look of a run of text: font, size, color, decoration and features.
/// Cloning copies the style.
#[derive(Clone)]
pub struct TextStyle(sk_text::TextStyle);

impl Default for TextStyle {
    fn default() -> Self {
        Self::new()
    }
}

impl TextStyle {
    /// White, 14 units, the collection's default family.
    pub fn new() -> Self {
        Self(sk_text::TextStyle::new())
    }

    pub fn font_size(&self) -> f32 {
        self.0.font_size()
    }

    pub fn set_font_size(&mut self, size: f32) -> &mut Self {
        self.0.set_font_size(size);
        self
    }

    pub fn color(&self) -> Color {
        skia::from_color(self.0.color())
    }

    pub fn set_color(&mut self, color: impl Into<Color>) -> &mut Self {
        self.0.set_color(skia::color(color.into()));
        self
    }

    /// Paint glyphs with `paint` (a gradient, for example) instead of the color.
    pub fn set_foreground_paint(&mut self, paint: &Paint) -> &mut Self {
        self.0.set_foreground_paint(&skia::paint(paint));
        self
    }

    /// Lay out this style's text for `locale` (a BCP 47 tag) instead of the
    /// font context's: for text whose language does not follow the UI, such
    /// as symbols whose fallback glyph should look the same in every language.
    pub fn set_locale(&mut self, locale: &str) -> &mut Self {
        self.0.set_locale(locale);
        self
    }

    /// The locale this style names itself, if any.
    pub fn locale(&self) -> Option<&str> {
        Some(self.0.locale()).filter(|locale| !locale.is_empty())
    }

    /// Families in preference order; characters none of them covers fall back
    /// to other installed fonts.
    pub fn set_font_families(&mut self, families: &[impl AsRef<str>]) -> &mut Self {
        self.0.set_font_families(families);
        self
    }

    pub fn set_font_style(&mut self, style: FontStyle) -> &mut Self {
        self.0.set_font_style(font_style(style));
        self
    }

    /// Prefer this exact face over the families' matches.
    pub fn set_typeface(&mut self, typeface: impl Into<Option<Typeface>>) -> &mut Self {
        self.0
            .set_typeface(typeface.into().map(|typeface| typeface.0));
        self
    }

    pub fn set_decoration_type(&mut self, decoration: TextDecoration) -> &mut Self {
        let mut native = sk_text::TextDecoration::NO_DECORATION;
        for (flag, native_flag) in [
            (
                TextDecoration::UNDERLINE,
                sk_text::TextDecoration::UNDERLINE,
            ),
            (TextDecoration::OVERLINE, sk_text::TextDecoration::OVERLINE),
            (
                TextDecoration::LINE_THROUGH,
                sk_text::TextDecoration::LINE_THROUGH,
            ),
        ] {
            if decoration.contains(flag) {
                native |= native_flag;
            }
        }
        self.0.set_decoration_type(native);
        self
    }

    pub fn set_font_edging(&mut self, edging: FontEdging) -> &mut Self {
        self.0.set_font_edging(match edging {
            FontEdging::Alias => sk::font::Edging::Alias,
            FontEdging::AntiAlias => sk::font::Edging::AntiAlias,
            FontEdging::SubpixelAntiAlias => sk::font::Edging::SubpixelAntiAlias,
        });
        self
    }

    /// Position glyphs at fractional pixel offsets instead of whole pixels.
    pub fn set_subpixel(&mut self, subpixel: bool) -> &mut Self {
        self.0.set_subpixel(subpixel);
        self
    }

    /// Set an OpenType feature such as `"tnum"` (1 enables, 0 disables).
    pub fn add_font_feature(&mut self, feature: impl AsRef<str>, value: i32) {
        self.0.add_font_feature(feature, value);
    }

    /// The vertical metrics of the style's typeface at its size.
    pub fn font_metrics(&self) -> FontMetrics {
        let metrics = self.0.font_metrics();
        FontMetrics {
            top: metrics.top,
            ascent: metrics.ascent,
            descent: metrics.descent,
            bottom: metrics.bottom,
            leading: metrics.leading,
        }
    }
}

/// Paragraph-wide settings: the default style, alignment and line limits.
#[derive(Clone)]
pub struct ParagraphStyle(sk_text::ParagraphStyle);

impl Default for ParagraphStyle {
    fn default() -> Self {
        Self::new()
    }
}

impl ParagraphStyle {
    pub fn new() -> Self {
        Self(sk_text::ParagraphStyle::new())
    }

    /// The style of text outside any pushed style, and of the line metrics of
    /// empty lines.
    pub fn set_text_style(&mut self, style: &TextStyle) -> &mut Self {
        self.0.set_text_style(&style.0);
        self
    }

    pub fn set_text_align(&mut self, align: TextAlign) -> &mut Self {
        self.0.set_text_align(match align {
            TextAlign::Left => sk_text::TextAlign::Left,
            TextAlign::Right => sk_text::TextAlign::Right,
            TextAlign::Center => sk_text::TextAlign::Center,
            TextAlign::Justify => sk_text::TextAlign::Justify,
            TextAlign::Start => sk_text::TextAlign::Start,
            TextAlign::End => sk_text::TextAlign::End,
        });
        self
    }

    /// Resolve neutral characters and embedded runs against this paragraph direction.
    pub fn set_text_direction(&mut self, direction: TextDirection) -> &mut Self {
        self.0.set_text_direction(match direction {
            TextDirection::LTR => sk_text::TextDirection::LTR,
            TextDirection::RTL => sk_text::TextDirection::RTL,
        });
        self
    }

    /// Lay out at most this many lines; `None` is unlimited.
    pub fn set_max_lines(&mut self, lines: impl Into<Option<usize>>) -> &mut Self {
        self.0.set_max_lines(lines);
        self
    }

    /// Text that ends the last line when the paragraph is cut short, by the
    /// line limit or by a single line that does not fit.
    pub fn set_ellipsis(&mut self, ellipsis: impl AsRef<str>) -> &mut Self {
        self.0.set_ellipsis(ellipsis);
        self
    }
}

/// Collects styled runs and placeholders into a [`Paragraph`].
pub struct ParagraphBuilder {
    native: sk_text::ParagraphBuilder,
    /// The collection's locale, which every style gets, so callers never
    /// choose a language themselves.
    locale: Rc<str>,
}

impl ParagraphBuilder {
    pub fn new(style: &ParagraphStyle, fonts: impl Into<FontCollection>) -> Self {
        let fonts = fonts.into();
        let mut style = style.0.clone();
        let text_style = with_locale(style.text_style(), &fonts.locale);
        style.set_text_style(&text_style);
        Self {
            native: sk_text::ParagraphBuilder::new(&style, fonts.native),
            locale: fonts.locale,
        }
    }

    /// Use `style` for text added until the matching [`ParagraphBuilder::pop`].
    pub fn push_style(&mut self, style: &TextStyle) -> &mut Self {
        self.native.push_style(&with_locale(&style.0, &self.locale));
        self
    }

    pub fn pop(&mut self) -> &mut Self {
        self.native.pop();
        self
    }

    pub fn add_text(&mut self, text: impl AsRef<str>) -> &mut Self {
        self.native.add_text(text);
        self
    }

    /// Reserve an inline box. It occupies one object replacement character
    /// (U+FFFC) in the paragraph's text offsets.
    pub fn add_placeholder(&mut self, placeholder: &PlaceholderStyle) -> &mut Self {
        self.native.add_placeholder(&sk_text::PlaceholderStyle::new(
            placeholder.width,
            placeholder.height,
            match placeholder.alignment {
                PlaceholderAlignment::Baseline => sk_text::PlaceholderAlignment::Baseline,
                PlaceholderAlignment::AboveBaseline => sk_text::PlaceholderAlignment::AboveBaseline,
                PlaceholderAlignment::BelowBaseline => sk_text::PlaceholderAlignment::BelowBaseline,
                PlaceholderAlignment::Top => sk_text::PlaceholderAlignment::Top,
                PlaceholderAlignment::Bottom => sk_text::PlaceholderAlignment::Bottom,
                PlaceholderAlignment::Middle => sk_text::PlaceholderAlignment::Middle,
            },
            match placeholder.baseline {
                TextBaseline::Alphabetic => sk_text::TextBaseline::Alphabetic,
                TextBaseline::Ideographic => sk_text::TextBaseline::Ideographic,
            },
            placeholder.baseline_offset,
        ));
        self
    }

    /// The unshaped paragraph; call [`Paragraph::layout`] before querying or
    /// painting it.
    pub fn build(&mut self) -> Paragraph {
        let breaks = hard_break_ends(self.native.get_text());
        Paragraph(self.native.build(), breaks, text::LineRightCache::default())
    }
}

/// `style` laid out for `locale`, unless it names its own locale
/// ([`TextStyle::set_locale`]). This copies the style once per push, and
/// fields and timer labels build their paragraphs while drawing, so it runs
/// on every such frame. A copy costs about 40 ns against about 2 µs for
/// building and laying out a short paragraph (Windows release build), and
/// the native builder copies every pushed style itself as well; caching
/// localized styles would need every style setter to invalidate them.
fn with_locale(style: &sk_text::TextStyle, locale: &str) -> sk_text::TextStyle {
    let mut style = style.clone();
    if style.locale().is_empty() {
        style.set_locale(locale);
    }
    style
}

/// Shaped, line-broken text.
///
/// Offsets: range queries, hit tests and [`LineMetrics`] use UTF-16 code
/// units; [`Paragraph::get_line_number_at`] takes UTF-8 bytes
/// (see [`crate::graphics::text`]). The last field caches
/// [`Paragraph::visible_line_right`] for the current layout.
pub struct Paragraph(sk_text::Paragraph, Vec<BreakEnd>, text::LineRightCache);

/// Where a hard line break ends in a paragraph's text and how many UTF-16
/// units it takes, ascending (see `hard_break_ends`).
#[derive(Clone, Copy)]
struct BreakEnd {
    end: usize,
    len: usize,
}

/// The hard line breaks of `text` as SkParagraph recognizes them: CR LF as
/// one break, and each of LF, CR, VT, FF, NEL, LINE SEPARATOR and PARAGRAPH
/// SEPARATOR alone. Text without breaks allocates nothing.
fn hard_break_ends(text: &str) -> Vec<BreakEnd> {
    let mut breaks = Vec::new();
    let mut utf16 = 0;
    let mut characters = text.chars().peekable();

    while let Some(character) = characters.next() {
        utf16 += character.len_utf16();

        let len = match character {
            '\r' if characters.peek() == Some(&'\n') => {
                characters.next();
                utf16 += 1;
                2
            }
            '\n' | '\r' | '\u{B}' | '\u{C}' | '\u{85}' | '\u{2028}' | '\u{2029}' => 1,
            _ => continue,
        };
        breaks.push(BreakEnd { end: utf16, len });
    }

    breaks
}

impl Paragraph {
    /// Shape and break lines to fit `width`.
    pub fn layout(&mut self, width: f32) {
        self.0.layout(width);
        self.2.clear();
    }

    /// The right edge of the text on `line` without its trailing whitespace,
    /// or negative infinity if the line has no other text; see
    /// [`text::visible_line_right`]. `None` past the last line.
    pub fn visible_line_right(&self, line: usize) -> Option<f32> {
        self.2
            .get_or_compute(line, || text::visible_line_right(self, line))
    }

    /// Draw with the top-left corner of the layout box at `origin`.
    pub fn paint(&self, canvas: &Canvas, origin: impl Into<Point>) {
        self.0.paint(canvas.native(), skia::point(origin.into()));
    }

    pub fn max_width(&self) -> f32 {
        self.0.max_width()
    }

    pub fn height(&self) -> f32 {
        self.0.height()
    }

    /// The width of the widest line.
    pub fn longest_line(&self) -> f32 {
        self.0.longest_line()
    }

    /// Whether the layout omitted text at its line limit.
    pub fn is_truncated(&self) -> bool {
        self.0.did_exceed_max_lines()
    }

    /// The first line's alphabetic baseline, from the paragraph top.
    pub fn alphabetic_baseline(&self) -> f32 {
        self.0.alphabetic_baseline()
    }

    /// Boxes covering the UTF-16 `range`, one or more per line it touches.
    pub fn get_rects_for_range(
        &self,
        range: Range<usize>,
        height_style: RectHeightStyle,
        width_style: RectWidthStyle,
    ) -> Vec<TextBox> {
        self.0
            .get_rects_for_range(
                range,
                match height_style {
                    RectHeightStyle::Tight => sk_text::RectHeightStyle::Tight,
                    RectHeightStyle::Max => sk_text::RectHeightStyle::Max,
                    RectHeightStyle::IncludeLineSpacingMiddle => {
                        sk_text::RectHeightStyle::IncludeLineSpacingMiddle
                    }
                    RectHeightStyle::IncludeLineSpacingTop => {
                        sk_text::RectHeightStyle::IncludeLineSpacingTop
                    }
                    RectHeightStyle::IncludeLineSpacingBottom => {
                        sk_text::RectHeightStyle::IncludeLineSpacingBottom
                    }
                    RectHeightStyle::Strut => sk_text::RectHeightStyle::Strut,
                },
                match width_style {
                    RectWidthStyle::Tight => sk_text::RectWidthStyle::Tight,
                    RectWidthStyle::Max => sk_text::RectWidthStyle::Max,
                },
            )
            .into_iter()
            .map(text_box)
            .collect()
    }

    /// The boxes of every placeholder, in the order they were added.
    pub fn get_rects_for_placeholders(&self) -> Vec<TextBox> {
        self.0
            .get_rects_for_placeholders()
            .into_iter()
            .map(text_box)
            .collect()
    }

    /// The UTF-16 offset nearest to `point`, in paragraph coordinates.
    pub fn get_glyph_position_at_coordinate(
        &self,
        point: impl Into<Point>,
    ) -> PositionWithAffinity {
        // FIXME: SkParagraph m157 counts the hard break as a visible glyph
        // on the left of an RTL line. Both range boxes and pointer hits
        // shift, so Up/Down in an RTL field such as "אב\nabc אבג\nדה" can
        // land a character away. Recheck with skia-safe once it includes
        // https://github.com/google/skia/commit/c81da582c257fec9279f9b7d3cf9f440af940f1f
        let hit = self
            .0
            .get_glyph_position_at_coordinate(skia::point(point.into()));
        PositionWithAffinity {
            position: hit.position,
            affinity: match hit.affinity {
                sk_text::Affinity::Upstream => Affinity::Upstream,
                sk_text::Affinity::Downstream => Affinity::Downstream,
            },
        }
    }

    pub fn get_line_metrics(&self) -> Vec<LineMetrics> {
        let mut previous_end = 0;

        self.0
            .get_line_metrics()
            .iter()
            .map(|metrics| {
                let metrics = self.line_metrics(metrics, previous_end);
                previous_end = metrics.end_including_newline;
                metrics
            })
            .collect()
    }

    pub fn get_line_metrics_at(&self, line_number: usize) -> Option<LineMetrics> {
        let previous_end = match line_number.checked_sub(1) {
            Some(previous) => self.0.get_line_metrics_at(previous)?.end_including_newline,
            None => 0,
        };

        self.0
            .get_line_metrics_at(line_number)
            .map(|metrics| self.line_metrics(&metrics, previous_end))
    }

    /// SkParagraph's metrics of a line, whose predecessor ends (including its
    /// line break) at `previous_end`, corrected where they disagree with the
    /// text: a line ended by a line break can report its end index past the
    /// break (4 for "b\n" in "a\nb\n", 6 for "b\r\n" in "a\r\nb\r\n"), and
    /// the empty last line after a final break starts at the break instead of
    /// after it. Lines follow each other without gaps, and a line's end index
    /// excludes the break that ends it, as Direct2D reports them; caret line
    /// lookup and Home and End rely on both.
    fn line_metrics(&self, metrics: &sk_text::LineMetrics<'_>, previous_end: usize) -> LineMetrics {
        let mut metrics = line_metrics(metrics);
        metrics.start_index = metrics.start_index.max(previous_end);

        let ending_break = self
            .1
            .binary_search_by_key(&metrics.end_including_newline, |line_break| line_break.end)
            .ok()
            .map(|index| self.1[index]);

        if let Some(line_break) = ending_break
            && line_break.end - line_break.len >= metrics.start_index
        {
            metrics.end_index = line_break.end - line_break.len;
        }

        metrics.end_index = metrics.end_index.max(metrics.start_index);
        metrics.end_excluding_whitespaces = metrics
            .end_excluding_whitespaces
            .clamp(metrics.start_index, metrics.end_index);
        metrics
    }

    /// The number of lines.
    pub fn line_number(&self) -> usize {
        self.0.line_number()
    }

    /// The line containing UTF-8 byte offset `index`, or `None` past the end.
    pub fn get_line_number_at(&self, index: usize) -> Option<usize> {
        self.0.get_line_number_at(index)
    }

    /// The ink bounds of the first glyph on the first line, in paragraph
    /// coordinates, or `None` when that line paints no glyph with ink.
    ///
    /// Reads the shaped runs, so it reflects the fallback font shaping chose.
    pub fn first_glyph_ink_bounds(&mut self) -> Option<Rect> {
        let mut result = None;
        self.0.visit(|line, run| {
            if line != 0 || result.is_some() {
                return;
            }

            let Some(run) = run else {
                return;
            };

            let (Some(position), Some(glyph)) = (run.positions().first(), run.glyphs().first())
            else {
                return;
            };

            let mut bounds = sk::Rect::default();
            run.font()
                .get_bounds(slice::from_ref(glyph), slice::from_mut(&mut bounds), None);

            if !bounds.is_empty() {
                let origin = run.origin() + *position;
                result = Some(skia::from_rect(bounds.with_offset(origin)));
            }
        });
        result
    }

    /// The y coordinate at which the first line's first glyph run is actually
    /// painted, or `None` when that line paints no glyphs.
    ///
    /// SkParagraph rounds a run's baseline when it builds its paint data, but
    /// [`Paragraph::alphabetic_baseline`] and the line metrics keep the
    /// unrounded value (for 8bitoperator JVE, 0.8125 versus a painted 1.0).
    /// Unit-sized timer labels amplify that difference when scaled, so they
    /// position text by this painted baseline instead.
    pub fn painted_baseline(&mut self) -> Option<f32> {
        let mut baseline = None;
        self.0.visit(|line, run| {
            if line == 0
                && baseline.is_none()
                && let Some(run) = run
                && run.count() != 0
                && run.origin().y.is_finite()
            {
                baseline = Some(run.origin().y);
            }
        });
        baseline
    }

    /// Conservative painted glyph bounds for undecorated text. Native faces
    /// without a reliable box, including bitmap/color glyphs, require a full
    /// restore. Include every fallback run and its positioned baselines.
    pub fn paint_vertical_bounds(&mut self) -> Option<[f32; 2]> {
        let (mut top, mut bottom) = (f32::INFINITY, f32::NEG_INFINITY);
        let mut bounded = true;
        self.0.visit(|_, run| {
            let Some(run) = run else { return };
            let (_, metrics) = run.font().metrics();
            let face = run.font().typeface();
            if !metrics.has_bounds()
                || metrics.bottom <= metrics.top
                || [*b"COLR", *b"CBDT", *b"sbix", *b"SVG ", *b"EBLC", *b"bloc"]
                    .into_iter()
                    .any(|tag| face.get_table_size(u32::from_be_bytes(tag)).is_some())
            {
                bounded = false;
                return;
            }
            for p in run.positions() {
                let y = run.origin().y + p.y;
                top = top.min(y + metrics.top);
                bottom = bottom.max(y + metrics.bottom);
            }
        });
        (bounded && top <= bottom).then_some([top, bottom])
    }

    /// The union of positioned glyph outlines in paragraph coordinates, or
    /// `None` without outlines. Includes overhangs beyond the text's advance.
    /// Keep the unrounded result when measuring at unit font size for later
    /// scaling. Color and bitmap glyphs can paint outside their outlines.
    pub fn glyph_outline_bounds(&mut self) -> Option<Rect> {
        let mut bounds = Rect::new_empty();
        self.0.visit(|_, run| {
            let Some(run) = run else { return };
            for (&glyph, position) in run.glyphs().iter().zip(run.positions()) {
                let Some(path) = run.font().get_path(glyph) else {
                    continue;
                };
                if !path.is_empty() {
                    let ink = path.compute_tight_bounds();
                    bounds.join(
                        Rect::new(ink.left, ink.top, ink.right, ink.bottom).with_offset((
                            run.origin().x + position.x,
                            run.origin().y + position.y,
                        )),
                    );
                }
            }
        });
        (!bounds.is_empty()).then_some(bounds)
    }

    /// The vertical extent of the unrounded, positioned glyph outlines.
    pub fn glyph_outline_vertical_bounds(&mut self) -> Option<[f32; 2]> {
        self.glyph_outline_bounds()
            .map(|bounds| [bounds.top, bounds.bottom])
    }
}

fn text_box(text_box: sk_text::TextBox) -> TextBox {
    TextBox {
        rect: skia::from_rect(text_box.rect),
        direct: match text_box.direct {
            sk_text::TextDirection::RTL => TextDirection::RTL,
            sk_text::TextDirection::LTR => TextDirection::LTR,
        },
    }
}

fn line_metrics(metrics: &sk_text::LineMetrics<'_>) -> LineMetrics {
    LineMetrics {
        start_index: metrics.start_index,
        end_index: metrics.end_index,
        end_excluding_whitespaces: metrics.end_excluding_whitespaces,
        end_including_newline: metrics.end_including_newline,
        hard_break: metrics.hard_break,
        ascent: metrics.ascent,
        descent: metrics.descent,
        unscaled_ascent: metrics.unscaled_ascent,
        height: metrics.height,
        width: metrics.width,
        left: metrics.left,
        baseline: metrics.baseline,
        line_number: metrics.line_number,
    }
}
