//! Mount a child at a fixed logical extent in an editor row.
//! Only measurement and flex sizing change. All input, focus, accessibility
//! and painting belong to the child, including its current IME geometry.

use livesplit_gui::{
    FontContext, GuiResult,
    widgets::{Event, FlexProperties, Measure, Update, Widget},
};

pub struct FixedSize<Message> {
    width: f32,
    height: f32,
    measure_height: bool,
    child: Box<dyn Widget<Message>>,
}

impl<Message> FixedSize<Message> {
    pub fn new<W>(child: W, width: f32, height: f32) -> Self
    where
        W: Widget<Message> + 'static,
    {
        Self {
            width,
            height,
            measure_height: false,
            child: Box::new(child),
        }
    }

    /// Allow a fixed-width column heading to wrap without shifting the editor
    /// columns beneath it. Its original height remains the pointer target minimum.
    pub fn fit_content_height(mut self, fit: bool) -> Self {
        self.measure_height = fit;
        self
    }
}

impl<Message> Widget<Message> for FixedSize<Message> {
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
        FlexProperties {
            grow: Some(0.0),
            shrink: Some(0.0),
            min_width: Some(self.width),
            min_height: Some(self.height),
        }
    }

    fn measure(&mut self, fonts: &FontContext, _available_width: f32) -> GuiResult<Measure> {
        Ok(Measure {
            width: self.width,
            height: if self.measure_height {
                self.child
                    .measure(fonts, self.width)?
                    .height
                    .max(self.height)
            } else {
                self.height
            },
        })
    }
}

#[cfg(test)]
mod tests {
    //! Checks that the wrapper passes its child's Tab dispatch decision
    //! through unchanged, in both directions.

    use crate::ui::editor_controls::fixed_size::FixedSize;
    use livesplit_gui::widgets::{Event, Update, Widget};

    /// A composite stand-in that keeps Tab only when moving forwards, so the
    /// test can tell a forwarded answer from the trait default and from a
    /// dropped direction.
    struct KeepsForwardTab;

    impl Widget<()> for KeepsForwardTab {
        fn handle_event(&mut self, _event: Event<'_>) -> Update<()> {
            Update::none()
        }

        fn should_dispatch_tab_to_focused_child(&self, backwards: bool) -> bool {
            !backwards
        }
    }

    #[test]
    fn the_child_decides_whether_it_keeps_tab() {
        let cell = FixedSize::new(KeepsForwardTab, 96.0, 32.0);

        assert!(cell.should_dispatch_tab_to_focused_child(false));
        assert!(!cell.should_dispatch_tab_to_focused_child(true));
    }
}
