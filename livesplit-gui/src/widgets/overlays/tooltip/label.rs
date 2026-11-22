//! Hit testing for clipped control captions. Controls report the outcome of
//! their text layout. A window or a more specific tooltip owns the hover
//! delay and the popup. Inspecting a tree never activates its controls.

use crate::{
    FontContext, PopupCommandProducer,
    graphics::{Point, Rect},
    widgets::{Event, TooltipStyle, overlays::tooltip::state::State},
};
use std::{
    cell::{Cell, RefCell},
    time::Instant,
};

/// Read the caption under the pointer after layout, in window coordinates.
/// A control supplies its entire interactive rectangle as the tooltip anchor.
#[derive(Clone, Copy)]
pub struct LabelHit<'a> {
    position: Point,
    pub(crate) fonts: &'a FontContext,
    report: &'a dyn Fn(Rect, &str),
}

impl LabelHit<'_> {
    pub fn position(self) -> Point {
        self.position
    }

    /// Report only text the control actually clipped. Empty and off-target
    /// labels never arm a tooltip.
    pub fn offer(self, rect: Rect, caption: Option<&str>) {
        if rect.contains(self.position)
            && let Some(caption) = caption.filter(|text| !text.is_empty())
        {
            (self.report)(rect, caption);
        }
    }

    /// Query synchronously so a retained string need be copied only when
    /// the tooltip changes. A wrapper can consume its child's result locally.
    pub fn inspect(
        position: Point,
        fonts: &FontContext,
        dispatch: impl FnOnce(LabelHit<'_>),
        receive: impl FnMut(Rect, &str),
    ) -> bool {
        let found = Cell::new(false);
        let receiver = RefCell::new(receive);
        dispatch(LabelHit {
            position,
            fonts,
            report: &|rect, text| {
                found.set(true);
                receiver.borrow_mut()(rect, text);
            },
        });
        found.get()
    }
}

/// The two independently useful parts of a tooltip. Preserve existing help
/// when the full caption is shown and avoid repeating identical text.
#[derive(Clone, Copy)]
pub(crate) struct Help<'a> {
    first: &'a str,
    second: Option<&'a str>,
}

impl<'a> Help<'a> {
    pub(crate) fn new(caption: Option<&'a str>, description: &'a str) -> Self {
        let first = caption.filter(|s| !s.is_empty()).unwrap_or(description);
        Self {
            first,
            second: (!description.is_empty() && description != first).then_some(description),
        }
    }

    pub(crate) fn matches(self, text: &str) -> bool {
        match self.second {
            None => self.first == text,
            Some(second) => {
                text.strip_prefix(self.first)
                    .and_then(|s| s.strip_prefix('\n'))
                    == Some(second)
            }
        }
    }

    pub(crate) fn write_to(self, text: &mut String) {
        text.clear();
        text.push_str(self.first);
        if let Some(second) = self.second {
            text.push('\n');
            text.push_str(second);
        }
    }
}

/// One fallback tooltip per native surface. Widgets with authored help
/// consume the query themselves so the same target can never open two tips.
#[derive(Default)]
pub(crate) struct Hover {
    state: Option<Box<State>>,
    suspended: bool,
}

impl Hover {
    pub(crate) fn refresh(
        &mut self,
        position: Point,
        fonts: &FontContext,
        style: &TooltipStyle,
        popups: &PopupCommandProducer,
        dispatch: impl FnOnce(LabelHit<'_>),
    ) {
        if self.suspended {
            return;
        }
        let found = LabelHit::inspect(position, fonts, dispatch, |rect, text| {
            let state = self
                .state
                .get_or_insert_with(|| Box::new(State::new("", style.clone(), popups)));
            state.style.clone_from(style);
            state.set_rect(rect);
            state.set_text(text);
            state.measure(fonts);
            state.handle_event(Event::PointerPosition { position });
        });
        if !found {
            self.leave();
        }
    }

    pub(crate) fn leave(&mut self) {
        if let Some(state) = &mut self.state {
            state.handle_event(Event::CursorLeft);
        }
    }

    /// Clicking or leaving the window for an owned popup dismisses help.
    /// Repainting the old target while the pointer is stationary must not
    /// immediately arm another deadline.
    pub(crate) fn suspend(&mut self) {
        self.leave();
        self.suspended = true;
    }

    pub(crate) fn pointer_moved(&mut self) {
        self.suspended = false;
    }

    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.state.as_ref()?.frame_request().deadline
    }

    pub(crate) fn show_if_due(&mut self, now: Instant, window: &crate::Window) -> bool {
        self.state
            .as_mut()
            .is_some_and(|state| state.show_if_due(now, window))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PopupCommandQueue, appearance::theme::Appearance, graphics::text::FontMgr};

    #[test]
    fn a_hover_keeps_its_deadline_and_cancels_when_the_text_fits_or_the_target_leaves() {
        let queue = PopupCommandQueue::new();
        let fonts = FontContext::new(FontMgr::new());
        let mut hover = Hover::default();
        let rect = Rect::from_wh(60.0, 24.0);
        let refresh = |hover: &mut Hover, position, value: Option<&str>| {
            hover.refresh(
                position,
                &fonts,
                &Appearance::Dark.tooltip_style(),
                &queue.producer(),
                |hit| hit.offer(rect, value),
            );
        };
        refresh(&mut hover, rect.center(), Some("fixture.caption"));
        let deadline = hover.deadline().unwrap();
        refresh(&mut hover, rect.center(), Some("fixture.caption"));
        assert_eq!(hover.deadline(), Some(deadline));
        refresh(&mut hover, rect.center(), None);
        assert!(hover.deadline().is_none());

        refresh(&mut hover, rect.center(), Some("fixture.caption"));
        hover.suspend();
        refresh(&mut hover, rect.center(), Some("fixture.caption"));
        assert!(hover.deadline().is_none());
        hover.pointer_moved();
        refresh(&mut hover, rect.center(), Some("fixture.caption"));
        assert!(hover.deadline().is_some());
        refresh(
            &mut hover,
            Point::new(rect.right + 1.0, rect.center_y()),
            Some("fixture.caption"),
        );
        assert!(hover.deadline().is_none());
    }
}
