//! Pointer selection shared by portable text editors and selectable documents.
//! Callers hit-test in their own ordered position space and supply word and
//! paragraph boundaries. They own focus, capture, and any pending link click.

use crate::{
    ClickSettings,
    graphics::{Point, text::Affinity},
    platform::words::POLICY,
    text::words::{ClickUnit, Policy, drag_by_units},
};
use std::{ops::Range, time::Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClickCount {
    Single,
    Double,
    Triple,
}

/// The preceding press, scoped to one field or document block. Releasing the
/// button ends the drag but retains this history for the next press.
#[derive(Clone, Copy)]
pub(crate) struct Click {
    pub target: usize,
    point: Point,
    time: Instant,
    count: ClickCount,
}

impl Click {
    /// Recognize a press with the current platform limits. On another repeat
    /// after a triple-click, documents restart and editable fields stay at
    /// paragraph granularity; the caller supplies its existing convention.
    pub fn record(
        previous: &mut Option<Self>,
        target: usize,
        point: Point,
        time: Instant,
        settings: ClickSettings,
        after_triple: ClickCount,
    ) -> ClickCount {
        let count = previous
            .filter(|last| {
                last.target == target
                    && time
                        .checked_duration_since(last.time)
                        .is_some_and(|elapsed| settings.is_repeat(elapsed, last.point, point))
            })
            .map_or(ClickCount::Single, |last| match last.count {
                ClickCount::Single => ClickCount::Double,
                ClickCount::Double => ClickCount::Triple,
                ClickCount::Triple => after_triple,
            });
        *previous = Some(Self {
            target,
            point,
            time,
            count,
        });
        count
    }
}

/// The caret and the position used for word lookup may be on different
/// sides of a glyph or soft wrap. Both come from the same shaped hit.
#[derive(Clone, Copy)]
pub(crate) struct Hit<P> {
    pub caret: P,
    pub affinity: Affinity,
    pub word: P,
}

/// The directed selection to display, including which line owns its focus.
pub(crate) struct Selection<P> {
    pub anchor: P,
    pub focus: P,
    pub affinity: Affinity,
}

/// A borrowed text model resolves only the boundary needed for this event.
/// Editable fields borrow mutably to cache segmentation after edits. An
/// immutable document can lend its index directly.
pub(crate) trait TextUnits<P> {
    fn clicked_word(self, at: P, policy: Policy) -> ClickUnit<P>;
    fn word(self, at: P) -> Range<P>;
    fn paragraph(self, at: P) -> Range<P>;
}

#[derive(Clone, Copy)]
pub(crate) enum Unit {
    Word,
    Paragraph,
}

/// A character drag keeps one anchor. A unit drag can anchor at either edge
/// of the pressed unit when the pointer changes direction.
#[derive(Clone, Copy)]
pub(crate) enum Gesture<P> {
    Characters { anchor: P },
    Units { unit: Unit, start: P, end: P },
}

impl ClickCount {
    /// Begin a drag and return the initial selection to display. Shift extends
    /// a single click. The platform can include trailing spaces in the visible
    /// double-click selection, but only the unit itself becomes the drag origin.
    pub fn begin<P: Copy>(
        self,
        hit: Hit<P>,
        extend_from: Option<P>,
        text: impl TextUnits<P>,
    ) -> (Gesture<P>, Selection<P>) {
        let (unit, clicked) = match self {
            Self::Single => {
                let anchor = extend_from.unwrap_or(hit.caret);
                return (Gesture::Characters { anchor }, hit.selection_from(anchor));
            }
            Self::Double => (Unit::Word, text.clicked_word(hit.word, POLICY)),
            Self::Triple => (Unit::Paragraph, ClickUnit::new(text.paragraph(hit.caret))),
        };
        let start = clicked.unit.start;
        (
            Gesture::Units {
                unit,
                start,
                end: clicked.unit.end,
            },
            Selection {
                anchor: start,
                focus: clicked.click_end,
                affinity: Affinity::Downstream,
            },
        )
    }
}

impl<P> Hit<P> {
    fn selection_from(self, anchor: P) -> Selection<P> {
        Selection {
            anchor,
            focus: self.caret,
            affinity: self.affinity,
        }
    }
}

impl<P: Ord + Copy> Gesture<P> {
    /// Only a word drag needs the layout's soft-wrap word lookup on a move.
    pub fn extends_words(self) -> bool {
        matches!(
            self,
            Self::Units {
                unit: Unit::Word,
                ..
            }
        )
    }

    /// Extend on the first held-pointer move, even at the press coordinates.
    /// Unit lookup is lazy so ordinary character drags never segment the text.
    pub fn extend(self, anchor: P, hit: Hit<P>, text: impl TextUnits<P>) -> Selection<P> {
        match self {
            Self::Characters { anchor } => hit.selection_from(anchor),
            Self::Units { unit, start, end } => {
                let target = match unit {
                    Unit::Word => text.word(hit.word),
                    Unit::Paragraph => text.paragraph(hit.caret),
                };
                let (anchor, focus) = drag_by_units(start..end, anchor, hit.caret, target);
                Selection {
                    anchor,
                    focus,
                    affinity: Affinity::Downstream,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn another_target_or_a_reversed_timestamp_starts_a_new_click_sequence() {
        let settings = ClickSettings::within_radius(Duration::from_millis(900), 6.0).unwrap();
        let now = Instant::now();
        let point = Point::new(30.0, 20.0);

        for (target, time) in [(1, now), (0, now + Duration::from_millis(1))] {
            let mut last = None;
            Click::record(&mut last, target, point, time, settings, ClickCount::Triple);
            assert_eq!(
                Click::record(&mut last, 0, point, now, settings, ClickCount::Triple),
                ClickCount::Single
            );
        }
    }
}
