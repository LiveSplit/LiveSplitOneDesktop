//! Alignment enums and the [`Align`] wrapper that positions a single child inside its
//! rectangle.
//!
//! [`VerticalAlign`] is also used by [`crate::widgets::containers::flex::row::Row`] and the shared flex layout
//! engine; [`HorizontalAlign`] configures [`Align`].

use crate::{
    FontContext, GuiResult,
    graphics::Rect,
    widgets::{Event, Update, Widget},
};

#[derive(Clone, Copy)]
pub enum HorizontalAlign {
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Clone, Copy)]
pub enum VerticalAlign {
    Start,
    Center,
    End,
    Stretch,
}

pub struct Align<Message> {
    horizontal: HorizontalAlign,
    vertical: VerticalAlign,
    child: Box<dyn Widget<Message>>,
    rect: Rect,
}

impl<Message> Align<Message> {
    pub fn new<W>(child: W) -> Self
    where
        W: Widget<Message> + 'static,
    {
        Self {
            horizontal: HorizontalAlign::Start,
            vertical: VerticalAlign::Start,
            child: Box::new(child),
            rect: Rect::new_empty(),
        }
    }

    pub fn horizontal(mut self, horizontal: HorizontalAlign) -> Self {
        self.horizontal = horizontal;
        self
    }

    pub fn vertical(mut self, vertical: VerticalAlign) -> Self {
        self.vertical = vertical;
        self
    }

    pub fn center<W>(child: W) -> Self
    where
        W: Widget<Message> + 'static,
    {
        Self::new(child)
            .horizontal(HorizontalAlign::Center)
            .vertical(VerticalAlign::Center)
    }
}

impl<Message> Widget<Message> for Align<Message> {
    fn single_child(&self) -> Option<&dyn Widget<Message>> {
        Some(self.child.as_ref())
    }

    fn single_child_mut(&mut self) -> Option<&mut dyn Widget<Message>> {
        Some(self.child.as_mut())
    }

    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        self.child.handle_event(event)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        let child_measure = self.child.measure(fonts, rect.width())?;

        let child_width = match self.horizontal {
            HorizontalAlign::Stretch => rect.width(),
            _ => child_measure.width.min(rect.width()),
        };

        let child_height = match self.vertical {
            VerticalAlign::Stretch => rect.height(),
            _ => child_measure.height.min(rect.height()),
        };

        let child_left = match self.horizontal {
            HorizontalAlign::Start | HorizontalAlign::Stretch => rect.left,
            HorizontalAlign::Center => rect.left + ((rect.width() - child_width) * 0.5).max(0.0),
            HorizontalAlign::End => rect.right - child_width,
        };

        let child_top = match self.vertical {
            VerticalAlign::Start | VerticalAlign::Stretch => rect.top,
            VerticalAlign::Center => rect.top + ((rect.height() - child_height) * 0.5).max(0.0),
            VerticalAlign::End => rect.bottom - child_height,
        };

        self.child.layout(
            fonts,
            Rect::from_xywh(child_left, child_top, child_width, child_height),
        )
    }
}
