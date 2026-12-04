//! A wrapper that attaches flex properties (grow, shrink, minimum size) to its child.
//!
//! Parent flex containers read [`Widget::flex_properties`] when laying out their
//! children. Events, focus, accessibility, frame requests, IME and cursor queries are
//! forwarded to the child.

use crate::widgets::{Event, FlexProperties, Update, Widget};

pub struct Flexible<Message> {
    child: Box<dyn Widget<Message>>,
    flex: FlexProperties,
}

impl<Message> Flexible<Message> {
    pub fn new<W>(child: W) -> Self
    where
        W: Widget<Message> + 'static,
    {
        Self {
            child: Box::new(child),
            flex: FlexProperties::default(),
        }
    }

    pub fn grow(mut self, grow: f32) -> Self {
        self.flex.grow = Some(grow.max(0.0));
        self
    }

    pub fn shrink(mut self, shrink: f32) -> Self {
        self.flex.shrink = Some(shrink.max(0.0));
        self
    }

    pub fn min_width(mut self, min_width: f32) -> Self {
        self.flex.min_width = Some(min_width.max(0.0));
        self
    }

    pub fn min_height(mut self, min_height: f32) -> Self {
        self.flex.min_height = Some(min_height.max(0.0));
        self
    }
}

impl<Message> Widget<Message> for Flexible<Message> {
    fn single_child(&self) -> Option<&dyn Widget<Message>> {
        Some(self.child.as_ref())
    }

    fn single_child_mut(&mut self) -> Option<&mut dyn Widget<Message>> {
        Some(self.child.as_mut())
    }

    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        self.child.handle_event(event)
    }

    fn flex_properties(&self) -> FlexProperties {
        self.flex
    }
}
