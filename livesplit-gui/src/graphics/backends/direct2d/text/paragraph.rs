//! DirectWrite paragraphs behind [`crate::graphics::text::Paragraph`].
//!
//! A built paragraph keeps its UTF-16 text, styled runs and placeholders;
//! [`Paragraph::layout`] creates the `IDWriteTextLayout` for a width. Queries
//! translate between the API's offsets (UTF-16 for ranges, hit tests and line
//! metrics; UTF-8 for line lookups) and DirectWrite's UTF-16 positions. Word
//! boundaries are not a paragraph query: `crate::text::words` finds them in the text
//! itself, in UTF-8 offsets, for every backend alike.
//!
//! # Matching SkParagraph's metrics
//!
//! Layout, scrolling and caret placement were written against SkParagraph's
//! numbers, so the layout reproduces them where DirectWrite differs:
//!
//! - A line is as tall as its own fonts' ascent plus descent, rounded to a
//!   whole unit, with the baseline at that height minus the descent. The
//!   fonts are the ones shaping actually used on that line, fallback fonts
//!   and placeholders included. DirectWrite's proportional spacing without
//!   the fonts' line gaps gives exactly these lines without the rounding, so
//!   layouts use it and the paragraph rounds each line itself. Baselines
//!   DirectWrite reports while drawing, and points given to its hit tests,
//!   are moved between its lines and the rounded ones (see
//!   [`render::BaselineShifts`]).
//! - `alphabetic_baseline` is the first line's font ascent, not its baseline.
//! - Run baselines are rounded when painted (see the renderer).
//! - The last line reports a hard break.

use crate::graphics::{
    Canvas, Point, Rect,
    backends::direct2d::{
        self, factories,
        text::{
            FontCollection, ParagraphStyle, ResolvedFont, TextStyle, face_metrics,
            layout_cache::LayoutCache,
            render::{self, BaselineShifts, DrawTarget, InlineBox},
        },
    },
    text::{
        self, Affinity, LineMetrics, PlaceholderAlignment, PlaceholderStyle, PositionWithAffinity,
        RectHeightStyle, RectWidthStyle, TextAlign, TextBox, TextDecoration, TextDirection,
    },
};
use std::{
    cell::{OnceCell, RefCell},
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
    ptr,
    rc::Rc,
};
use windows::{
    Win32::{
        Foundation::ERROR_INSUFFICIENT_BUFFER,
        Graphics::DirectWrite::{
            DWRITE_FONT_FEATURE, DWRITE_FONT_FEATURE_TAG, DWRITE_FONT_LINE_GAP_USAGE_DISABLED,
            DWRITE_FONT_METRICS, DWRITE_GLYPH_OFFSET, DWRITE_GLYPH_RUN, DWRITE_HIT_TEST_METRICS,
            DWRITE_INLINE_OBJECT_METRICS, DWRITE_LINE_METRICS, DWRITE_LINE_SPACING,
            DWRITE_LINE_SPACING_METHOD_PROPORTIONAL, DWRITE_READING_DIRECTION_LEFT_TO_RIGHT,
            DWRITE_READING_DIRECTION_RIGHT_TO_LEFT, DWRITE_TEXT_ALIGNMENT,
            DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_JUSTIFIED,
            DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_RANGE,
            DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
            DWRITE_WORD_WRAPPING_WRAP, IDWriteFontFace, IDWriteFontFace3, IDWriteInlineObject,
            IDWriteTextFormat, IDWriteTextLayout, IDWriteTextLayout3,
        },
    },
    core::{HSTRING, IUnknown, Interface, Result},
};

/// U+FFFC OBJECT REPLACEMENT CHARACTER, which stands for a placeholder in the
/// text, as in Skia.
const PLACEHOLDER_CHARACTER: char = '\u{FFFC}';

/// Collects styled runs and placeholders into a [`Paragraph`].
pub struct ParagraphBuilder {
    style: ParagraphStyle,
    fonts: FontCollection,
    text: String,
    stack: Vec<TextStyle>,
    /// UTF-8 ranges and their styles, in text order.
    runs: Vec<(Range<usize>, TextStyle)>,
    placeholders: Vec<(usize, PlaceholderStyle)>,
}

impl ParagraphBuilder {
    pub fn new(style: &ParagraphStyle, fonts: impl Into<FontCollection>) -> Self {
        Self {
            style: style.clone(),
            fonts: fonts.into(),
            text: String::new(),
            stack: Vec::new(),
            runs: Vec::new(),
            placeholders: Vec::new(),
        }
    }

    fn current_style(&self) -> &TextStyle {
        self.stack.last().unwrap_or(&self.style.text_style)
    }

    /// Use `style` for text added until the matching [`ParagraphBuilder::pop`].
    pub fn push_style(&mut self, style: &TextStyle) -> &mut Self {
        self.stack.push(style.clone());
        self
    }

    pub fn pop(&mut self) -> &mut Self {
        self.stack.pop();
        self
    }

    pub fn add_text(&mut self, text: impl AsRef<str>) -> &mut Self {
        let text = text.as_ref();
        if !text.is_empty() {
            let start = self.text.len();
            self.text.push_str(text);
            let style = self.current_style().clone();
            self.runs.push((start..self.text.len(), style));
        }
        self
    }

    /// Reserve an inline box. It occupies one object replacement character
    /// (U+FFFC) in the paragraph's text offsets.
    pub fn add_placeholder(&mut self, placeholder: &PlaceholderStyle) -> &mut Self {
        let start = self.text.len();
        self.text.push(PLACEHOLDER_CHARACTER);
        let style = self.current_style().clone();
        self.runs.push((start..self.text.len(), style));
        self.placeholders.push((start, *placeholder));
        self
    }

    /// The unshaped paragraph; call [`Paragraph::layout`] before querying or
    /// painting it.
    pub fn build(&mut self) -> Paragraph {
        let text = std::mem::take(&mut self.text);
        let offsets = Offsets::new(&text);
        let fonts = self.fonts.clone();

        let runs: Vec<Run> = std::mem::take(&mut self.runs)
            .into_iter()
            .map(|(range, style)| Run {
                range: offsets.to_utf16(range.start)..offsets.to_utf16(range.end),
                font: fonts.resolve(&style),
                style,
            })
            .collect();

        let placeholders = std::mem::take(&mut self.placeholders)
            .into_iter()
            .map(|(start, style)| {
                let position = offsets.to_utf16(start);
                let run = runs
                    .iter()
                    .find(|run| run.range.contains(&position))
                    .expect("every placeholder has a run");
                let baseline = placeholder_baseline(&style, run);
                Placeholder {
                    position,
                    style,
                    baseline,
                }
            })
            .collect();

        let default_font = fonts.resolve(&self.style.text_style);
        Paragraph {
            utf16: text.encode_utf16().collect(),
            text,
            offsets,
            runs,
            placeholders,
            default_font,
            style: self.style.clone(),
            fonts,
            layout: None,
        }
    }
}

/// Where a placeholder's baseline lies below its top, from its alignment and
/// the surrounding text's font, as SkParagraph positions placeholders.
fn placeholder_baseline(style: &PlaceholderStyle, run: &Run) -> f32 {
    let size = run.style.font_size;
    let (ascent, descent) = (
        -run.font.metrics.ascent * size,
        run.font.metrics.descent * size,
    );
    match style.alignment {
        PlaceholderAlignment::Baseline => style.baseline_offset,
        PlaceholderAlignment::AboveBaseline => style.height,
        PlaceholderAlignment::BelowBaseline => 0.0,
        PlaceholderAlignment::Top => ascent,
        PlaceholderAlignment::Bottom => style.height - descent,
        PlaceholderAlignment::Middle => {
            // Center the box on the middle of the text's ascent and descent.
            style.height / 2.0 + (ascent - descent) / 2.0
        }
    }
}

/// UTF-8 to UTF-16 offset translation for one text.
struct Offsets {
    /// The UTF-8 and UTF-16 start of every character, then the text's end.
    starts: Vec<(usize, u32)>,
}

impl Offsets {
    fn new(text: &str) -> Self {
        let mut starts = Vec::with_capacity(text.len() + 1);
        let mut utf16 = 0;
        for (index, character) in text.char_indices() {
            starts.push((index, utf16));
            utf16 += character.len_utf16() as u32;
        }
        starts.push((text.len(), utf16));
        Self { starts }
    }

    /// The UTF-16 offset of the character containing UTF-8 offset `index`.
    fn to_utf16(&self, index: usize) -> u32 {
        let position = self.starts.partition_point(|(utf8, _)| *utf8 <= index);
        self.starts[position.saturating_sub(1)].1
    }
}

pub(crate) struct Run {
    /// UTF-16 range.
    range: Range<u32>,
    style: TextStyle,
    font: ResolvedFont,
}

impl Run {
    /// The style the renderer paints this run's glyphs and lines with.
    pub(crate) fn style(&self) -> &TextStyle {
        &self.style
    }
}

struct Placeholder {
    position: u32,
    style: PlaceholderStyle,
    baseline: f32,
}

/// The layouts a font collection shares between equal paragraphs.
pub(crate) type Layouts = LayoutCache<LayoutKey, Layout>;

/// Everything a DirectWrite layout depends on. Paints are not part of it:
/// runs draw with the painting paragraph's own styles, looked up by index.
pub(crate) struct LayoutKey {
    utf16: Box<[u16]>,
    runs: Box<[RunKey]>,
    /// Position and the box's width, height and baseline bits.
    placeholders: Box<[(u32, [u32; 3])]>,
    default_font: FontKey,
    default_size: u32,
    align: TextAlign,
    direction: TextDirection,
    max_lines: Option<usize>,
    ellipsis: bool,
    width: u32,
    /// Font fallback and shaping depend on the language.
    locale: Rc<str>,
}

struct RunKey {
    range: Range<u32>,
    font: FontKey,
    size: u32,
    decoration: TextDecoration,
    features: Box<[([u8; 4], u32)]>,
    locale: Option<Rc<str>>,
}

/// A resolved font's identity. It keeps the collection alive, so comparing
/// collection pointers stays meaningful while the key exists.
struct FontKey {
    font: ResolvedFont,
}

impl FontKey {
    fn matches(&self, font: &ResolvedFont) -> bool {
        let own = &self.font;
        own.family == font.family
            && collection_identity(own) == collection_identity(font)
            && own.weight == font.weight
            && own.stretch == font.stretch
            && own.style == font.style
    }
}

fn collection_identity(font: &ResolvedFont) -> usize {
    font.collection
        .as_ref()
        .map_or(0, |collection| collection.as_raw() as usize)
}

fn hash_font(font: &ResolvedFont, hasher: &mut impl Hasher) {
    font.family[..].hash(hasher);
    collection_identity(font).hash(hasher);
    (font.weight.0, font.stretch.0, font.style.0).hash(hasher);
}

/// Shaped, line-broken text.
///
/// Offsets: range queries, hit tests and [`LineMetrics`] use UTF-16 code
/// units; [`Paragraph::get_line_number_at`] takes UTF-8 bytes
/// (see [`crate::graphics::text`]).
pub struct Paragraph {
    text: String,
    utf16: Vec<u16>,
    offsets: Offsets,
    runs: Vec<Run>,
    placeholders: Vec<Placeholder>,
    default_font: ResolvedFont,
    style: ParagraphStyle,
    fonts: FontCollection,
    layout: Option<Rc<Layout>>,
}

/// An immutable shaped layout, shared through the collection's cache by all
/// paragraphs with the same [`LayoutKey`].
pub(crate) struct Layout {
    native: IDWriteTextLayout,
    width: f32,
    lines: Vec<Line>,
    baselines: BaselineShifts,
    height: f32,
    longest_line: f32,
    truncated: bool,
    glyph_runs: OnceCell<Vec<GlyphRun>>,
    /// The paragraph text's glyph runs as text ranges and font extents,
    /// ordered by text, so a range finds the fonts that shaped it by binary
    /// search. Built from `glyph_runs` on first use.
    shaped_extents: OnceCell<Vec<ShapedExtent>>,
    /// See [`Paragraph::visible_line_right`]. Equal paragraphs at the same
    /// width share it with the rest of the layout.
    visible_line_rights: text::LineRightCache,
}

/// The UTF-16 text one glyph run shapes, with its font's ascent and descent.
struct ShapedExtent {
    text: Range<u32>,
    ascent: f32,
    descent: f32,
}

struct Line {
    metrics: DWRITE_LINE_METRICS,
    /// UTF-16 start.
    start: u32,
    /// The line's top in the paragraph, and DirectWrite's top of the same
    /// line, which drifts from it as rounded lines add up.
    top: f32,
    native_top: f32,
    /// SkParagraph's rounded line height, and the baseline's distance below
    /// the top.
    height: f32,
    baseline: f32,
    /// The ascent and descent of the fonts and placeholders on the line.
    ascent: f32,
    descent: f32,
    left: f32,
    width: f32,
}

impl Line {
    fn end_including_newline(&self) -> u32 {
        self.start + self.metrics.length
    }

    /// How far the line's baseline lies below DirectWrite's.
    fn baseline_offset(&self) -> f32 {
        self.top + self.baseline - (self.native_top + self.metrics.baseline)
    }
}

/// A glyph run as DirectWrite reported it while drawing at the origin.
pub(crate) struct GlyphRun {
    /// The UTF-16 paragraph text the run shapes, or `None` for the runs of
    /// an inline object (the ellipsis sign), which shape the object's text.
    text: Option<Range<u32>>,
    /// The index of the line the run lies on.
    line: usize,
    origin: Point,
    face: Option<IDWriteFontFace>,
    size: f32,
    glyphs: Vec<u16>,
    advances: Vec<f32>,
    offsets: Vec<DWRITE_GLYPH_OFFSET>,
    sideways: bool,
    right_to_left: bool,
}

/// A monochrome embedded bitmap can have different bearings from the outline
/// for the same glyph. Check the strike index so a damage query need not map
/// the much larger bitmap data table. DirectWrite tags are little-endian.
fn has_bitmap_strikes(face: &IDWriteFontFace3) -> Option<bool> {
    for tag in [*b"EBLC", *b"bloc"] {
        let (mut data, mut size, mut context, mut exists) =
            (ptr::null_mut(), 0, ptr::null_mut(), Default::default());
        // SAFETY: The out parameters are valid for the call. A successful
        // lookup holds one table context, which we release before returning.
        unsafe {
            direct2d::reported(
                face.TryGetFontTable(
                    u32::from_le_bytes(tag),
                    &mut data,
                    &mut size,
                    &mut context,
                    &mut exists,
                ),
                "check the font for embedded bitmap strikes",
            )?;
            if exists.as_bool() {
                face.ReleaseFontTable(context);
                return Some(true);
            }
        }
    }
    Some(false)
}

impl GlyphRun {
    pub(crate) fn copy(
        run: &DWRITE_GLYPH_RUN,
        text: Option<Range<u32>>,
        line: usize,
        origin: Point,
    ) -> Self {
        let count = run.glyphCount as usize;
        // SAFETY: DirectWrite's run arrays hold `glyphCount` entries (or are
        // null when absent) for the duration of the callback, which outlasts
        // these copies.
        let (glyphs, advances, offsets) = unsafe {
            (
                copy_array(run.glyphIndices, count),
                copy_array(run.glyphAdvances, count),
                copy_array(run.glyphOffsets, count),
            )
        };
        Self {
            text,
            line,
            origin,
            face: (*run.fontFace).clone(),
            size: run.fontEmSize,
            glyphs,
            advances,
            offsets,
            sideways: run.isSideways.as_bool(),
            right_to_left: run.bidiLevel % 2 == 1,
        }
    }

    /// The ascent and descent of the font that shaped the run, at its size.
    fn font_extent(&self) -> Option<(f32, f32)> {
        let face = self.face.as_ref()?;
        let mut metrics = DWRITE_FONT_METRICS::default();
        // SAFETY: The face is live and the out parameter valid.
        unsafe { face.GetMetrics(&mut metrics) };
        let scale = self.size / f32::from(metrics.designUnitsPerEm.max(1));
        Some((
            f32::from(metrics.ascent) * scale,
            f32::from(metrics.descent) * scale,
        ))
    }

    /// Outlines of the supplied glyph range relative to its own baseline origin.
    /// Spaces have a valid empty box. A native failure leaves the bounds unknown.
    fn outline_bounds(&self, glyphs: Range<usize>) -> Option<Rect> {
        let face = self.face.as_ref()?;
        let glyph_count = glyphs.len();
        if glyph_count == 0 {
            return Some(Rect::new_empty());
        }

        // SAFETY: Creating a geometry has no preconditions.
        let geometry = direct2d::reported(
            unsafe { factories().d2d.CreatePathGeometry() },
            "create a glyph outline",
        )?;
        // SAFETY: A new geometry can be opened once; the arrays hold the
        // selected glyphs and outlive the call, which writes into the sink.
        let outlined = unsafe {
            geometry.Open().and_then(|sink| {
                face.GetGlyphRunOutline(
                    self.size,
                    self.glyphs[glyphs.clone()].as_ptr(),
                    (!self.advances.is_empty()).then(|| self.advances[glyphs.clone()].as_ptr()),
                    (!self.offsets.is_empty()).then(|| self.offsets[glyphs.clone()].as_ptr()),
                    glyph_count as u32,
                    self.sideways,
                    self.right_to_left,
                    &sink,
                )?;
                sink.Close()
            })
        };
        direct2d::reported(outlined, "outline glyphs")?;

        // SAFETY: The geometry is closed and live.
        let bounds = direct2d::reported(
            unsafe { geometry.GetBounds(None) },
            "measure glyph outlines",
        )?;
        let bounds = Rect::new(bounds.left, bounds.top, bounds.right, bounds.bottom);
        // Glyphs without ink (spaces) have no outline: a legitimate absence.
        if bounds.is_empty() {
            Some(Rect::new_empty())
        } else {
            bounds.is_finite().then_some(bounds)
        }
    }
}

/// Copy a native array of `count` elements; empty for a null pointer.
///
/// # Safety
/// A non-null `pointer` must point to `count` initialized elements.
unsafe fn copy_array<T: Clone>(pointer: *const T, count: usize) -> Vec<T> {
    if pointer.is_null() || count == 0 {
        Vec::new()
    } else {
        // SAFETY: Guaranteed by the caller.
        unsafe { std::slice::from_raw_parts(pointer, count) }.to_vec()
    }
}

impl Paragraph {
    fn layout_ref(&self) -> Option<&Layout> {
        self.layout.as_deref()
    }

    /// The right edge of the text on `line` without its trailing whitespace,
    /// or negative infinity if the line has no other text; see
    /// [`text::visible_line_right`]. `None` past the last line.
    pub fn visible_line_right(&self, line: usize) -> Option<f32> {
        let cache = &self.layout_ref()?.visible_line_rights;
        cache.get_or_compute(line, || text::visible_line_right(self, line))
    }

    /// Shape and break lines to fit `width`. An equal paragraph laid out at
    /// the same width before shares its layout.
    pub fn layout(&mut self, width: f32) {
        let hash = self.layout_hash(width);
        let cached = self
            .fonts
            .layouts()
            .borrow()
            .get(hash, |key| self.matches(key, width));
        if let Some(layout) = cached {
            self.layout = Some(layout);
            return;
        }

        self.layout = match self.create_layout(width) {
            Ok(layout) => {
                let layout = Rc::new(layout);
                let key = self.layout_key(width);
                self.fonts
                    .layouts()
                    .borrow_mut()
                    .insert(hash, key, layout.clone());
                Some(layout)
            }
            Err(error) => {
                // DirectWrite only fails here for invalid fonts or memory
                // exhaustion; an unlaid paragraph reports empty metrics.
                crate::diagnostics::report(format_args!(
                    "[rendering] Cannot lay out text: {error}"
                ));
                None
            }
        };
    }

    fn layout_hash(&self, width: f32) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.utf16.hash(&mut hasher);
        for run in &self.runs {
            run.range.hash(&mut hasher);
            hash_font(&run.font, &mut hasher);
            run.style.font_size.to_bits().hash(&mut hasher);
            run.style.decoration.hash(&mut hasher);
            run.style.features.hash(&mut hasher);
            run.style.locale.hash(&mut hasher);
        }
        for placeholder in &self.placeholders {
            placeholder_key(placeholder).hash(&mut hasher);
        }
        hash_font(&self.default_font, &mut hasher);
        self.style.text_style.font_size.to_bits().hash(&mut hasher);
        self.style.align.hash(&mut hasher);
        self.style.direction.hash(&mut hasher);
        self.style.max_lines.hash(&mut hasher);
        self.style.ellipsis.is_some().hash(&mut hasher);
        width.to_bits().hash(&mut hasher);
        self.fonts.locale.hash(&mut hasher);
        hasher.finish()
    }

    /// Whether `key` describes this paragraph laid out at `width`, compared
    /// field by field so a cache hit allocates nothing.
    fn matches(&self, key: &LayoutKey, width: f32) -> bool {
        *key.utf16 == *self.utf16
            && key.runs.len() == self.runs.len()
            && key.runs.iter().zip(&self.runs).all(|(key, run)| {
                key.range == run.range
                    && key.font.matches(&run.font)
                    && key.size == run.style.font_size.to_bits()
                    && key.decoration == run.style.decoration
                    && *key.features == *run.style.features
                    && key.locale == run.style.locale
            })
            && key.placeholders.len() == self.placeholders.len()
            && key
                .placeholders
                .iter()
                .zip(&self.placeholders)
                .all(|(key, placeholder)| *key == placeholder_key(placeholder))
            && key.default_font.matches(&self.default_font)
            && key.default_size == self.style.text_style.font_size.to_bits()
            && key.align == self.style.align
            && key.direction == self.style.direction
            && key.max_lines == self.style.max_lines
            && key.ellipsis == self.style.ellipsis.is_some()
            && key.width == width.to_bits()
            && *key.locale == *self.fonts.locale
    }

    fn layout_key(&self, width: f32) -> LayoutKey {
        LayoutKey {
            utf16: self.utf16.as_slice().into(),
            runs: self
                .runs
                .iter()
                .map(|run| RunKey {
                    range: run.range.clone(),
                    font: FontKey {
                        font: run.font.clone(),
                    },
                    size: run.style.font_size.to_bits(),
                    decoration: run.style.decoration,
                    features: run.style.features.as_slice().into(),
                    locale: run.style.locale.clone(),
                })
                .collect(),
            placeholders: self.placeholders.iter().map(placeholder_key).collect(),
            default_font: FontKey {
                font: self.default_font.clone(),
            },
            default_size: self.style.text_style.font_size.to_bits(),
            align: self.style.align,
            direction: self.style.direction,
            max_lines: self.style.max_lines,
            ellipsis: self.style.ellipsis.is_some(),
            width: width.to_bits(),
            locale: self.fonts.locale.clone(),
        }
    }

    fn create_layout(&self, width: f32) -> Result<Layout> {
        let dwrite = &factories().dwrite;
        let default = &self.default_font;
        let finite = width.is_finite();
        let format = text_format(default, self.style.text_style.font_size, &self.fonts.locale)?;
        let single_line = self.style.max_lines == Some(1);
        // SAFETY: The format is live; these only set options.
        unsafe {
            format.SetReadingDirection(match self.style.direction {
                TextDirection::LTR => DWRITE_READING_DIRECTION_LEFT_TO_RIGHT,
                TextDirection::RTL => DWRITE_READING_DIRECTION_RIGHT_TO_LEFT,
            })?;
            format.SetWordWrapping(if single_line {
                DWRITE_WORD_WRAPPING_NO_WRAP
            } else {
                DWRITE_WORD_WRAPPING_WRAP
            })?;
            // An unbounded layout box has no edge to align to; Skia then
            // lays lines out from the left as well.
            format.SetTextAlignment(alignment(
                if finite {
                    self.style.align
                } else {
                    TextAlign::Left
                },
                self.style.direction,
            ))?;
        }

        let layout_width = if finite { width.max(0.0) } else { f32::MAX };
        // SAFETY: The text and format are live for the call.
        let native =
            unsafe { dwrite.CreateTextLayout(&self.utf16, &format, layout_width, f32::MAX)? };
        apply_line_spacing(&native)?;
        for (index, run) in self.runs.iter().enumerate() {
            apply_run(&native, run, &render::run_effect(index as u32))?;
        }

        for placeholder in &self.placeholders {
            let object: IDWriteInlineObject = InlineBox(DWRITE_INLINE_OBJECT_METRICS {
                width: placeholder.style.width,
                height: placeholder.style.height,
                baseline: placeholder.baseline,
                supportsSideways: false.into(),
            })
            .into();
            // SAFETY: The layout and inline object are live.
            unsafe {
                native.SetInlineObject(
                    &object,
                    DWRITE_TEXT_RANGE {
                        startPosition: placeholder.position,
                        length: 1,
                    },
                )?;
            }
        }

        if self.style.ellipsis.is_some() {
            // The sign takes its font from a text format. Like Skia's, the
            // ellipsis uses the style of the text it ends, not the paragraph's
            // default: labels push a unit-sized style onto a default 14-unit
            // paragraph, whose ellipsis would not fit at all and would make
            // DirectWrite trim every character.
            let sign_format = match self.runs.last() {
                Some(run) => text_format(
                    &run.font,
                    run.style.font_size,
                    run.style.locale.as_deref().unwrap_or(&self.fonts.locale),
                )?,
                None => format.clone(),
            };
            // SAFETY: The layout and format are live.
            unsafe {
                let sign = dwrite.CreateEllipsisTrimmingSign(&sign_format)?;
                native.SetTrimming(
                    &DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        delimiter: 0,
                        delimiterCount: 0,
                    },
                    &sign,
                )?;
            }
        }

        let mut native_lines = line_metrics(&native)?;
        let exceeded_limit = self
            .style
            .max_lines
            .filter(|&limit| native_lines.len() > limit);
        if let Some(max_lines) = exceeded_limit {
            // Cut the box below the last allowed line, so the trimming sign
            // (if any) ends that line, then keep only those lines.
            let height: f32 = native_lines[..max_lines.max(1)]
                .iter()
                .map(|line| line.height)
                .sum();
            // SAFETY: The layout is live.
            unsafe { native.SetMaxHeight(height)? };
            native_lines = line_metrics(&native)?;
            native_lines.truncate(max_lines.max(1));
        }

        // A no-wrap layout can trim horizontally while still having one line.
        let truncated =
            exceeded_limit.is_some() || native_lines.iter().any(|line| line.isTrimmed.as_bool());
        let mut lines = Vec::with_capacity(native_lines.len());
        let (mut start, mut top, mut native_top) = (0, 0.0, 0.0);
        for metrics in native_lines {
            let end = start + metrics.length;
            let content_end = end - metrics.trailingWhitespaceLength;
            let (left, width) = horizontal_extent(&native, start, content_end)?;
            // Without line gaps, DirectWrite's line is exactly as tall as its
            // ascent and descent, with the baseline at the ascent.
            let (ascent, descent) = (metrics.baseline, metrics.height - metrics.baseline);
            let height = metrics.height.round();
            lines.push(Line {
                metrics,
                start,
                top,
                native_top,
                height,
                baseline: height - descent,
                ascent,
                descent,
                left,
                width,
            });
            start = end;
            top += height;
            native_top += metrics.height;
        }

        let longest_line = lines.iter().map(|line| line.width).fold(0.0, f32::max);
        let baselines = BaselineShifts::new(
            lines
                .iter()
                .map(|line| (line.native_top, line.baseline_offset())),
        );
        Ok(Layout {
            native,
            width,
            height: top,
            longest_line,
            truncated,
            lines,
            baselines,
            glyph_runs: OnceCell::new(),
            shaped_extents: OnceCell::new(),
            visible_line_rights: text::LineRightCache::default(),
        })
    }

    /// The widest ascent and descent of the fonts that shaped UTF-16 `range`,
    /// as SkParagraph boxes a run by its own font: a fallback font where one
    /// shaped the text. Text no glyph run covers (a placeholder, a line
    /// break, text an ellipsis trimmed) takes its requested fonts instead.
    fn shaped_extent(&self, range: Range<u32>) -> (f32, f32) {
        // Every character is shaped by exactly one run, so the runs' ranges
        // are disjoint and, ordered by start, their ends ascend as well. A
        // binary search then finds the first run reaching into the range,
        // and every box inspects only the runs it overlaps.
        let extents = self.shaped_extents();
        let first = extents.partition_point(|extent| extent.text.end <= range.start);
        extents[first..]
            .iter()
            .take_while(|extent| extent.text.start < range.end)
            .map(|extent| (extent.ascent, extent.descent))
            .reduce(|(a1, d1), (a2, d2)| (a1.max(a2), d1.max(d2)))
            .unwrap_or_else(|| self.line_font_extent(range))
    }

    fn shaped_extents(&self) -> &[ShapedExtent] {
        let Some(layout) = self.layout_ref() else {
            return &[];
        };

        layout.shaped_extents.get_or_init(|| {
            // Runs arrive in drawing order, which is visual order within a
            // line and puts an ellipsis line's own runs after the text runs of
            // later lines, so they are sorted by text. The ellipsis sign's
            // runs shape the sign's own text and are left out.
            let mut extents: Vec<_> = self
                .glyph_runs()
                .iter()
                .filter_map(|run| {
                    let (ascent, descent) = run.font_extent()?;
                    Some(ShapedExtent {
                        text: run.text.clone()?,
                        ascent,
                        descent,
                    })
                })
                .collect();
            extents.sort_unstable_by_key(|extent| extent.text.start);
            extents
        })
    }

    /// The widest ascent and descent of the requested fonts of the runs
    /// overlapping `range`, or of the default style when none does, as for
    /// an empty line.
    fn line_font_extent(&self, range: Range<u32>) -> (f32, f32) {
        let extent = |font: &ResolvedFont, size: f32| {
            (-font.metrics.ascent * size, font.metrics.descent * size)
        };
        // The builder appends runs in text order without overlaps, so their
        // ends ascend too and a binary search finds the first one reaching
        // into the range. Boxes of text no glyph run shapes (a line of
        // placeholders) come here one by one, so a scan of every run per box
        // would be quadratic. An empty range counts as its next character.
        let end = range.end.max(range.start + 1);
        let first = self
            .runs
            .partition_point(|run| run.range.end <= range.start);
        self.runs[first..]
            .iter()
            .take_while(|run| run.range.start < end)
            .map(|run| extent(&run.font, run.style.font_size))
            .reduce(|(a1, d1), (a2, d2)| (a1.max(a2), d1.max(d2)))
            .unwrap_or_else(|| extent(&self.default_font, self.style.text_style.font_size))
    }

    /// Draw with the top-left corner of the layout box at `origin`.
    pub fn paint(&self, canvas: &Canvas, origin: impl Into<Point>) {
        let Some(layout) = self.layout_ref() else {
            return;
        };

        let origin = origin.into();
        let target = DrawTarget::Paint {
            canvas,
            origin_y: origin.y,
            runs: &self.runs,
            inherited: None,
            baselines: &layout.baselines,
        };
        // SAFETY: The target outlives the synchronous Draw call, which only
        // hands its pointer back to the renderer.
        let result = unsafe {
            layout.native.Draw(
                Some(target.as_context()),
                self.fonts.renderer(),
                origin.x,
                origin.y,
            )
        };
        if let Err(error) = result {
            crate::diagnostics::report(format_args!("[rendering] Cannot draw text: {error}"));
        }
    }

    pub fn max_width(&self) -> f32 {
        self.layout_ref().map_or(0.0, |layout| layout.width)
    }

    pub fn height(&self) -> f32 {
        self.layout_ref().map_or(0.0, |layout| layout.height)
    }

    /// The width of the widest line.
    pub fn longest_line(&self) -> f32 {
        self.layout_ref().map_or(0.0, |layout| layout.longest_line)
    }

    /// Whether DirectWrite trimmed a line or the paragraph exceeded its line limit.
    pub fn is_truncated(&self) -> bool {
        self.layout_ref().is_some_and(|layout| layout.truncated)
    }

    /// The first line's alphabetic baseline, from the paragraph top. Like
    /// SkParagraph, this is the first line's font ascent, which differs from
    /// its painted baseline by the line height's rounding.
    pub fn alphabetic_baseline(&self) -> f32 {
        self.layout_ref()
            .and_then(|layout| layout.lines.first())
            .map_or(0.0, |line| line.ascent)
    }

    /// Boxes covering the UTF-16 `range`, one or more per line it touches.
    pub fn get_rects_for_range(
        &self,
        range: Range<usize>,
        height_style: RectHeightStyle,
        width_style: RectWidthStyle,
    ) -> Vec<TextBox> {
        let Some(layout) = self.layout_ref() else {
            return Vec::new();
        };

        let end = range.end.min(self.utf16.len()) as u32;
        let start = (range.start as u32).min(end);
        if start == end {
            return Vec::new();
        }

        let Some(hits) = direct2d::reported(
            hit_test_range(&layout.native, start, end - start),
            "hit test a text range",
        ) else {
            return Vec::new();
        };

        let mut boxes: Vec<TextBox> = hits
            .iter()
            .filter_map(|hit| {
                let line = layout.line_at(hit.textPosition)?;
                let (top, bottom) = match height_style {
                    // The run's own font box around the line's baseline.
                    RectHeightStyle::Tight => {
                        let (ascent, descent) =
                            self.shaped_extent(hit.textPosition..hit.textPosition + hit.length);
                        let baseline = line.top + line.baseline;
                        (baseline - ascent, baseline + descent)
                    }
                    // The line's tallest extent around its baseline, without
                    // the rounding the line height adds.
                    RectHeightStyle::Max => {
                        let baseline = line.top + line.baseline;
                        (baseline - line.ascent, baseline + line.descent)
                    }
                    _ => (line.top, line.top + line.height),
                };
                Some(TextBox {
                    rect: Rect::new(hit.left, top, hit.left + hit.width, bottom),
                    direct: if hit.bidiLevel % 2 == 1 {
                        TextDirection::RTL
                    } else {
                        TextDirection::LTR
                    },
                })
            })
            .collect();

        if width_style == RectWidthStyle::Max {
            // Extend each line's last box to the widest box's right edge.
            let right = boxes
                .iter()
                .map(|text_box| text_box.rect.right)
                .fold(f32::MIN, f32::max);
            for index in 0..boxes.len() {
                let last_on_line = boxes
                    .get(index + 1)
                    .is_none_or(|next| next.rect.top != boxes[index].rect.top);
                if last_on_line {
                    boxes[index].rect.right = right;
                }
            }
        }

        boxes
    }

    /// The boxes of every placeholder, in the order they were added.
    pub fn get_rects_for_placeholders(&self) -> Vec<TextBox> {
        let Some(layout) = self.layout_ref() else {
            return Vec::new();
        };

        self.placeholders
            .iter()
            .filter_map(|placeholder| {
                let line = layout.line_at(placeholder.position)?;
                let (x, _) = direct2d::reported(
                    hit_test_position(&layout.native, placeholder.position),
                    "hit test a placeholder",
                )?;
                let top = line.top + line.baseline - placeholder.baseline;
                Some(TextBox {
                    rect: Rect::from_xywh(
                        x,
                        top,
                        placeholder.style.width,
                        placeholder.style.height,
                    ),
                    direct: TextDirection::LTR,
                })
            })
            .collect()
    }

    /// The UTF-16 offset nearest to `point`, in paragraph coordinates.
    pub fn get_glyph_position_at_coordinate(
        &self,
        point: impl Into<Point>,
    ) -> PositionWithAffinity {
        let downstream = |position: u32| PositionWithAffinity {
            position: position as i32,
            affinity: Affinity::Downstream,
        };
        let Some(layout) = self.layout_ref() else {
            return downstream(0);
        };

        let point = point.into();
        let y = layout.native_y(point.y);
        let (mut trailing, mut inside) = (false.into(), false.into());
        let mut hit = DWRITE_HIT_TEST_METRICS::default();
        // SAFETY: The layout is live and the out parameters valid.
        let tested = unsafe {
            layout
                .native
                .HitTestPoint(point.x, y, &mut trailing, &mut inside, &mut hit)
        };
        if direct2d::reported(tested, "hit test a point").is_none() {
            return downstream(0);
        }

        let hit_newline = matches!(self.utf16.get(hit.textPosition as usize), Some(0x0A | 0x0D));
        if trailing.as_bool() && !hit_newline {
            // Past a glyph's middle: the boundary after it, attached to the
            // text before (upstream), as SkParagraph reports it.
            PositionWithAffinity {
                position: (hit.textPosition + hit.length) as i32,
                affinity: Affinity::Upstream,
            }
        } else {
            // A point beyond a hard-broken line ends before its newline.
            downstream(hit.textPosition)
        }
    }

    pub fn get_line_metrics(&self) -> Vec<LineMetrics> {
        let Some(layout) = self.layout_ref() else {
            return Vec::new();
        };

        (0..layout.lines.len())
            .map(|index| layout.line_metrics(index))
            .collect()
    }

    pub fn get_line_metrics_at(&self, line_number: usize) -> Option<LineMetrics> {
        let layout = self.layout_ref()?;
        (line_number < layout.lines.len()).then(|| layout.line_metrics(line_number))
    }

    /// The number of lines.
    pub fn line_number(&self) -> usize {
        self.layout_ref().map_or(0, |layout| layout.lines.len())
    }

    /// The line containing UTF-8 byte offset `index`, or `None` past the end.
    pub fn get_line_number_at(&self, index: usize) -> Option<usize> {
        if index >= self.text.len() {
            return None;
        }

        let position = self.offsets.to_utf16(index);
        let layout = self.layout_ref()?;
        layout
            .lines
            .iter()
            .position(|line| position < line.end_including_newline())
    }

    fn glyph_runs(&self) -> &[GlyphRun] {
        let Some(layout) = self.layout_ref() else {
            return &[];
        };

        layout.glyph_runs.get_or_init(|| {
            let runs = RefCell::default();
            let target = DrawTarget::Collect {
                runs: &runs,
                baselines: &layout.baselines,
                inline_object: false,
            };
            // SAFETY: As in `paint`.
            let result = unsafe {
                layout
                    .native
                    .Draw(Some(target.as_context()), self.fonts.renderer(), 0.0, 0.0)
            };
            if let Err(error) = result {
                crate::diagnostics::report(format_args!(
                    "[rendering] Cannot read glyph runs: {error}"
                ));
            }
            runs.into_inner()
        })
    }

    fn first_line_runs(&self) -> impl Iterator<Item = &GlyphRun> {
        self.glyph_runs().iter().filter(|run| run.line == 0)
    }

    /// The ink bounds of the first glyph on the first line, in paragraph
    /// coordinates, or `None` when that line paints no glyph with ink.
    ///
    /// Reads the shaped runs, so it reflects the fallback font shaping chose.
    pub fn first_glyph_ink_bounds(&mut self) -> Option<Rect> {
        let run = self.first_line_runs().find(|run| !run.glyphs.is_empty())?;
        let bounds = run
            .outline_bounds(0..1)
            .filter(|bounds| !bounds.is_empty())?;
        let y = render::painted_baseline(0.0, run.origin.y);
        Some(bounds.with_offset((run.origin.x, y)))
    }

    /// The y coordinate at which the first line's first glyph run is actually
    /// painted, or `None` when that line paints no glyphs.
    ///
    /// Runs are painted at their baseline rounded within the paragraph, like
    /// SkParagraph's, while [`Paragraph::alphabetic_baseline`] and the line
    /// metrics keep the unrounded value. Unit-sized timer labels amplify that
    /// difference when scaled, so they position text by this painted
    /// baseline instead.
    pub fn painted_baseline(&mut self) -> Option<f32> {
        let run = self.first_line_runs().find(|run| !run.glyphs.is_empty())?;
        run.origin
            .y
            .is_finite()
            .then(|| render::painted_baseline(0.0, run.origin.y))
    }

    /// Conservative painted glyph bounds for undecorated text. Color formats
    /// need not fit the outline box. Missing metrics require a full restore.
    pub fn paint_vertical_bounds(&self) -> Option<[f32; 2]> {
        let (mut top, mut bottom) = (f32::INFINITY, f32::NEG_INFINITY);
        for run in self.glyph_runs() {
            let face: IDWriteFontFace3 = run.face.as_ref()?.cast().ok()?;
            // SAFETY: The run retains this face throughout the query.
            if run.sideways || unsafe { face.IsColorFont() }.as_bool() || has_bitmap_strikes(&face)?
            {
                return None;
            }
            let metrics = face_metrics(&face, run.size);
            if metrics.bottom <= metrics.top {
                return None;
            }
            let y = render::painted_baseline(0.0, run.origin.y);
            let (mut above, mut below) = (0.0_f32, 0.0_f32);
            for offset in &run.offsets {
                above = above.min(-offset.ascenderOffset);
                below = below.max(-offset.ascenderOffset);
            }
            top = top.min(y + metrics.top + above);
            bottom = bottom.max(y + metrics.bottom + below);
        }
        (top <= bottom).then_some([top, bottom])
    }

    /// The union of positioned glyph outlines in paragraph coordinates, or
    /// `None` without outlines. Includes overhangs beyond the text's advance.
    /// Keep the unrounded result when measuring at unit font size for later
    /// scaling. Color and bitmap glyphs can paint outside their outlines.
    pub fn glyph_outline_bounds(&mut self) -> Option<Rect> {
        let mut bounds = Rect::new_empty();
        for run in self.glyph_runs() {
            // Ask DirectWrite for the positioned run in one call. The shaper's
            // advances, RTL direction and combining-mark offsets all affect x.
            let outline = run.outline_bounds(0..run.glyphs.len())?;
            let y = render::painted_baseline(0.0, run.origin.y);
            bounds.join(outline.with_offset((run.origin.x, y)));
        }
        (!bounds.is_empty()).then_some(bounds)
    }

    /// The vertical extent of the unrounded, positioned glyph outlines.
    pub fn glyph_outline_vertical_bounds(&mut self) -> Option<[f32; 2]> {
        self.glyph_outline_bounds()
            .map(|bounds| [bounds.top, bounds.bottom])
    }
}

impl Layout {
    /// The y coordinate in DirectWrite's layout of the point at paragraph
    /// coordinate `y`, so its hit tests find the line drawn there.
    fn native_y(&self, y: f32) -> f32 {
        let Some(line) = self
            .lines
            .iter()
            .rev()
            .find(|line| line.top <= y)
            .or(self.lines.first())
        else {
            return y;
        };

        let native = y - line.baseline_offset();
        let native_bottom = line.native_top + line.metrics.height;
        let within_line = y >= line.top && y < line.top + line.height;
        if within_line && !(line.native_top..native_bottom).contains(&native) {
            // The rounded line reaches up to half a unit past DirectWrite's;
            // the line's baseline is a point on the same line.
            line.native_top + line.metrics.baseline
        } else {
            native
        }
    }

    fn line_at(&self, position: u32) -> Option<&Line> {
        // Range queries often hit the last lines of long documents. Their
        // ordered UTF-16 ends allow logarithmic lookup instead of rescanning
        // the prefix for every glyph box.
        let index = self
            .lines
            .partition_point(|line| position >= line.end_including_newline());
        self.lines.get(index).or(self.lines.last())
    }

    fn line_metrics(&self, index: usize) -> LineMetrics {
        let line = &self.lines[index];
        let end_including_newline = line.end_including_newline();
        LineMetrics {
            start_index: line.start as usize,
            end_index: (end_including_newline - line.metrics.newlineLength) as usize,
            end_excluding_whitespaces: (end_including_newline
                - line.metrics.trailingWhitespaceLength)
                as usize,
            end_including_newline: end_including_newline as usize,
            // Like SkParagraph, the last line counts as hard broken.
            hard_break: line.metrics.newlineLength > 0 || index + 1 == self.lines.len(),
            ascent: f64::from(line.ascent),
            descent: f64::from(line.descent),
            unscaled_ascent: f64::from(line.ascent),
            height: f64::from(line.height),
            width: f64::from(line.width),
            left: f64::from(line.left),
            baseline: f64::from(line.top + line.baseline),
            line_number: index,
        }
    }
}

/// Lay lines out as tall as the fonts each one uses, without their line
/// gaps; the paragraph rounds them like SkParagraph (see the module
/// documentation).
fn apply_line_spacing(native: &IDWriteTextLayout) -> Result<()> {
    let layout: IDWriteTextLayout3 = native.cast()?;
    // SAFETY: The options are a plain value valid for the call.
    unsafe {
        layout.SetLineSpacing(&DWRITE_LINE_SPACING {
            method: DWRITE_LINE_SPACING_METHOD_PROPORTIONAL,
            height: 1.0,
            baseline: 1.0,
            leadingBefore: 0.0,
            fontLineGapUsage: DWRITE_FONT_LINE_GAP_USAGE_DISABLED,
        })
    }
}

/// A DirectWrite text format for `font` at `size`, laid out for `locale`.
/// The format's locale is the whole layout's: DirectWrite's font fallback
/// and shaping choose fonts and glyph forms for it.
fn text_format(font: &ResolvedFont, size: f32, locale: &str) -> Result<IDWriteTextFormat> {
    // SAFETY: Every argument is live for the call.
    unsafe {
        factories().dwrite.CreateTextFormat(
            &font.family,
            font.collection.as_deref(),
            font.weight,
            font.style,
            font.stretch,
            size,
            &HSTRING::from(locale),
        )
    }
}

fn alignment(align: TextAlign, direction: TextDirection) -> DWRITE_TEXT_ALIGNMENT {
    match align {
        TextAlign::Left if direction == TextDirection::RTL => DWRITE_TEXT_ALIGNMENT_TRAILING,
        TextAlign::Right if direction == TextDirection::RTL => DWRITE_TEXT_ALIGNMENT_LEADING,
        TextAlign::Left | TextAlign::Start => DWRITE_TEXT_ALIGNMENT_LEADING,
        TextAlign::Right | TextAlign::End => DWRITE_TEXT_ALIGNMENT_TRAILING,
        TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
        TextAlign::Justify => DWRITE_TEXT_ALIGNMENT_JUSTIFIED,
    }
}

/// A placeholder's position and box, as compared by layout keys.
fn placeholder_key(placeholder: &Placeholder) -> (u32, [u32; 3]) {
    (
        placeholder.position,
        [
            placeholder.style.width.to_bits(),
            placeholder.style.height.to_bits(),
            placeholder.baseline.to_bits(),
        ],
    )
}

fn apply_run(native: &IDWriteTextLayout, run: &Run, effect: &IUnknown) -> Result<()> {
    let range = DWRITE_TEXT_RANGE {
        startPosition: run.range.start,
        length: run.range.end - run.range.start,
    };
    let font = &run.font;
    let style = &run.style;
    // SAFETY: The layout and every object passed are live for the calls.
    unsafe {
        if let Some(collection) = &font.collection {
            native.SetFontCollection(collection, range)?;
        }
        native.SetFontFamilyName(&font.family, range)?;
        native.SetFontWeight(font.weight, range)?;
        native.SetFontStyle(font.style, range)?;
        native.SetFontStretch(font.stretch, range)?;
        native.SetFontSize(style.font_size, range)?;
        native.SetUnderline(style.decoration.contains(TextDecoration::UNDERLINE), range)?;
        native.SetStrikethrough(
            style.decoration.contains(TextDecoration::LINE_THROUGH),
            range,
        )?;
        native.SetDrawingEffect(effect, range)?;

        // A run with a locale of its own overrides the layout's.
        if let Some(locale) = &style.locale {
            native.SetLocaleName(&HSTRING::from(&**locale), range)?;
        }

        if !style.features.is_empty() {
            let typography = factories().dwrite.CreateTypography()?;
            for &(tag, value) in &style.features {
                typography.AddFontFeature(DWRITE_FONT_FEATURE {
                    nameTag: DWRITE_FONT_FEATURE_TAG(u32::from_le_bytes(tag)),
                    parameter: value,
                })?;
            }
            native.SetTypography(&typography, range)?;
        }
    }

    Ok(())
}

fn line_metrics(native: &IDWriteTextLayout) -> Result<Vec<DWRITE_LINE_METRICS>> {
    let mut count = 0;
    // SAFETY: Asking for the count with no buffer fails with
    // ERROR_INSUFFICIENT_BUFFER (as an HRESULT) and sets `count`.
    match unsafe { native.GetLineMetrics(None, &mut count) } {
        Ok(()) => return Ok(Vec::new()),
        Err(error) if error.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() => {}
        Err(error) => return Err(error),
    }

    let mut lines = vec![DWRITE_LINE_METRICS::default(); count as usize];
    // SAFETY: The buffer holds `count` entries.
    unsafe { native.GetLineMetrics(Some(&mut lines), &mut count)? };
    lines.truncate(count as usize);
    Ok(lines)
}

fn hit_test_range(
    native: &IDWriteTextLayout,
    start: u32,
    length: u32,
) -> Result<Vec<DWRITE_HIT_TEST_METRICS>> {
    let mut count = 0;
    // SAFETY: As in `line_metrics`.
    match unsafe { native.HitTestTextRange(start, length, 0.0, 0.0, None, &mut count) } {
        Ok(()) => return Ok(Vec::new()),
        Err(error) if error.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() => {}
        Err(error) => return Err(error),
    }

    let mut hits = vec![DWRITE_HIT_TEST_METRICS::default(); count as usize];
    // SAFETY: The buffer holds `count` entries.
    unsafe { native.HitTestTextRange(start, length, 0.0, 0.0, Some(&mut hits), &mut count)? };
    hits.truncate(count as usize);
    Ok(hits)
}

/// The x and y of the caret before UTF-16 `position`.
fn hit_test_position(native: &IDWriteTextLayout, position: u32) -> Result<(f32, f32)> {
    let (mut x, mut y) = (0.0, 0.0);
    let mut metrics = DWRITE_HIT_TEST_METRICS::default();
    // SAFETY: The layout is live and the out parameters valid.
    unsafe { native.HitTestTextPosition(position, false, &mut x, &mut y, &mut metrics)? };
    Ok((x, y))
}

/// The left edge and width of a line's content (UTF-16 `start..end`,
/// excluding trailing whitespace). An empty line reports its caret position.
fn horizontal_extent(native: &IDWriteTextLayout, start: u32, end: u32) -> Result<(f32, f32)> {
    if end <= start {
        return Ok((hit_test_position(native, start)?.0, 0.0));
    }

    let hits = hit_test_range(native, start, end - start)?;
    let left = hits.iter().map(|hit| hit.left).fold(f32::MAX, f32::min);
    let right = hits
        .iter()
        .map(|hit| hit.left + hit.width)
        .fold(f32::MIN, f32::max);
    Ok(if hits.is_empty() {
        (0.0, 0.0)
    } else {
        (left, right - left)
    })
}

#[cfg(test)]
mod tests {
    use crate::graphics::{
        Color,
        backends::direct2d::text::paragraph::{Offsets, Paragraph},
        surfaces,
        text::{
            FontContext, FontMgr, FontStyle, ParagraphBuilder, ParagraphStyle,
            PlaceholderAlignment, PlaceholderStyle, RectHeightStyle, RectWidthStyle, TextAlign,
            TextBaseline, TextDecoration, TextStyle,
        },
    };
    use std::{ops::Range, rc::Rc};

    /// What a cache test paragraph varies from the shared base: "Hello" in
    /// 14-unit Fira Sans, bold from byte `bold_from` on, before an optional
    /// placeholder, laid out 200 units wide. `runs` changes only the styles
    /// of the text runs and `default` only the paragraph's default style, so
    /// each key field is tested on its own: a change to both would still
    /// pass if either field were missing from the key.
    struct Variant {
        text: &'static str,
        bold_from: usize,
        width: f32,
        placeholder_width: Option<f32>,
        runs: fn(&mut TextStyle),
        default: fn(&mut TextStyle),
        paragraph: fn(&mut ParagraphStyle),
    }

    const BASE: Variant = Variant {
        text: "Hello",
        bold_from: 2,
        width: 200.0,
        placeholder_width: None,
        runs: |_| {},
        default: |_| {},
        paragraph: |_| {},
    };

    #[track_caller]
    fn build(fonts: &FontContext, variant: &Variant) -> Paragraph {
        let mut base = TextStyle::new();
        base.set_font_families(&["Fira Sans"]).set_font_size(14.0);
        let mut default = base.clone();
        (variant.default)(&mut default);
        let mut style = base;
        (variant.runs)(&mut style);
        let mut bold = style.clone();
        bold.set_font_style(FontStyle::bold());
        let mut paragraph_style = ParagraphStyle::new();
        paragraph_style.set_text_style(&default);
        (variant.paragraph)(&mut paragraph_style);

        let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
        let (regular, emphasized) = variant.text.split_at(variant.bold_from);
        builder.push_style(&style).add_text(regular).pop();
        builder.push_style(&bold).add_text(emphasized).pop();
        if let Some(width) = variant.placeholder_width {
            builder.push_style(&style);
            builder.add_placeholder(&PlaceholderStyle::new(
                width,
                10.0,
                PlaceholderAlignment::Baseline,
                TextBaseline::Alphabetic,
                8.0,
            ));
            builder.pop();
        }
        let mut paragraph = builder.build();
        paragraph.layout(variant.width);
        paragraph
    }

    #[track_caller]
    fn shares_layout(a: &Paragraph, b: &Paragraph) -> bool {
        Rc::ptr_eq(
            a.layout.as_ref().expect("the base paragraph is laid out"),
            b.layout
                .as_ref()
                .expect("the variant paragraph is laid out"),
        )
    }

    #[test]
    fn paragraphs_share_a_cached_layout_only_when_shaping_is_equal() {
        // Labels rebuild their paragraphs every frame, so equal paragraphs
        // share one shaped layout. Every input to shaping or line breaking
        // must keep layouts apart; paints must not.
        let fonts = FontContext::new(FontMgr::new());
        let base = build(&fonts, &BASE);
        let repaint = Variant {
            runs: |style| {
                style.set_color(Color::RED);
            },
            ..BASE
        };
        assert!(shares_layout(&base, &build(&fonts, &repaint)));

        let different: &[(&str, Variant)] = &[
            (
                "text",
                Variant {
                    text: "Hellp",
                    ..BASE
                },
            ),
            (
                "run boundary",
                Variant {
                    bold_from: 3,
                    ..BASE
                },
            ),
            (
                "font size",
                Variant {
                    runs: |style| {
                        style.set_font_size(15.0);
                    },
                    ..BASE
                },
            ),
            (
                "font family",
                Variant {
                    runs: |style| {
                        style.set_font_families(&["LiveSplit Timer"]);
                    },
                    ..BASE
                },
            ),
            (
                "font feature",
                Variant {
                    runs: |style| style.add_font_feature("kern", 0),
                    ..BASE
                },
            ),
            (
                "decoration",
                Variant {
                    runs: |style| {
                        style.set_decoration_type(TextDecoration::UNDERLINE);
                    },
                    ..BASE
                },
            ),
            (
                "placeholder",
                Variant {
                    placeholder_width: Some(10.0),
                    ..BASE
                },
            ),
            (
                "alignment",
                Variant {
                    paragraph: |paragraph| {
                        paragraph.set_text_align(TextAlign::Center);
                    },
                    ..BASE
                },
            ),
            (
                "line limit",
                Variant {
                    paragraph: |paragraph| {
                        paragraph.set_max_lines(1);
                    },
                    ..BASE
                },
            ),
            (
                "ellipsis",
                Variant {
                    paragraph: |paragraph| {
                        paragraph.set_ellipsis("\u{2026}");
                    },
                    ..BASE
                },
            ),
            (
                "width",
                Variant {
                    width: 201.0,
                    ..BASE
                },
            ),
            (
                "default font size",
                Variant {
                    default: |style| {
                        style.set_font_size(15.0);
                    },
                    ..BASE
                },
            ),
            (
                "default font family",
                Variant {
                    default: |style| {
                        style.set_font_families(&["LiveSplit Timer"]);
                    },
                    ..BASE
                },
            ),
            (
                "default font weight",
                Variant {
                    default: |style| {
                        style.set_font_style(FontStyle::bold());
                    },
                    ..BASE
                },
            ),
            (
                "font weight",
                Variant {
                    runs: |style| {
                        style.set_font_style(FontStyle::bold());
                    },
                    ..BASE
                },
            ),
        ];
        for (what, variant) in different {
            assert!(
                !shares_layout(&base, &build(&fonts, variant)),
                "paragraphs differing in {what} share a layout",
            );
        }

        // Placeholders of different sizes shape differently too.
        let narrow = build(
            &fonts,
            &Variant {
                placeholder_width: Some(10.0),
                ..BASE
            },
        );
        let wide = build(
            &fonts,
            &Variant {
                placeholder_width: Some(12.0),
                ..BASE
            },
        );
        assert!(
            !shares_layout(&narrow, &wide),
            "placeholder sizes share a layout"
        );
    }

    #[test]
    fn a_cached_layout_paints_with_the_painting_paragraphs_colors() {
        // The second paragraph reuses the first one's layout, but its runs
        // draw with its own paint.
        let fonts = FontContext::new(FontMgr::new());
        let blue = build(
            &fonts,
            &Variant {
                runs: |style| {
                    style.set_color(Color::BLUE);
                },
                ..BASE
            },
        );
        let red = build(
            &fonts,
            &Variant {
                runs: |style| {
                    style.set_color(Color::RED);
                },
                ..BASE
            },
        );
        assert!(shares_layout(&blue, &red));

        let mut surface = surfaces::raster_n32_premul((80, 30)).unwrap();
        red.paint(surface.canvas(), (2.0, 2.0));
        let pixels = surface.peek_pixels().unwrap();
        // Premultiplied BGRA: count opaque-ish pixels by their dominant channel.
        let (mut reddish, mut bluish) = (0, 0);
        for &[b, _, r, a] in pixels.bytes().unwrap().as_chunks::<4>().0 {
            if a > 128 {
                if r > b {
                    reddish += 1;
                } else {
                    bluish += 1;
                }
            }
        }
        assert!(
            reddish > 0 && bluish == 0,
            "{reddish} red and {bluish} blue pixels"
        );
    }

    /// `text` in 14-unit Fira Sans (or `size`), laid out `width` wide, with
    /// an ellipsis when `trimmed`.
    #[track_caller]
    fn fira_paragraph(
        fonts: &FontContext,
        text: &str,
        size: f32,
        width: f32,
        trimmed: bool,
    ) -> Paragraph {
        let mut text_style = TextStyle::new();
        text_style
            .set_font_families(&["Fira Sans"])
            .set_font_size(size);
        let mut paragraph_style = ParagraphStyle::new();
        paragraph_style.set_text_style(&text_style);
        if trimmed {
            paragraph_style.set_ellipsis("\u{2026}");
        }
        let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
        builder.add_text(text);
        let mut paragraph = builder.build();
        paragraph.layout(width);
        paragraph
    }

    /// Assert that the tight box of UTF-16 `range` on line `line` is the
    /// box of a font with `ascent` and `descent` around that line's
    /// baseline.
    #[track_caller]
    fn assert_boxed_by(
        paragraph: &Paragraph,
        range: Range<usize>,
        line: usize,
        (ascent, descent): (f64, f64),
    ) {
        let baseline = paragraph.get_line_metrics()[line].baseline;
        let boxes =
            paragraph.get_rects_for_range(range, RectHeightStyle::Tight, RectWidthStyle::Tight);
        assert!(!boxes.is_empty(), "the range has a box");
        let near = |actual: f32, expected: f64| (f64::from(actual) - expected).abs() < 0.01;
        for text_box in boxes {
            assert!(
                near(text_box.rect.top, baseline - ascent)
                    && near(text_box.rect.bottom, baseline + descent),
                "box {:?} is not the box of ascent {ascent} and descent {descent} around baseline {baseline}",
                text_box.rect,
            );
        }
    }

    /// The ascent and descent of the font that shapes `text` on its own.
    #[track_caller]
    fn shaping_font_extent(fonts: &FontContext, text: &str, size: f32) -> (f64, f64) {
        let lines = fira_paragraph(fonts, text, size, 1000.0, false).get_line_metrics();
        (lines[0].ascent, lines[0].descent)
    }

    #[test]
    fn the_ellipsis_does_not_box_the_text_it_follows() {
        // The ellipsis sign's glyph run reports positions in the sign's own
        // text, which overlap the line's first character. A 28-unit sign
        // after 14-unit text must not make that character's box 28 units
        // tall.
        let fonts = FontContext::new(FontMgr::new());
        let mut small = TextStyle::new();
        small.set_font_families(&["Fira Sans"]).set_font_size(14.0);
        let mut large = small.clone();
        large.set_font_size(28.0);
        let mut paragraph_style = ParagraphStyle::new();
        paragraph_style
            .set_text_style(&small)
            .set_max_lines(1)
            .set_ellipsis("\u{2026}");
        let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
        builder.push_style(&small).add_text("abcdefghij").pop();
        builder
            .push_style(&large)
            .add_text("klmnopqrstuvwxyz")
            .pop();
        let mut paragraph = builder.build();
        paragraph.layout(150.0);

        for range in [0..1, 1..2] {
            let boxes = paragraph.get_rects_for_range(
                range.clone(),
                RectHeightStyle::Tight,
                RectWidthStyle::Tight,
            );
            assert_eq!(boxes.len(), 1);
            let height = boxes[0].rect.height();
            assert!(
                (height - 16.8).abs() < 0.01,
                "character {range:?} is boxed {height} tall instead of its 14-unit font's 16.8",
            );
        }
    }

    #[test]
    fn trimmed_lines_box_their_text_by_its_own_fallback_font() {
        // With an ellipsis on every overflowing line, DirectWrite draws the
        // lines' text runs first and their signs after them, so runs do not
        // arrive in line order. Each line's text must still find the
        // fallback font that shaped it.
        let fonts = FontContext::new(FontMgr::new());
        // The trimmed lines also hold the Fira Sans ellipsis, so the fallback
        // font's extents come from the text shaped on its own.
        let line = "\u{5D0}".repeat(30);
        let fallback = shaping_font_extent(&fonts, &line, 14.0);
        let text = [line.as_str(); 4].join("\n");
        let paragraph = fira_paragraph(&fonts, &text, 14.0, 100.0, true);
        assert_eq!(paragraph.get_line_metrics().len(), 4);
        for index in 0..4 {
            let start = index * 31;
            assert_boxed_by(&paragraph, start..start + 1, index, fallback);
        }
    }

    #[test]
    fn lines_rounding_to_no_height_still_box_by_their_fonts() {
        // At a quarter unit, lines round to no height, which puts their
        // baselines above their tops. Their text is still boxed by the
        // fallback font that shaped it.
        let fonts = FontContext::new(FontMgr::new());
        let paragraph = fira_paragraph(&fonts, "\u{6F22}\n\u{6F22}", 0.25, 100.0, false);
        let lines = paragraph.get_line_metrics();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].height, 0.0, "the line rounds to no height");
        let fallback = shaping_font_extent(&fonts, "\u{6F22}", 0.25);
        assert_boxed_by(&paragraph, 0..1, 0, fallback);
        assert_boxed_by(&paragraph, 2..3, 1, fallback);
    }

    #[test]
    fn fallback_lines_take_the_extents_of_the_fonts_that_shaped_them() {
        // Fira Sans has no CJK glyphs, so Windows' fallback font shapes the
        // second line. Like SkParagraph's, that line is as tall as the
        // fallback font, which is taller than Fira Sans, instead of reusing
        // the requested font's extents and clipping the glyphs.
        let fonts = FontContext::new(FontMgr::new());
        let mut text_style = TextStyle::new();
        text_style
            .set_font_families(&["Fira Sans"])
            .set_font_size(14.0);
        let mut paragraph_style = ParagraphStyle::new();
        paragraph_style.set_text_style(&text_style);
        let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
        builder.add_text("abc\n\u{6F22}\u{5B57}");
        let mut paragraph = builder.build();
        paragraph.layout(1000.0);

        let lines = paragraph.get_line_metrics();
        assert_eq!(lines.len(), 2);
        let extent = |index: usize| lines[index].ascent + lines[index].descent;
        assert!(
            extent(1) > extent(0),
            "the fallback line's extent {} is not above Fira Sans's {}",
            extent(1),
            extent(0),
        );
        for line in &lines {
            assert_eq!(line.height, (line.ascent + line.descent).round());
        }
        assert_eq!(
            f64::from(paragraph.height()),
            lines.iter().map(|line| line.height).sum::<f64>(),
        );

        // Selections and carets box the CJK text by the fallback font too.
        let boxes =
            paragraph.get_rects_for_range(4..6, RectHeightStyle::Tight, RectWidthStyle::Tight);
        assert_eq!(boxes.len(), 1);
        let near = |actual: f32, expected: f64| (f64::from(actual) - expected).abs() < 0.01;
        let line = &lines[1];
        assert!(
            near(boxes[0].rect.top, line.baseline - line.ascent)
                && near(boxes[0].rect.bottom, line.baseline + line.descent),
            "the fallback text's box {:?} is not its font's box around baseline {}",
            boxes[0].rect,
            line.baseline,
        );
    }

    #[test]
    fn offsets_translate_utf8_to_utf16() {
        // "é" is two UTF-8 bytes and one UTF-16 unit; "𝄞" is four and two.
        let offsets = Offsets::new("aé𝄞b");
        assert_eq!(offsets.to_utf16(0), 0);
        assert_eq!(offsets.to_utf16(1), 1);
        assert_eq!(offsets.to_utf16(3), 2);
        assert_eq!(offsets.to_utf16(7), 4);
        assert_eq!(offsets.to_utf16(8), 5);
    }

    #[test]
    fn a_first_line_edge_does_not_query_the_rest_of_a_long_layout() {
        let fonts = FontContext::new(FontMgr::new());
        for count in [1_000, 5_000, 10_000] {
            let text = "x\r\n".repeat(count);
            let style = TextStyle::new();
            let mut paragraph_style = ParagraphStyle::new();
            paragraph_style.set_text_style(&style);
            let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
            builder.add_text(&text);
            let mut paragraph = builder.build();
            paragraph.layout(200.0);
            let started = std::time::Instant::now();
            let first = paragraph.visible_line_right(0).unwrap();
            assert_eq!(paragraph.visible_line_right(0), Some(first));
            assert_eq!(paragraph.layout_ref().unwrap().visible_line_rights.len(), 1);
            eprintln!("first edge in {count} lines: {:?}", started.elapsed());
            let layout = paragraph.layout_ref().unwrap();
            assert_eq!(
                layout.line_at(((count - 1) * 3) as u32).unwrap().start,
                ((count - 1) * 3) as u32
            );
        }
    }
}
