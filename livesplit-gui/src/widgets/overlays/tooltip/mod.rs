//! Tooltip wrapper interaction, delay scheduling and popup request geometry.
//!
//! The runner owns native popup windows and resolves their native owners.
//! Callers keep widget state and borrowed owner windows on the UI thread.
//! Construction captures caller-supplied styles. The injected popup producer also
//! supplies cached system timing; widgets never observe the OS or choose defaults.

pub use crate::appearance::styles::{TooltipDelay, TooltipStyle};

use crate::{
    AccessibilityBuilder, FontContext, FrameRequest,
    graphics::Rect,
    host::window::anchor::RectAnchor,
    widgets::{Event, Measure, OverlayProducer, Update, Widget},
};
use accesskit::NodeId;
use dpi::PhysicalPosition;
use std::time::Duration;

#[derive(Clone)]
pub(crate) struct TooltipPopupRequest {
    pub text: String,
    pub style: TooltipStyle,
    pub anchor: RectAnchor,
    pub logical_width: f64,
    pub logical_height: f64,
}

pub(crate) mod geometry;
pub(crate) mod label;
pub(crate) mod state;
use state::State;

impl TooltipPopupRequest {
    /// Assemble identical tooltip geometry for widget and composite-menu callers.
    /// The popup manager resolves native ownership from the opener's window.
    pub(crate) fn new(
        text: String,
        style: TooltipStyle,
        target: Rect,
        size: (f32, f32),
        owner_origin: PhysicalPosition<i32>,
        scale: f64,
    ) -> Self {
        let anchor = RectAnchor::new(target, style.offset_y, owner_origin, scale);
        Self {
            text,
            style,
            anchor,
            logical_width: f64::from(size.0),
            logical_height: f64::from(size.1),
        }
    }
}

pub struct Tooltip<Message> {
    child: Box<dyn Widget<Message>>,
    description: String,
    state: State,
}

impl<Message> Tooltip<Message> {
    /// Captures supplied paint and timing data and owns the child through one box.
    /// Caller text conversion runs after boxing and before source identity allocation.
    /// Retains only a weak clone of the supplied UI-thread popup producer.
    pub(crate) fn with_overlay_style<W>(
        child: W,
        text: impl Into<String>,
        style: TooltipStyle,
        popups: &OverlayProducer,
    ) -> Self
    where
        W: Widget<Message> + 'static,
    {
        let child = Box::new(child);
        let description = text.into();
        Self {
            child,
            state: State::new(description.as_str(), style, popups),
            description,
        }
    }

    pub fn with_style(mut self, style: TooltipStyle) -> Self {
        self.state.style = style;
        self
    }

    pub fn with_delay(mut self, delay: Duration) -> Self {
        self.state.style.delay = TooltipDelay::Fixed(delay);
        self
    }
}

impl<Message> Widget<Message> for Tooltip<Message> {
    fn single_child(&self) -> Option<&dyn Widget<Message>> {
        Some(self.child.as_ref())
    }

    fn single_child_mut(&mut self) -> Option<&mut dyn Widget<Message>> {
        Some(self.child.as_mut())
    }

    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        if let Event::InspectLabel(hit) = event {
            if self.state.rect.contains(hit.position()) {
                // This wrapper owns the tooltip for its child. Capture any
                // clipped caption here instead of opening a second popup.
                let found = label::LabelHit::inspect(
                    hit.position(),
                    hit.fonts,
                    |inner| {
                        self.child.handle_event(Event::InspectLabel(inner));
                    },
                    |_, caption| {
                        self.state
                            .set_help(label::Help::new(Some(caption), &self.description));
                    },
                );
                if !found {
                    self.state.set_text(&self.description);
                }
                self.state.measure(hit.fonts);
            }
            return Update::none();
        }
        let mut update = self.child.handle_event(event.clone());

        update.needs_redraw |= self.state.handle_event(event);

        update
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        // State may contain a clipped caption added for sighted readers. The
        // accessible child already publishes that caption at its full length.
        builder.with_tooltip(nodes, &self.description, |builder, nodes| {
            self.child.append_accessibility(builder, path, nodes);
        });
    }

    // The hover delay needs its own deadline besides whatever the child
    // schedules, so this does not simply forward.
    fn frame_request(&self) -> FrameRequest {
        self.child.frame_request().merge(self.state.frame_request())
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> crate::GuiResult<Measure> {
        let child = self.child.measure(fonts, available_width)?;
        self.state.measure(fonts);
        Ok(child)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> crate::GuiResult<()> {
        self.state.set_rect(rect);
        self.child.layout(fonts, rect)
    }
}

#[cfg(test)]
mod tests;
