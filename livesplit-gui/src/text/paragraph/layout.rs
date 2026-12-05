//! A block of styled text with independently directed paragraphs. Native layouts
//! each take one base direction. Split only where separate paragraphs require
//! different directions, preserving the original byte and UTF-16 coordinates.

use crate::{
    graphics::{
        Canvas, Point, Rect,
        text::{
            self as native, FontCollection, LineMetrics, ParagraphStyle, PlaceholderStyle,
            PositionWithAffinity, RectHeightStyle, RectWidthStyle, TextAlign, TextBox,
            TextDirection, TextStyle,
        },
    },
    text::paragraph::{
        horizontal::paragraph_direction,
        inline_text::{self, Builder, Shaped},
        pointer::Boundaries,
    },
};
use std::ops::Range;

/// Hard line separators recognized by the text backends. CRLF opens a single
/// line, and a final separator opens an empty last paragraph.
pub(crate) const NATIVE_BREAKS: &[char] = &[
    '\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}',
];

pub(crate) const HARD_BREAKS: &[char] = if cfg!(native_text) {
    // Field geometry must agree with the line breaks in the native editor.
    NATIVE_BREAKS
} else {
    &['\n', '\r']
};

struct HardParagraphs<'a> {
    text: &'a str,
    start: usize,
    finished: bool,
}

impl Iterator for HardParagraphs<'_> {
    type Item = Range<usize>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.finished {
            return None;
        }
        let start = self.start;
        if let Some((index, separator)) = self.text[start..].match_indices(HARD_BREAKS).next() {
            let end = start + index;
            self.start = end + separator.len();
            if separator == "\r" && self.text[self.start..].starts_with('\n') {
                self.start += 1;
            }
            Some(start..end)
        } else {
            self.finished = true;
            Some(start..self.text.len())
        }
    }
}

/// The source range for one native layout, excluding the break separating it
/// from the next layout. Byte offsets feed styled runs, UTF-16 feeds geometry.
struct Section<T> {
    bytes: Range<usize>,
    units: Range<usize>,
    direction: TextDirection,
    value: T,
    line: usize,
    top: f32,
}

impl<T> Section<T> {
    fn map<U>(&self, value: U) -> Section<U> {
        Section {
            bytes: self.bytes.clone(),
            units: self.units.clone(),
            direction: self.direction,
            value,
            line: self.line,
            top: self.top,
        }
    }
}

enum Parts<T> {
    One(T),
    Many(Box<[Section<T>]>),
}

/// Styled runs for a native layout or an explicitly multi-paragraph block.
/// Use the ordinary constructor for labels and paragraphs with line limits.
pub(crate) struct ParagraphBuilder {
    parts: Parts<Builder>,
    automatic: bool,
    // Allocated only for stacks spanning independently directed paragraphs.
    direction: TextDirection,
    styles: Vec<TextStyle>,
    section: usize,
    offset: usize,
}

impl ParagraphBuilder {
    pub(crate) fn needs_projection(text: &str) -> bool {
        inline_text::needs_projection(text)
    }

    #[cfg(test)]
    pub fn new(style: &ParagraphStyle, fonts: impl Into<FontCollection>) -> Self {
        Self::uniform(style, fonts.into(), TextDirection::LTR)
    }

    pub(crate) fn uniform(
        style: &ParagraphStyle,
        fonts: FontCollection,
        direction: TextDirection,
    ) -> Self {
        Self {
            direction,
            parts: Parts::One(Builder::new(style, fonts)),
            automatic: false,
            styles: Vec::new(),
            section: 0,
            offset: 0,
        }
    }

    /// The caller will add exactly `text`, including U+FFFC at each inline
    /// object. Group consecutive paragraphs that share a base direction so
    /// ordinary multiline text still needs only one native layout.
    pub(crate) fn directed(
        style: &ParagraphStyle,
        fonts: FontCollection,
        text: &str,
        requested: Option<TextDirection>,
        align: TextAlign,
    ) -> Self {
        let mut lines = HardParagraphs {
            text,
            start: 0,
            finished: false,
        };
        let first_range = lines.next().expect("even empty text has one paragraph");
        let mut previous_end = first_range.end;
        let direction = |value: &str| requested.unwrap_or_else(|| paragraph_direction(value));
        let first = direction(&text[first_range.clone()]);
        let mut projected = inline_text::needs_projection(&text[first_range]);
        let style_for = |base| {
            let mut copy = style.clone();
            copy.set_text_direction(base);
            copy
        };
        let mut sections = Vec::new();
        let mut base = first;
        let mut start = 0;
        let mut first_unit = 0;
        let mut section = |start: usize, end: usize, first_unit: usize, base| {
            let units = first_unit..first_unit + text[start..end].encode_utf16().count();
            let last = units.end;
            sections.push(Section {
                bytes: start..end,
                units,
                direction: base,
                value: Builder::for_source(
                    &style_for(base),
                    fonts.clone(),
                    &text[start..end],
                    requested,
                    base,
                    align,
                ),
                line: 0,
                top: 0.0,
            });
            last
        };
        for line in lines {
            let next = direction(&text[line.clone()]);
            let next_projected = inline_text::needs_projection(&text[line.clone()]);
            if base != next || projected || next_projected {
                first_unit = section(start, previous_end, first_unit, base)
                    + text[previous_end..line.start].encode_utf16().count();
                start = line.start;
                base = next;
            }
            projected = next_projected;
            previous_end = line.end;
        }
        if start == 0 {
            return Self {
                parts: Parts::One(Builder::for_source(
                    &style_for(first),
                    fonts,
                    text,
                    requested,
                    first,
                    align,
                )),
                direction: first,
                automatic: requested.is_none(),
                styles: Vec::new(),
                section: 0,
                offset: 0,
            };
        }
        section(start, text.len(), first_unit, base);
        Self {
            direction: first,
            parts: Parts::Many(sections.into_boxed_slice()),
            automatic: requested.is_none(),
            styles: Vec::new(),
            section: 0,
            offset: 0,
        }
    }

    fn current(&mut self) -> &mut Builder {
        match &mut self.parts {
            Parts::One(builder) => builder,
            Parts::Many(parts) => &mut parts[self.section].value,
        }
    }

    pub fn push_style(&mut self, style: &TextStyle) -> &mut Self {
        if matches!(self.parts, Parts::Many(_)) {
            self.styles.push(style.clone());
        }
        self.current().push_style(style);
        self
    }

    pub fn pop(&mut self) -> &mut Self {
        self.styles.pop();
        self.current().pop();
        self
    }

    /// Start a new native paragraph with the styles that still apply after
    /// the hard break; a style or inline link can span that break.
    fn advance(&mut self) {
        let Parts::Many(parts) = &mut self.parts else {
            return;
        };
        while self.section + 1 < parts.len() && self.offset >= parts[self.section + 1].bytes.start {
            self.section += 1;
            for style in &self.styles {
                parts[self.section].value.push_style(style);
            }
        }
    }

    pub fn add_text(&mut self, text: impl AsRef<str>) -> &mut Self {
        let mut text = text.as_ref();
        if let Parts::One(builder) = &mut self.parts {
            builder.add_text(text);
            return self;
        }
        while !text.is_empty() {
            self.advance();
            let Parts::Many(parts) = &mut self.parts else {
                unreachable!()
            };
            let part = &mut parts[self.section];
            let length = if self.offset < part.bytes.end {
                let length = text.len().min(part.bytes.end - self.offset);
                part.value.add_text(&text[..length]);
                length
            } else {
                // The separator is represented by the section boundary. Its
                // original length remains part of all public source offsets.
                let next = parts
                    .get(self.section + 1)
                    .expect("directed builder receives exactly its source text");
                text.len().min(next.bytes.start - self.offset)
            };
            self.offset += length;
            text = &text[length..];
        }
        self.advance();
        self
    }

    pub fn add_placeholder(&mut self, placeholder: &PlaceholderStyle) -> &mut Self {
        self.current().add_placeholder(placeholder);
        self.offset += '\u{fffc}'.len_utf8();
        self.advance();
        self
    }

    pub fn build(&mut self) -> Paragraph {
        Paragraph {
            parts: match &mut self.parts {
                Parts::One(builder) => Parts::One(builder.build()),
                Parts::Many(parts) => Parts::Many(
                    parts
                        .iter_mut()
                        .map(|section| {
                            let paragraph = section.value.build();
                            section.map(paragraph)
                        })
                        .collect(),
                ),
            },
            direction: self.direction,
            automatic: self.automatic,
            boundaries: Boundaries::default(),
        }
    }
}

/// Shaped text in a single coordinate space, including across paragraphs of
/// different writing directions. Use UTF-16 for hits, ranges and line metrics.
pub(crate) struct Paragraph {
    parts: Parts<Shaped>,
    automatic: bool,
    direction: TextDirection,
    boundaries: Boundaries,
}

impl From<native::Paragraph> for Paragraph {
    fn from(value: native::Paragraph) -> Self {
        Self {
            parts: Parts::One(value.into()),
            automatic: false,
            direction: TextDirection::LTR,
            boundaries: Boundaries::default(),
        }
    }
}

impl Paragraph {
    /// Caret placement and pointer hit testing resolve the same shaped line.
    pub(crate) fn boundaries(&self) -> Option<&Boundaries> {
        // AppKit hit-tests its own glyphs. The portable controls use Blink's
        // rule for choosing a caret at a shared bidi boundary.
        (!cfg!(native_text)).then_some(&self.boundaries)
    }

    /// Masked fields shape identical glyphs in source order. The source
    /// supplies UTF-16 indices, but its bidi runs have no visible edges.
    pub(crate) fn use_glyph_order(&mut self) {
        self.boundaries.use_glyph_order();
    }

    pub(crate) fn automatic(&self) -> bool {
        self.automatic
    }

    pub(crate) fn has_inline_paragraphs(&self, line: usize) -> bool {
        self.automatic
            && match &self.parts {
                Parts::One(p) => p.has_inline_paragraphs(),
                Parts::Many(parts) => parts
                    [parts.partition_point(|p| p.line <= line).saturating_sub(1)]
                .value
                .has_inline_paragraphs(),
            }
    }

    fn first(&self) -> &Shaped {
        match &self.parts {
            Parts::One(p) => p,
            Parts::Many(parts) => &parts[0].value,
        }
    }

    fn first_mut(&mut self) -> &mut Shaped {
        match &mut self.parts {
            Parts::One(p) => p,
            Parts::Many(parts) => &mut parts[0].value,
        }
    }

    pub fn layout(&mut self, width: f32) {
        self.boundaries.reflow();
        match &mut self.parts {
            Parts::One(p) => p.layout(width),
            Parts::Many(parts) => {
                let (mut top, mut line) = (0.0, 0);
                for part in parts {
                    part.top = top;
                    part.line = line;
                    part.value.layout(width);
                    top += part.value.height();
                    line += part.value.line_number();
                }
            }
        }
    }

    pub fn paint(&self, canvas: &Canvas, origin: impl Into<Point>) {
        let origin = origin.into();
        match &self.parts {
            Parts::One(p) => p.paint(canvas, origin),
            Parts::Many(parts) => {
                for part in parts {
                    part.value.paint(canvas, (origin.x, origin.y + part.top));
                }
            }
        }
    }

    pub fn max_width(&self) -> f32 {
        self.first().max_width()
    }

    pub fn height(&self) -> f32 {
        match &self.parts {
            Parts::One(p) => p.height(),
            Parts::Many(parts) => parts.last().map_or(0.0, |p| p.top + p.value.height()),
        }
    }

    pub fn longest_line(&self) -> f32 {
        match &self.parts {
            Parts::One(p) => p.longest_line(),
            Parts::Many(parts) => parts
                .iter()
                .map(|p| p.value.longest_line())
                .fold(0.0, f32::max),
        }
    }

    pub fn alphabetic_baseline(&self) -> f32 {
        self.first().alphabetic_baseline()
    }

    pub fn line_number(&self) -> usize {
        match &self.parts {
            Parts::One(p) => p.line_number(),
            Parts::Many(parts) => parts.last().map_or(0, |p| p.line + p.value.line_number()),
        }
    }

    /// The direction used by the renderer for this line's two paragraph edges.
    pub(crate) fn direction_at_line(&self, line: usize) -> TextDirection {
        match &self.parts {
            Parts::One(_) => self.direction,
            Parts::Many(parts) => {
                parts[parts.partition_point(|p| p.line <= line).saturating_sub(1)].direction
            }
        }
    }

    pub fn visible_line_right(&self, line: usize) -> Option<f32> {
        match &self.parts {
            Parts::One(p) => p.visible_line_right(line),
            Parts::Many(parts) => {
                let p = &parts[parts.partition_point(|p| p.line <= line).saturating_sub(1)];
                p.value.visible_line_right(line - p.line)
            }
        }
    }

    pub fn get_line_metrics_at(&self, line: usize) -> Option<LineMetrics> {
        let Parts::Many(parts) = &self.parts else {
            return self.first().get_line_metrics_at(line);
        };
        let i = parts.partition_point(|p| p.line <= line).saturating_sub(1);
        let p = &parts[i];
        let mut m = p.value.get_line_metrics_at(line - p.line)?;
        m.start_index += p.units.start;
        m.end_index += p.units.start;
        m.end_excluding_whitespaces += p.units.start;
        m.end_including_newline += p.units.start;
        if let Some(next) = parts.get(i + 1)
            && line + 1 == next.line
        {
            m.end_including_newline = next.units.start;
        }
        m.baseline += f64::from(p.top);
        m.line_number = line;
        Some(m)
    }

    pub fn get_line_metrics(&self) -> Vec<LineMetrics> {
        match &self.parts {
            Parts::One(p) => p.get_line_metrics(),
            Parts::Many(_) => (0..self.line_number())
                .filter_map(|line| self.get_line_metrics_at(line))
                .collect(),
        }
    }

    pub fn get_glyph_position_at_coordinate(
        &self,
        point: impl Into<Point>,
    ) -> PositionWithAffinity {
        let point = point.into();
        let Parts::Many(parts) = &self.parts else {
            return self.first().get_glyph_position_at_coordinate(point);
        };
        let p = &parts[parts
            .partition_point(|p| p.top <= point.y)
            .saturating_sub(1)];
        let mut hit = p
            .value
            .get_glyph_position_at_coordinate((point.x, point.y - p.top));
        hit.position = hit
            .position
            .saturating_add(i32::try_from(p.units.start).unwrap_or(i32::MAX));
        hit
    }

    pub fn get_rects_for_range(
        &self,
        range: Range<usize>,
        height: RectHeightStyle,
        width: RectWidthStyle,
    ) -> Vec<TextBox> {
        let Parts::Many(parts) = &self.parts else {
            return self.first().get_rects_for_range(range, height, width);
        };
        let mut boxes = Vec::new();
        let first = parts.partition_point(|p| p.units.end < range.start);
        for p in &parts[first..] {
            if p.units.start >= range.end {
                break;
            }
            let start = range.start.saturating_sub(p.units.start);
            let end = range.end.min(p.units.end) - p.units.start;
            if start < end {
                boxes.extend(
                    p.value
                        .get_rects_for_range(start..end, height, width)
                        .into_iter()
                        .map(|mut b| {
                            b.rect = b.rect.with_offset((0.0, p.top));
                            b
                        }),
                );
            }
        }
        boxes
    }

    pub fn get_rects_for_placeholders(&self) -> Vec<TextBox> {
        let Parts::Many(parts) = &self.parts else {
            return self.first().get_rects_for_placeholders();
        };
        parts
            .iter()
            .flat_map(|p| {
                p.value
                    .get_rects_for_placeholders()
                    .into_iter()
                    .map(|mut b| {
                        b.rect = b.rect.with_offset((0.0, p.top));
                        b
                    })
            })
            .collect()
    }

    pub fn first_glyph_ink_bounds(&mut self) -> Option<Rect> {
        self.first_mut().first_glyph_ink_bounds()
    }
}
