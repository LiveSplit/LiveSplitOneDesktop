//! Blink's default Windows and Linux editing convention for a shaped visual line. The
//! renderer owns glyph geometry and wrapping. These rules select the logical
//! side of an embedding boundary; the system keyboard layout is irrelevant.
//!
//! The reference is Chromium 158, with BidiCaretAffinity and
//! BidiVisualOrderCaretMovement at their shipped defaults. Both hit testing
//! and resolving a stored caret use the same visual runs, but Blink deliberately
//! uses different rules for these two operations.
//! <https://chromium.googlesource.com/chromium/src/+/158.0.8127.88/third_party/blink/renderer/core/editing/bidi_adjustment.cc>

use crate::{
    graphics::text::{Affinity, TextDirection},
    text::paragraph::{CaretPosition, LineEdge},
};
use std::ops::Range;
use unicode_bidi::{BidiClass, BidiInfo, Level, ParagraphBidiInfo};

pub(crate) struct Run {
    pub(crate) bytes: Range<usize>,
    candidates: Range<usize>,
    pub(crate) level: Level,
}

/// Unicode Bidi_Control, used by Blink's OffsetMapping when a stored caret
/// touches zero-width formatting marks next to an inline fragment.
fn bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

pub(crate) struct Line {
    pub(crate) runs: Vec<Run>,
    base: Level,
}

/// A physical side of a run in screen order. Using one representation for
/// both directions keeps left/right traversal symmetric for nested numbers.
#[derive(Clone, Copy)]
pub(crate) struct Edge {
    pub(crate) run: usize,
    pub(crate) left: bool,
}

/// Blink asks ICU for levels for the whole inline formatting context, even
/// when a Unicode paragraph separator falls in the middle of one visual line.
pub(crate) fn resolved_levels(text: &str, base: Option<Level>, line: Range<usize>) -> Vec<Level> {
    let bidi = BidiInfo::new(text, base);
    let mut levels = if let [para] = &bidi.paragraphs[..] {
        bidi.reordered_levels(para, line)
    } else {
        bidi.levels.clone()
    };
    // UAX #9 leaves levels on X9-removed characters unspecified. ICU
    // associates them with the following run, unicode-bidi with the preceding
    // one. Blink's caret resolver observes both sides of those controls.
    for para in &bidi.paragraphs {
        let mut following = para.level;
        for i in para.range.clone().rev() {
            if matches!(
                bidi.original_classes[i],
                BidiClass::LRE
                    | BidiClass::RLE
                    | BidiClass::LRO
                    | BidiClass::RLO
                    | BidiClass::PDF
                    | BidiClass::BN
            ) {
                levels[i] = following;
            } else {
                following = levels[i];
            }
        }
    }
    levels
}

impl Line {
    pub(crate) fn new(
        text: &str,
        hard: Range<usize>,
        line: Range<usize>,
        direction: TextDirection,
        automatic: bool,
    ) -> Self {
        let base = if direction == TextDirection::RTL {
            Level::rtl()
        } else {
            Level::ltr()
        };
        if line.is_empty() {
            return Self {
                runs: Vec::new(),
                base,
            };
        }
        let local = line.start - hard.start..line.end - hard.start;
        let source = &text[hard.clone()];
        if !source.contains(|ch: char| {
            bidi_control(ch)
                || ch == '\u{c}'
                || ch == '\u{2029}'
                || ch == '\u{85}'
                || unicode_bidi::bidi_class(ch) == BidiClass::BN
        }) {
            // Ordinary mixed-script text needs only the existing UAX #9
            // visual runs. Avoid allocating the ICU compatibility tables on
            // each keyboard range collapse.
            let bidi = ParagraphBidiInfo::new(source, Some(base));
            let (levels, runs) = bidi.visual_runs(local);
            let runs = runs
                .into_iter()
                .map(|run| {
                    let bytes = hard.start + run.start..hard.start + run.end;
                    Run {
                        level: levels[run.start],
                        candidates: bytes.clone(),
                        bytes,
                    }
                })
                .collect();
            return Self { runs, base };
        }
        let levels = resolved_levels(
            &text[hard.clone()],
            (!automatic).then_some(base),
            local.clone(),
        );
        let mut logical = Vec::new();
        let mut start = local.start;
        for i in local.start + 1..local.end {
            if levels[i] != levels[start]
                || source.as_bytes()[i] == b'\x0c'
                || source.as_bytes()[i - 1] == b'\x0c'
            {
                logical.push(start..i);
                start = i;
            }
        }
        logical.push(start..local.end);
        let order = ParagraphBidiInfo::reorder_visual(
            &logical.iter().map(|r| levels[r.start]).collect::<Vec<_>>(),
        );
        // InlineItemsBuilder gives form feed its own control item and the
        // line breaker treats it as empty. Only its neighboring text
        // fragments can supply a stored selection endpoint.
        let runs = order
            .into_iter()
            .map(|index| &logical[index])
            .filter(|range| &source[(*range).clone()] != "\u{c}");
        let runs = runs
            .map(|r| {
                let bytes = hard.start + r.start..hard.start + r.end;
                let before = &text[line.start..bytes.start];
                let after = &text[bytes.end..line.end];
                let candidates = line.start + before.trim_end_matches(bidi_control).len()
                    ..line.end - after.trim_start_matches(bidi_control).len();
                Run {
                    level: levels[r.start],
                    bytes,
                    candidates,
                }
            })
            .collect();
        Self { runs, base }
    }

    pub(crate) fn position(&self, edge: Edge) -> CaretPosition {
        let run = &self.runs[edge.run];
        if edge.left != run.level.is_rtl() {
            CaretPosition::downstream(run.bytes.start)
        } else {
            CaretPosition {
                offset: run.bytes.end,
                affinity: Affinity::Upstream,
            }
        }
    }

    pub(crate) fn adjacent(&self, i: usize, left: bool) -> Option<usize> {
        if left {
            i.checked_sub(1)
        } else {
            (i + 1 < self.runs.len()).then_some(i + 1)
        }
    }

    /// InlineCursor chooses the outer visual fragment in the line's reading
    /// direction, then resolves that fragment's edge like a mouse hit.
    pub(crate) fn line_edge(&self, edge: LineEdge) -> Option<CaretPosition> {
        // A left-to-right line starts on the left, a right-to-left one on the
        // right.
        let left = match edge {
            LineEdge::Start => !self.base.is_rtl(),
            LineEdge::End => self.base.is_rtl(),
        };
        let last = self.runs.len().checked_sub(1)?;
        Some(self.position(self.hit(Edge {
            run: if left { 0 } else { last },
            left,
        })))
    }

    /// The last fragment before leaving an embedding. Blink distinguishes the
    /// entire embedding (including equal levels) from strictly deeper runs.
    pub(crate) fn last(&self, mut i: usize, left: bool, includes: impl Fn(Level) -> bool) -> usize {
        while let Some(next) = self.adjacent(i, left) {
            if !includes(self.runs[next].level) {
                break;
            }
            i = next;
        }
        i
    }

    /// HitTestAdjuster. A click on a primary-direction fragment uses its raw
    /// glyph edge. On the outside of an opposite-direction run the ordinary
    /// click position can be the *other* end of the run, including nested
    /// fragments. Range selection may subsequently reinterpret that position.
    pub(crate) fn hit(&self, edge: Edge) -> Edge {
        let Edge { run, left } = edge;
        let level = self.runs[run].level;
        if level.is_rtl() == self.base.is_rtl() {
            return edge;
        }
        if let Some(neighbor) = self.adjacent(run, left) {
            let outer = self.runs[neighbor].level;
            if outer == level {
                return edge;
            }
            if outer > level {
                return Edge {
                    run: self.last(neighbor, left, |l| l > level),
                    left: !left,
                };
            }
        }
        let end = self.last(run, !left, |l| l >= level);
        Edge {
            run: end,
            left: if self.runs[end].level.is_rtl() == level.is_rtl() {
                !left
            } else {
                left
            },
        }
    }

    /// ComputeInlineCaretPosition accepts either endpoint of a fragment.
    /// On a shared offset its first candidate in visual order wins within
    /// the line. InlineCaretPositionResolutionAdjuster then resolves nested
    /// and primary runs. The returned fragment supplies DirectionOfSelection.
    fn resolve_edge(&self, edge: Edge) -> Edge {
        let Edge { run, left } = edge;
        let level = self.runs[run].level;
        let neighbor = self.adjacent(run, left);
        if level.is_rtl() == self.base.is_rtl() {
            let Some(neighbor) = neighbor else {
                return edge;
            };
            let outer = self.runs[neighbor].level;
            if outer >= level || (left && outer.is_rtl() == level.is_rtl()) {
                return edge;
            }
            let last = self.last(run, !left, |l| l > outer);
            if self
                .adjacent(last, !left)
                .is_some_and(|next| self.runs[next].level == outer)
            {
                return edge;
            }
            return Edge {
                run: self.last(run, left, |l| l >= outer),
                left,
            };
        }
        match neighbor {
            Some(n) if self.runs[n].level == level => edge,
            Some(n) if self.runs[n].level > level => Edge {
                run: self.last(n, left, |l| l > level),
                left,
            },
            _ => Edge {
                run: self.last(run, !left, |l| l >= level),
                left: !left,
            },
        }
    }

    fn fragment(&self, offset: usize) -> Option<usize> {
        self.runs
            .iter()
            .position(|run| run.candidates.start <= offset && offset <= run.candidates.end)
    }

    fn edge_at(&self, i: usize, offset: usize) -> Option<Edge> {
        let run = &self.runs[i];
        let offset = offset.clamp(run.bytes.start, run.bytes.end);
        let start = offset == run.bytes.start;
        (start || offset == run.bytes.end).then(|| {
            self.resolve_edge(Edge {
                run: i,
                left: start != run.level.is_rtl(),
            })
        })
    }

    /// The rendered edge of an existing logical selection anchor. Shift-drag
    /// starts from that caret rather than a new pointer hit.
    pub(crate) fn rendered_edge(&self, offset: usize) -> Option<Edge> {
        self.edge_at(self.fragment(offset)?, offset)
    }

    pub(crate) fn direction_at(&self, offset: usize) -> TextDirection {
        let level = self.fragment(offset).map_or(self.base, |i| {
            let resolved = self.edge_at(i, offset).map_or(i, |edge| edge.run);
            self.runs[resolved].level
        });
        if level.is_rtl() {
            TextDirection::RTL
        } else {
            TextDirection::LTR
        }
    }
}
