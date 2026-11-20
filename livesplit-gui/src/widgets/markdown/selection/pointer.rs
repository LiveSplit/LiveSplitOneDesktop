//! Multi-click units, drag selection and click-versus-link disambiguation.
//! Clock and click policy are injected for windowless gesture tests. Pressed
//! links remain pending until release; selecting gestures never activate them.

use crate::{
    ClickSettings,
    graphics::Point,
    markdown::selection::Selection,
    platform::words::POLICY,
    widgets::{
        Column, Event, ScrollRequest, Update, Widget,
        markdown::selection::{Drag, Granularity, Hit, Press, State},
    },
    words::drag_by_units,
};
use std::time::Instant;

// Logical pixels: tolerate press jitter without sacrificing ordinary link clicks.
const DRAG_DISTANCE: f32 = 3.0;

impl State {
    pub fn press_at<T>(
        &mut self,
        content: &mut Column<T>,
        point: Point,
        settings: ClickSettings,
        now: Instant,
    ) -> bool {
        let Some(Hit {
            caret: position,
            affinity,
            word,
        }) = self.hit(point, false)
        else {
            return false;
        };
        let count = self
            .press
            .as_ref()
            .filter(|last| {
                last.block == position.block
                    && now >= last.when
                    && settings.is_repeat(now.duration_since(last.when), last.point, point)
            })
            .map_or(1, |last| last.count % 3 + 1);
        self.press = Some(Press {
            point,
            when: now,
            count,
            block: position.block,
        });
        self.pointer = Some(point);
        content.clear_focus();
        self.focus();
        self.preferred_x = None;
        let extend = self.modifiers.shift_key();

        let (anchor, focus, click_end) = match count {
            2 => {
                let word = self.index.word_selection_at(word, POLICY);
                (word.unit.start, word.unit.end, word.click_end)
            }
            3 => {
                let paragraph = self.index.paragraph_at(position);
                (paragraph.start, paragraph.end, paragraph.end)
            }
            _ => (
                if extend {
                    self.view.selection.get().anchor
                } else {
                    position
                },
                position,
                position,
            ),
        };

        self.select(anchor, click_end);

        // A click right of a wrapped line's end stays on that line.
        if count == 1 {
            self.affinity = affinity;
        }

        self.drag = Some(if extend || count > 1 {
            Drag::Selection {
                initial: Selection { anchor, focus },
                pointer: point,
                granularity: match count {
                    2 => Granularity::Word,
                    3 => Granularity::Paragraph,
                    _ => Granularity::Character,
                },
            }
        } else {
            Drag::Click { origin: point }
        });
        content.handle_event(Event::CursorLeft);
        true
    }

    fn extend_to(&mut self, point: Point) -> bool {
        let Some(Drag::Selection {
            initial,
            granularity,
            ..
        }) = &self.drag
        else {
            return false;
        };
        let initial = *initial;
        let granularity = *granularity;
        let Some(Hit {
            caret: position,
            affinity,
            word,
        }) = self.hit(point, granularity == Granularity::Word)
        else {
            return false;
        };
        let (start, end) = initial.ordered();
        let anchor = self.view.selection.get().anchor;

        let (anchor, focus) = match granularity {
            Granularity::Character => (initial.anchor, position),
            Granularity::Word => {
                drag_by_units(start..end, anchor, position, self.index.word_unit_at(word))
            }
            Granularity::Paragraph => drag_by_units(
                start..end,
                anchor,
                position,
                self.index.paragraph_at(position),
            ),
        };
        let changed = self.select(anchor, focus);

        if granularity == Granularity::Character {
            self.affinity = affinity;
        }

        changed
    }

    pub fn drag_to<T>(&mut self, content: &mut Column<T>, point: Point) -> Option<Update<T>> {
        self.pointer = Some(point);
        let drag = self.drag.as_mut()?;

        if let Drag::Click { origin } = drag {
            let delta = point - *origin;

            if delta.x * delta.x + delta.y * delta.y < DRAG_DISTANCE * DRAG_DISTANCE {
                return None;
            }
            *drag = Drag::Selection {
                initial: self.view.selection.get(),
                pointer: point,
                granularity: Granularity::Character,
            };
        }

        if let Drag::Selection { pointer, .. } = drag {
            *pointer = point;
        }

        let changed = self.extend_to(point);
        content.handle_event(Event::CursorLeft);
        Some(self.drag_update(changed))
    }

    fn drag_update<T>(&self, changed: bool) -> Update<T> {
        let mut update = Update::redraw_if(changed);
        update.scroll_request = self
            .focus_caret()
            .map(|rect| ScrollRequest::ByAndReveal { delta: 0.0, rect });
        update
    }

    pub fn drag_frame<T>(&mut self) -> Option<Update<T>> {
        // A window may retain its pointer while the drag leaves a nested clip,
        // so CursorLeft is not a reliable autoscroll trigger. Use the same clip
        // and endpoint decision as scheduling, including hidden/empty views.
        if !self.frame_request().animation {
            return None;
        }

        let drag = self.drag.as_ref()?;
        let point = drag.pointer();
        let changed = self.extend_to(point);
        Some(self.drag_update(changed))
    }
}
