//! A fixed-height, otherwise empty widget used to leave vertical gaps in a column.
//!
//! It draws nothing and handles no input; measurement reports the configured height
//! and the nonnegative available width.

use crate::FontContext;
use skia_safe::Rect;

use crate::{
    GuiResult,
    widgets::{Widget, WidgetEvent, WidgetMeasure, WidgetUpdate},
};

pub struct Spacer {
    height: f32,
    rect: Rect,
}

impl Spacer {
    pub fn new(height: f32) -> Self {
        Self {
            height,
            rect: Rect::new_empty(),
        }
    }
}

impl<Message> Widget<Message> for Spacer {
    fn handle_event(&mut self, _event: WidgetEvent<'_>) -> WidgetUpdate<Message> {
        WidgetUpdate::none()
    }

    fn measure(&mut self, _fonts: &FontContext, available_width: f32) -> GuiResult<WidgetMeasure> {
        Ok(WidgetMeasure {
            width: available_width.max(0.0),
            height: self.height,
        })
    }

    fn layout(&mut self, _fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        Ok(())
    }
}
