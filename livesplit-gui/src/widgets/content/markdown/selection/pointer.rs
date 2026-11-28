//! Multi-click units, drag selection and click-versus-link disambiguation.
//! Clock and click policy are injected for windowless gesture tests. Pressed
//! links remain pending until release; selecting gestures never activate them.

use crate::{
    ClickSettings, TextDragSource,
    graphics::Point,
    interaction::text_drag::Pending,
    text::{
        drag_preview::{Preview, SelectedText},
        selection::{Click, ClickCount, Gesture},
    },
    widgets::{
        Column, Event, ScrollRequest, Update, Widget,
        content::markdown::selection::{Drag, State},
    },
};
use std::time::Instant;

// Logical pixels: tolerate press jitter without sacrificing ordinary link clicks.
const DRAG_DISTANCE: f32 = 3.0;

impl State {
    fn with_selected_block<R>(
        &self,
        block: usize,
        f: impl FnOnce(SelectedText<'_>) -> R,
    ) -> Option<R> {
        let layout = self.layouts.get(block)?.borrow();
        let text = self.index.body(block);
        let range = self.view.selection.get().range_in(block, text.len());
        let mut clip = layout.rect;
        if range.is_empty() || self.viewport.is_some_and(|v| !clip.intersect(v)) {
            return None;
        }
        Some(f(SelectedText {
            paragraph: &layout.shape.as_ref()?.paragraph,
            text,
            range,
            origin: layout.origin,
            clip,
        }))
    }

    pub fn selected_at(&self, point: Point) -> bool {
        !self.view.selection.get().is_empty()
            && self.hit(point, false).is_some_and(|hit| {
                self.with_selected_block(hit.caret.block, |s| s.contains(point)) == Some(true)
            })
    }

    pub fn export_drag(&mut self, point: Point, source: Option<&dyn TextDragSource>) -> bool {
        let Some(Drag::Export { pending, .. }) = self.drag else {
            return false;
        };
        if pending.crossed(point) {
            self.drag = None;
            self.press = None;
            if let Some(source) = source {
                let selection = self.view.selection.get();
                let (first, last) = selection.ordered();
                let image =
                    Preview::new(pending.origin, source.image_scale()).and_then(|mut preview| {
                        for block in first.block..=last.block {
                            self.with_selected_block(block, |run| preview.draw(&run));
                        }
                        preview.finish()
                    });
                let text = self.index.fragment(&self.document, selection).plain;
                source.start(text, image);
            }
        }
        true
    }

    pub fn press_at<T>(
        &mut self,
        content: &mut Column<T>,
        point: Point,
        settings: ClickSettings,
        now: Instant,
        source: Option<&dyn TextDragSource>,
    ) -> bool {
        let Some(hit) = self.hit(point, false) else {
            return false;
        };
        let count = Click::record(
            &mut self.press,
            hit.caret.block,
            point,
            now,
            settings,
            ClickCount::Single,
        );
        self.pointer = Some(point);
        content.clear_focus();
        self.focus();
        self.preferred_x = None;
        let extend = self.modifiers.shift_key();

        if !extend
            && count == ClickCount::Single
            && let Some(source) = source
            && self.with_selected_block(hit.caret.block, |s| s.contains(point)) == Some(true)
        {
            self.drag = Some(Drag::Export {
                pending: Pending::new(point, source),
                caret: hit.caret,
                affinity: hit.affinity,
            });
            content.handle_event(Event::CursorLeft);
            return true;
        }

        let (gesture, selection) = count.begin(
            hit,
            extend.then(|| self.view.selection.get().anchor),
            self.index.as_ref(),
        );
        self.select(selection.anchor, selection.focus);
        self.affinity = selection.affinity;

        self.drag = Some(if extend || count != ClickCount::Single {
            Drag::Selection {
                gesture,
                pointer: point,
            }
        } else {
            Drag::Click { origin: point }
        });
        content.handle_event(Event::CursorLeft);
        true
    }

    fn extend_to(&mut self, point: Point) -> bool {
        let Some(Drag::Selection { gesture, .. }) = self.drag else {
            return false;
        };
        let Some(hit) = self.hit(point, gesture.extends_words()) else {
            return false;
        };
        let selection = gesture.extend(self.view.selection.get().anchor, hit, self.index.as_ref());
        let changed = self.select(selection.anchor, selection.focus);
        self.affinity = selection.affinity;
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
                gesture: Gesture::Characters {
                    anchor: self.view.selection.get().anchor,
                },
                pointer: point,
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
