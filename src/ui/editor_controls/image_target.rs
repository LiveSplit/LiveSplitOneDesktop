//! Adds a local image drop to an existing control. The owner handles file I/O and editing.

use crate::ui::image_chooser::accepts_image;
use livesplit_gui::{
    FontContext, GuiResult,
    graphics::Rect,
    widgets::{Event, FlexProperties, Update, Widget},
};
use std::path::Path;

/// Adds image import to the existing control without adding a focus or accessibility stop.
pub struct ImageTarget<W, F> {
    child: W,
    dropped: F,
    bounds: Rect,
}

impl<W, F> ImageTarget<W, F> {
    pub fn new<M>(child: W, dropped: F) -> Self
    where
        F: Fn(&Path) -> M,
    {
        Self {
            child,
            dropped,
            bounds: Rect::default(),
        }
    }
}

impl<M, W: Widget<M>, F: Fn(&Path) -> M> Widget<M> for ImageTarget<W, F> {
    fn single_child(&self) -> Option<&dyn Widget<M>> {
        Some(&self.child)
    }

    fn single_child_mut(&mut self) -> Option<&mut dyn Widget<M>> {
        Some(&mut self.child)
    }

    fn handle_event(&mut self, event: Event<'_>) -> Update<M> {
        if let Event::FileDrop(drop) = event {
            return Update {
                message: drop.accept(self.bounds, accepts_image, &self.dropped),
                ..Update::none()
            };
        }
        self.child.handle_event(event)
    }

    fn flex_properties(&self) -> FlexProperties {
        self.child.flex_properties()
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.bounds = rect;
        self.child.layout(fonts, rect)
    }
}
