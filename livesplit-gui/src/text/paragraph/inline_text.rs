//! Adapts the text passed to a native shaper when CSS and the shaper give a
//! Unicode separator different meanings. Selection, IME and accessibility
//! always use the source's UTF-16 indices. Synthetic controls never escape.
use crate::{
    graphics::{
        Point,
        text::{
            self, FontCollection, LineMetrics, ParagraphStyle, PlaceholderStyle,
            PositionWithAffinity, RectHeightStyle, RectWidthStyle, TextAlign, TextBox,
            TextDirection,
        },
    },
    text::paragraph::chromium,
};
use std::ops::{Deref, DerefMut, Range};
use unicode_bidi::Level;

pub(crate) fn needs_projection(text: &str) -> bool {
    !cfg!(native_text) && text.contains(['\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'])
}

// These characters end a Unicode bidi paragraph without starting a new
// physical line in Blink. Separate paragraphs can share a native layout.
const INLINE_PARAGRAPH_BREAKS: &[char] = &['\u{85}', '\u{2029}'];

fn needs_resolved_levels(source: &str) -> bool {
    source.contains(INLINE_PARAGRAPH_BREAKS) || source.contains(['\u{b}', '\u{c}'])
}

/// Per-source-unit geometry of one exceptional paragraph. The common path
/// sends the original string straight to the native renderer.
struct Unit {
    // Includes controls preceding this character when feeding styled spans.
    byte: usize,
    ink: Range<usize>,
}

struct Projection {
    text: String,
    map: OffsetMap,
}

struct OffsetMap {
    units: Vec<Unit>,
    paragraphs: bool,
}

impl Projection {
    fn new(source: &str, base: Option<TextDirection>, resolve: bool) -> Self {
        // U+2028 shapes as a space in Blink and has the same WS bidi class.
        // U+2029 also paints as a space, but *ends a bidi paragraph*. Separate
        // Unicode paragraphs can have different embedding levels on the same
        // physical line. Pass the original resolved levels to the native
        // shaper with directional overrides only when that distinction exists.
        let levels = resolve.then(|| {
            chromium::resolved_levels(
                source,
                base.map(|d| {
                    if d == TextDirection::RTL {
                        Level::rtl()
                    } else {
                        Level::ltr()
                    }
                }),
                0..source.len(),
            )
        });
        let mut text = String::new();
        let mut units = Vec::new();
        let mut depth = 0u8;
        let mut native = 0;
        let max_explicit = Level::max_explicit_depth();
        for (byte, ch) in source.char_indices() {
            let start = text.len();
            if let Some(levels) = &levels {
                let target = levels[byte].number();
                // Implicit levels can reach 126. The deepest explicit level
                // accepted by UAX #9 is 125; that last implicit increment
                // is supplied by the embedded LTR text itself.
                let explicit = target.min(max_explicit);
                if byte == 0 || depth != target {
                    // Enter the deepest level with an embedding for implicit
                    // level 126 and an override for level 125. Switching
                    // between them replaces the last opener.
                    let common = if depth >= max_explicit && target >= max_explicit {
                        max_explicit - 1
                    } else {
                        depth.min(explicit)
                    };
                    for _ in common..depth.min(max_explicit) {
                        text.push('\u{202c}');
                        native += 1;
                    }
                    for next in common + 1..=explicit {
                        text.push(if next == max_explicit && target > explicit {
                            '\u{202b}'
                        } else if next % 2 == 1 {
                            '\u{202e}'
                        } else {
                            '\u{202d}'
                        });
                        native += 1;
                    }
                    // Neutrals in a level-zero run need a strong L before
                    // them when their neighbor is an RTL override.
                    if explicit == 0 {
                        text.push('\u{200e}');
                        native += 1;
                    }
                    depth = target;
                }
            }
            let glyph = match ch {
                '\u{2028}' | '\u{2029}' => ' ',
                // Blink ignores form feed when shaping. Vertical tab and
                // NEL have a control / missing glyph respectively. Give
                // the native shaper the corresponding inline glyph, while
                // resolving bidi on the original character above.
                '\u{c}' => '\u{2060}',
                '\u{b}' => '\u{1a}',
                '\u{85}' => '\u{ffff}',
                // Source formatting already contributed to the resolved levels.
                '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' if levels.is_some() => '\u{2060}',
                _ => ch,
            };
            text.push(glyph);
            for _ in 0..ch.len_utf16() {
                units.push(Unit {
                    byte: start,
                    ink: native..native + 1,
                });
                native += 1;
            }
        }
        let end = text.len();
        for _ in 0..depth.min(max_explicit) {
            text.push('\u{202c}');
        }
        units.push(Unit {
            byte: end,
            ink: native..native,
        });
        Self {
            text,
            map: OffsetMap {
                units,
                paragraphs: source.contains(INLINE_PARAGRAPH_BREAKS),
            },
        }
    }

    fn take<'a>(&'a self, unit: &mut usize, count: usize) -> &'a str {
        if count == 0 {
            return "";
        }
        let start = self.map.units[*unit].byte;
        *unit += count;
        let end = if *unit + 1 == self.map.units.len() {
            self.text.len()
        } else {
            self.map.units[*unit].byte
        };
        &self.text[start..end]
    }
}

impl OffsetMap {
    fn source(&self, native: usize) -> usize {
        self.units[..self.units.len() - 1].partition_point(|u| u.ink.end <= native)
    }

    fn ink(&self, range: Range<usize>) -> Range<usize> {
        let last = self.units.len() - 1;
        let start = self.units[range.start.min(last)].ink.start;
        if range.is_empty() {
            return start..start;
        }
        start
            ..self.units[range.end.min(last).saturating_sub(1)]
                .ink
                .end
                .max(start)
    }
}

pub(crate) struct Builder {
    inner: text::ParagraphBuilder,
    projection: Option<Box<Projection>>,
    unit: usize,
}

impl Builder {
    pub(crate) fn new(style: &ParagraphStyle, fonts: FontCollection) -> Self {
        Self {
            inner: text::ParagraphBuilder::new(style, fonts),
            projection: None,
            unit: 0,
        }
    }

    pub(crate) fn for_source(
        style: &ParagraphStyle,
        fonts: FontCollection,
        source: &str,
        base: Option<TextDirection>,
        direction: TextDirection,
        align: TextAlign,
    ) -> Self {
        if !needs_projection(source) {
            return Self::new(style, fonts);
        }
        let mut style = style.clone();
        let resolve = needs_resolved_levels(source);
        if resolve {
            style.set_text_direction(TextDirection::LTR);
            style.set_text_align(match (align, direction) {
                (TextAlign::Start, TextDirection::RTL) | (TextAlign::End, TextDirection::LTR) => {
                    TextAlign::Right
                }
                (TextAlign::Start, TextDirection::LTR) | (TextAlign::End, TextDirection::RTL) => {
                    TextAlign::Left
                }
                _ => align,
            });
        }
        Self {
            inner: text::ParagraphBuilder::new(&style, fonts),
            projection: Some(Box::new(Projection::new(source, base, resolve))),
            unit: 0,
        }
    }

    pub(crate) fn add_text(&mut self, value: &str) {
        if let Some(p) = &self.projection {
            self.inner
                .add_text(p.take(&mut self.unit, value.encode_utf16().count()));
        } else {
            self.inner.add_text(value);
        }
    }

    pub(crate) fn add_placeholder(&mut self, value: &PlaceholderStyle) {
        if let Some(p) = &self.projection {
            let (before, after) = p
                .take(&mut self.unit, 1)
                .split_once('\u{fffc}')
                .expect("each inline object occupies a source object-replacement character");
            self.inner.add_text(before);
            self.inner.add_placeholder(value);
            self.inner.add_text(after);
        } else {
            self.inner.add_placeholder(value);
        }
    }

    pub(crate) fn build(&mut self) -> Shaped {
        Shaped {
            inner: self.inner.build(),
            projection: self.projection.take().map(|p| Box::new(p.map)),
        }
    }
}

impl Deref for Builder {
    type Target = text::ParagraphBuilder;
    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}
impl DerefMut for Builder {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

pub(crate) struct Shaped {
    inner: text::Paragraph,
    projection: Option<Box<OffsetMap>>,
}

impl From<text::Paragraph> for Shaped {
    fn from(inner: text::Paragraph) -> Self {
        Self {
            inner,
            projection: None,
        }
    }
}
impl Deref for Shaped {
    type Target = text::Paragraph;
    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}
impl DerefMut for Shaped {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

impl Shaped {
    pub(crate) fn has_inline_paragraphs(&self) -> bool {
        self.projection.as_ref().is_some_and(|p| p.paragraphs)
    }

    pub(crate) fn get_glyph_position_at_coordinate(
        &self,
        point: impl Into<Point>,
    ) -> PositionWithAffinity {
        let mut hit = self.inner.get_glyph_position_at_coordinate(point);
        if let Some(p) = &self.projection {
            hit.position = p.source(hit.position.max(0) as usize) as i32;
        }
        hit
    }

    pub(crate) fn get_rects_for_range(
        &self,
        range: Range<usize>,
        height: RectHeightStyle,
        width: RectWidthStyle,
    ) -> Vec<TextBox> {
        let range = match &self.projection {
            Some(p) => p.ink(range),
            None => range,
        };
        self.inner.get_rects_for_range(range, height, width)
    }

    pub(crate) fn get_line_metrics_at(&self, line: usize) -> Option<LineMetrics> {
        let mut m = self.inner.get_line_metrics_at(line)?;
        if let Some(p) = &self.projection {
            m.start_index = p.source(m.start_index);
            m.end_index = p.source(m.end_index);
            m.end_excluding_whitespaces = p.source(m.end_excluding_whitespaces);
            m.end_including_newline = p.source(m.end_including_newline);
        }
        Some(m)
    }

    pub(crate) fn get_line_metrics(&self) -> Vec<LineMetrics> {
        if self.projection.is_none() {
            return self.inner.get_line_metrics();
        }
        (0..self.line_number())
            .filter_map(|line| self.get_line_metrics_at(line))
            .collect()
    }
}
