//! A wrapper that insets its single child by fixed padding on each side.
//!
//! Events, focus, accessibility, frame requests, IME and cursor queries are forwarded
//! to the child. Measurement and layout apply the configured insets.

use crate::{
    FontContext, GuiResult,
    graphics::Rect,
    widgets::{Event, Insets, Measure, Update, Widget},
};

pub struct Padding<Message> {
    insets: Insets,
    child: Box<dyn Widget<Message>>,
    rect: Rect,
    content_rect: Rect,
}

impl<Message> Padding<Message> {
    pub fn new<W>(insets: Insets, child: W) -> Self
    where
        W: Widget<Message> + 'static,
    {
        Self {
            insets,
            child: Box::new(child),
            rect: Rect::new_empty(),
            content_rect: Rect::new_empty(),
        }
    }
}

impl<Message> Widget<Message> for Padding<Message> {
    fn single_child(&self) -> Option<&dyn Widget<Message>> {
        Some(self.child.as_ref())
    }

    fn single_child_mut(&mut self) -> Option<&mut dyn Widget<Message>> {
        Some(self.child.as_mut())
    }

    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        self.child.handle_event(event)
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        let child = self.child.measure(
            fonts,
            (available_width - self.insets.left - self.insets.right).max(0.0),
        )?;
        Ok(Measure {
            width: child.width + self.insets.left + self.insets.right,
            height: child.height + self.insets.top + self.insets.bottom,
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;

        self.content_rect = Rect::from_xywh(
            rect.left + self.insets.left,
            rect.top + self.insets.top,
            (rect.width() - self.insets.left - self.insets.right).max(0.0),
            (rect.height() - self.insets.top - self.insets.bottom).max(0.0),
        );

        self.child.layout(fonts, self.content_rect)
    }
}
