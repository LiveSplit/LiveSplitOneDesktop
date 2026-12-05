//! Accessible character positions, word stops and formatting from a shaped paragraph.
//! The caller owns text and layout. Measurement uses paragraph-local coordinates so
//! moving or clipping a view can reuse shaping, including visual lines and bidi runs.
use crate::{
    accessibility::geometry::rect_to_accesskit,
    graphics::{
        Color, Point, Rect,
        text::{RectHeightStyle, RectWidthStyle, TextDirection as Direction},
    },
    text::{boundaries::graphemes, paragraph::Paragraph, words::Words},
};
use accesskit::{Node, Role, TextDirection};
use std::ops::Range;

/// UTF-8 lengths of the individual characters exposed in an AccessKit text run.
pub(crate) fn text_run_lengths(text: &str) -> impl Iterator<Item = u8> + '_ {
    graphemes(text).flat_map(|grapheme| {
        // AccessKit stores a unit length in one byte. An unusually long combining
        // sequence must fall back to scalar boundaries instead of truncating its
        // length or making arbitrary web text panic during accessibility export.
        let whole = u8::try_from(grapheme.len()).ok();
        let split = if whole.is_none() { grapheme } else { "" };
        whole
            .into_iter()
            .chain(split.chars().map(|character| character.len_utf8() as u8))
    })
}

pub(crate) fn color(c: Color) -> accesskit::Color {
    accesskit::Color {
        red: c.r(),
        green: c.g(),
        blue: c.b(),
        alpha: c.a(),
    }
}

/// AccessKit describes physical alignment. Start alignment belongs to the
/// paragraph, even for an opposite-direction word within that paragraph.
pub(crate) fn start_alignment(direction: Direction) -> accesskit::TextAlign {
    match direction {
        Direction::LTR => accesskit::TextAlign::Left,
        Direction::RTL => accesskit::TextAlign::Right,
    }
}

/// AccessKit uses logical pixels. Each platform adapter converts to its native
/// unit. Keep the requested family when the renderer has no resolved face.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Font {
    pub(crate) families: &'static [&'static str],
    pub(crate) size: f32,
    pub(crate) foreground: Color,
    pub(crate) bold: bool,
    pub(crate) italic: bool,
}

impl Font {
    pub(crate) fn apply(self, node: &mut Node) {
        if let Some(family) = self.families.first() {
            node.set_font_family(*family);
        }
        node.set_font_size(self.size);
        node.set_font_weight(if self.bold { 700.0 } else { 400.0 });
        if self.italic {
            node.set_italic();
        }
        node.set_foreground_color(color(self.foreground));
    }
}

/// Clip range geometry in the same coordinate system as the painted widget.
/// Positions are measured from the run's leading edge, including for RTL.
/// Keep offscreen characters addressable with zero width at the clipped edge.
pub(crate) fn clip_run(node: &mut Node, clip: accesskit::Rect) {
    let Some(bounds) = node.bounds() else { return };
    let visible = bounds.intersect(clip);
    if visible == bounds {
        return;
    }
    let rtl = node.text_direction() == Some(TextDirection::RightToLeft);
    let offset = if rtl {
        bounds.x1 - visible.x1
    } else {
        visible.x0 - bounds.x0
    } as f32;
    let width = visible.width().max(0.0) as f32;
    let positions = node.character_positions().unwrap_or_default();
    let widths = node.character_widths().unwrap_or_default();
    let (starts, widths): (Vec<_>, Vec<_>) = positions
        .iter()
        .zip(widths)
        .map(|(&x, &w)| {
            let start = (x - offset).clamp(0.0, width);
            (start, (x + w - offset).clamp(0.0, width) - start)
        })
        .unzip();
    node.set_character_positions(starts);
    node.set_character_widths(widths);
    node.set_bounds(visible);
}

pub(crate) struct Run {
    pub(crate) node: Node,
    pub(crate) bytes: Range<usize>,
    pub(crate) line: usize,
}

impl Run {
    /// Keep shaping in paragraph coordinates. Scrolling moves the published
    /// boxes without repeating the native hit test for each grapheme.
    pub(crate) fn bounds_at(&self, origin: Point) -> Rect {
        let bounds = self.node.bounds().unwrap_or_default();
        Rect::from_xywh(
            bounds.x0 as f32 + origin.x,
            bounds.y0 as f32 + origin.y,
            bounds.width() as f32,
            bounds.height() as f32,
        )
    }

    pub(crate) fn placed(&self, origin: Point) -> Node {
        let mut node = self.node.clone();
        node.set_bounds(rect_to_accesskit(self.bounds_at(origin)));
        node
    }
}

/// A plain caption has one font but may wrap or change direction. Keep the
/// full paragraph in the cache so a viewport can reveal an offscreen line.
pub(crate) fn caption_runs(text: &str, paragraph: &Paragraph) -> Vec<Run> {
    let measured = measure(text, [text], Some(paragraph));
    let bounds = Rect::from_wh(
        paragraph.max_width().max(paragraph.longest_line()),
        paragraph.height(),
    );
    runs(text, &measured, Some((Point::default(), bounds)))
}

#[derive(Clone, Copy)]
pub(crate) struct Glyph {
    pub(crate) byte: usize,
    len: u8,
    word_start: bool,
    pub(crate) line: usize,
    direction: Direction,
    visible: Option<Rect>,
}

/// Inkless characters still have a caret position. Rectangle union for paint
/// discards empty areas, so preserve the horizontal extent of zero-width boxes.
fn enclose(a: Rect, b: Rect) -> Rect {
    Rect::from_ltrb(
        a.left.min(b.left),
        a.top.min(b.top),
        a.right.max(b.right),
        a.bottom.max(b.bottom),
    )
}

fn placed_glyph(local: Rect, (origin, clip): (Point, Rect)) -> Option<Rect> {
    let rect = local.with_offset(origin);
    let bounds = Rect::from_ltrb(
        rect.left.max(clip.left),
        rect.top.max(clip.top),
        rect.right.min(clip.right),
        rect.bottom.min(clip.bottom),
    );
    (bounds.height() > 0.0
        && (bounds.width() > 0.0 || (rect.width() == 0.0 && bounds.width() == 0.0)))
        .then_some(bounds)
}

pub(crate) fn measure<'a>(
    text: &str,
    spans: impl IntoIterator<Item = &'a str>,
    paragraph: Option<&Paragraph>,
) -> Vec<Glyph> {
    let words = Words::new(text);
    let mut starts = words.starts().peekable();
    let mut byte = 0;
    let mut utf16 = 0;
    let mut line = 0;
    let mut glyphs: Vec<Glyph> = Vec::new();
    let lines = paragraph.map(|p| p.get_line_metrics());
    for len in spans.into_iter().flat_map(text_run_lengths) {
        let character = &text[byte..byte + usize::from(len)];
        let end = utf16 + character.encode_utf16().count();
        let mut direction = Direction::LTR;
        let mut visible = None;
        if let Some(paragraph) = paragraph {
            while lines.as_ref().is_some_and(|metrics| {
                line + 1 < metrics.len() && metrics[line].end_including_newline <= utf16
            }) {
                line += 1;
            }
            for part in paragraph.get_rects_for_range(
                utf16..end,
                RectHeightStyle::Max,
                RectWidthStyle::Tight,
            ) {
                if part.rect.height() > 0.0 {
                    direction = part.direct;
                    visible = Some(visible.map_or(part.rect, |bounds| enclose(bounds, part.rect)));
                }
            }
            // Newlines and format controls may have no native glyph box. Use
            // the logical predecessor on this line or the line's own leading
            // edge. In particular consecutive breaks live on different lines.
            if (visible.is_none() || character.ends_with('\n'))
                && let Some(metrics) = lines.as_ref().and_then(|l| l.get(line))
            {
                let x = glyphs
                    .last()
                    .filter(|g| g.line == line)
                    .and_then(|g| {
                        let bounds = g.visible?;
                        direction = g.direction;
                        Some(match direction {
                            Direction::LTR => bounds.right,
                            Direction::RTL => bounds.left,
                        })
                    })
                    .unwrap_or(metrics.left as f32);
                visible = Some(Rect::from_xywh(
                    x,
                    (metrics.baseline - metrics.ascent) as f32,
                    0.0,
                    metrics.height as f32,
                ));
            }
        }
        while starts.next_if(|&start| start < byte).is_some() {}
        let word_start = starts.next_if_eq(&byte).is_some();
        let glyph = Glyph {
            byte,
            len,
            word_start,
            line,
            direction,
            visible,
        };
        glyphs.push(glyph);
        if paragraph.is_none() && character.ends_with('\n') {
            line += 1;
        }
        utf16 = end;
        byte += usize::from(len);
    }
    // A terminal break opens an empty visual line with a real caret box,
    // but no additional character in the document.
    if text.is_empty() || text.ends_with('\n') {
        let line = if text.is_empty() {
            0
        } else {
            glyphs.last().map_or(0, |g| g.line + 1)
        };
        let visible = lines
            .as_ref()
            .and_then(|metrics| metrics.get(line))
            .map(|m| {
                Rect::from_xywh(
                    m.left as f32,
                    (m.baseline - m.ascent) as f32,
                    0.0,
                    m.height as f32,
                )
            });
        glyphs.push(Glyph {
            byte: text.len(),
            len: 0,
            word_start: false,
            line,
            direction: Direction::LTR,
            visible,
        });
    }
    glyphs
}

/// Password geometry uses uniformly spaced advances within each AccessKit
/// run. Single-line editors can also align the entire run to their painted
/// caret's vertical extent, in window coordinates.
pub(crate) struct PasswordMetrics {
    pub(crate) line: Option<(f32, f32)>,
}

pub(crate) fn runs(text: &str, measured: &[Glyph], geometry: Option<(Point, Rect)>) -> Vec<Run> {
    placed_runs(text, measured, geometry, None)
}

pub(crate) fn placed_runs(
    text: &str,
    measured: &[Glyph],
    geometry: Option<(Point, Rect)>,
    password: Option<PasswordMetrics>,
) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut glyphs = Vec::new();
    let (measured, empty) = match measured.split_last() {
        Some((last, rest)) if last.len == 0 => (rest, Some(last)),
        _ => (measured, None),
    };
    let mut previous_partial = false;
    for &local in measured {
        let visible = local.visible.and_then(|mut rect| {
            let (origin, clip) = geometry?;
            if let Some((top, bottom)) = password.as_ref().and_then(|metrics| metrics.line) {
                rect.top = top - origin.y;
                rect.bottom = bottom - origin.y;
            }
            placed_glyph(rect, (origin, clip))
        });
        // The consumer repeats the first password advance for a run. A partially
        // clipped circle must not change its full-width neighbors' advances.
        let partial = password.is_some()
            && visible.is_some()
            && local
                .visible
                .zip(geometry)
                .is_some_and(|(rect, (origin, clip))| {
                    rect.left + origin.x < clip.left || rect.right + origin.x > clip.right
                });
        let glyph = Glyph { visible, ..local };
        // Word indices are u8 in AccessKit. Splitting also at a visibility or
        // direction edge keeps one run's coordinates monotonic in its own axis.
        if !glyphs.is_empty() && (previous_partial || partial)
            || glyphs.len() == usize::from(u8::MAX)
            || glyphs.last().is_some_and(|last: &Glyph| {
                last.line != glyph.line
                    || last.direction != glyph.direction
                    || last.visible.is_some() != visible.is_some()
            })
        {
            runs.push(finish_run(text, &glyphs));
            glyphs.clear();
        }
        glyphs.push(glyph);
        previous_partial = partial;
    }
    if !glyphs.is_empty() || empty.is_none() {
        runs.push(finish_run(text, &glyphs));
    }
    if let Some(last) = empty {
        let mut run = finish_run("", &[]);
        run.bytes = last.byte..last.byte;
        run.line = last.line;
        if let Some(bounds) = last.visible.and_then(|rect| placed_glyph(rect, geometry?)) {
            run.node.set_bounds(rect_to_accesskit(bounds));
        }
        runs.push(run);
    }
    runs
}

fn finish_run(text: &str, glyphs: &[Glyph]) -> Run {
    let start = glyphs.first().map_or(0, |g| g.byte);
    let end = glyphs.last().map_or(start, |g| g.byte + usize::from(g.len));
    let mut node = Node::new(Role::TextRun);
    node.set_value(&text[start..end]);
    node.set_character_lengths(glyphs.iter().map(|g| g.len).collect::<Vec<_>>());
    node.set_word_starts(
        glyphs
            .iter()
            .enumerate()
            .filter(|(_, g)| g.word_start)
            .map(|(i, _)| i as u8)
            .collect::<Vec<_>>(),
    );
    if let Some(first) = glyphs.first().filter(|g| g.visible.is_some()) {
        let bounds = glyphs
            .iter()
            .filter_map(|g| g.visible)
            .reduce(enclose)
            .expect("the first glyph has a visible line box");
        node.set_bounds(rect_to_accesskit(bounds));
        node.set_text_direction(match first.direction {
            Direction::LTR => TextDirection::LeftToRight,
            Direction::RTL => TextDirection::RightToLeft,
        });
        let boxes = || glyphs.iter().filter_map(|g| g.visible);
        node.set_character_positions(
            boxes()
                .map(|rect| match first.direction {
                    Direction::LTR => rect.left - bounds.left,
                    Direction::RTL => bounds.right - rect.right,
                })
                .collect::<Vec<_>>(),
        );
        node.set_character_widths(boxes().map(|rect| rect.width()).collect::<Vec<_>>());
    }
    if node.bounds().is_none() {
        // A text range crossing an offscreen run still has geometry on its
        // visible lines. Give clipped runs empty metrics so the consumer can
        // finish the range without mistaking missing layout for missing text.
        node.set_bounds(rect_to_accesskit(Rect::new_empty()));
        node.set_text_direction(TextDirection::LeftToRight);
        node.set_character_positions(vec![0.0; glyphs.len()]);
        node.set_character_widths(vec![0.0; glyphs.len()]);
    }
    Run {
        node,
        bytes: start..end,
        line: glyphs.first().map_or(0, |g| g.line),
    }
}
