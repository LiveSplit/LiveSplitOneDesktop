//! Multi-click units, drag selection and click-versus-link disambiguation.
//! Clock and click policy are injected for windowless gesture tests. Pressed
//! links remain pending until release; selecting gestures never activate them.

use crate::{
    ClickSettings,
    markdown::selection::{Position, Selection},
    widgets::{
        Column, Event, ScrollRequest, Update, Widget,
        markdown::selection::{Drag, Granularity, Press, State},
    },
};
use skia_safe::Point;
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
        let Some(position) = self.hit(point) else {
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

        let (anchor, focus) = match count {
            2 => self.word_at(position),
            3 => (
                Position {
                    offset: 0,
                    ..position
                },
                Position {
                    offset: self.index.body(position.block).len(),
                    ..position
                },
            ),
            _ => (
                if extend {
                    self.view.selection.get().anchor
                } else {
                    position
                },
                position,
            ),
        };

        self.select(anchor, focus);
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
        let Some(position) = self.hit(point) else {
            return false;
        };

        let (start, end) = match granularity {
            Granularity::Character => (position, position),
            Granularity::Word => self.word_at(position),
            Granularity::Paragraph => (
                Position {
                    offset: 0,
                    ..position
                },
                Position {
                    offset: self.index.body(position.block).len(),
                    ..position
                },
            ),
        };

        let backwards = position < initial.anchor;
        let anchor = if backwards && !matches!(granularity, Granularity::Character) {
            initial.focus
        } else {
            initial.anchor
        };
        self.select(anchor, if backwards { start } else { end })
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
            .caret(self.view.selection.get().focus)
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
