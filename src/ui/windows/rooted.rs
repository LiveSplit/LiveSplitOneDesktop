//! Window-trait methods for windows whose content is one root widget.
//!
//! Most auxiliary windows paint, hit-test and describe themselves entirely
//! through a single root widget, so their presentation queries, render and
//! accessibility tree are the root's. The macros here write those methods
//! once, inside the window's own impl block, so a window keeps its own
//! definition, theme refresh and event handling next to them. They do not
//! decide anything a window handles itself: window events and popup results
//! still go through its `handle_event`, and accessibility actions through its
//! `handle_accessibility_action`, where it synchronizes application state.
//!
//! Macros rather than a trait with a blanket implementation: such an
//! implementation of the GUI crate's `WindowPresentation` would break the
//! orphan rule and overlap its implementation for `&mut T`, and a provided
//! method on a local trait could not stand in for the foreign trait's
//! methods. The main window is not rooted this way: its presentation
//! combines the timer layout with its own surface.
//!
//! The macros are textually scoped, so the parent declares this module before
//! the windows that use them.

use livesplit_gui::{
    AccessibilityBuilder, AccessibilityTreeState, FontContext, GuiResult, graphics::Rect,
    widgets::Widget,
};

/// Expand to the `WindowPresentation` methods of a window whose content is
/// the root widget at the field path given, such as `root` or `shell.root`.
///
/// The presentation passes (native switches and text bodies, label
/// inspection) go straight to the root rather than through the window's
/// `handle_event`: they only collect painted geometry, the root returns no
/// update for them, and no application state may be synchronized per paint.
/// The window may still implement the trait's other methods, such as
/// `theme_changed`, in the same impl block.
///
/// A window that also wakes for timers of its own, such as a poll, names a
/// method returning them with `deadlines = method`; its frame request is
/// merged with the root's.
macro_rules! widget_presentation {
    ($($root:ident).+) => {
        fn frame_request(&self) -> livesplit_gui::FrameRequest {
            livesplit_gui::widgets::Widget::frame_request(&self.$($root).+)
        }

        widget_presentation!(@forwarded $($root).+);
    };
    ($($root:ident).+, deadlines = $deadlines:ident) => {
        fn frame_request(&self) -> livesplit_gui::FrameRequest {
            livesplit_gui::widgets::Widget::frame_request(&self.$($root).+)
                .merge(self.$deadlines())
        }

        widget_presentation!(@forwarded $($root).+);
    };
    // Every method but `frame_request`, which only the forms above differ in.
    (@forwarded $($root:ident).+) => {
        fn present_native_switches(&mut self, switches: livesplit_gui::NativeSwitches<'_>) {
            // Presentation only collects painted toggle tracks; toggles
            // return no update for it.
            let _ = livesplit_gui::widgets::Widget::handle_event(
                &mut self.$($root).+,
                switches.event(),
            );
        }

        fn inspect_label(&mut self, hit: livesplit_gui::widgets::LabelHit<'_>) {
            let _ = livesplit_gui::widgets::Widget::handle_event(
                &mut self.$($root).+,
                livesplit_gui::widgets::Event::InspectLabel(hit),
            );
        }

        fn present_native_text(&mut self, bodies: livesplit_gui::NativeTextBodies<'_>) {
            // Presentation only collects painted text field bodies; fields
            // return no update for it.
            let _ = livesplit_gui::widgets::Widget::handle_event(
                &mut self.$($root).+,
                bodies.event(),
            );
        }

        fn render(
            &mut self,
            canvas: &livesplit_gui::graphics::Canvas,
            fonts: &livesplit_gui::FontContext,
            width: f32,
            height: f32,
            state: livesplit_gui::widgets::RenderState,
        ) -> livesplit_gui::GuiResult<Option<livesplit_gui::dpi::LogicalSize<f64>>> {
            // The root fills the window it is given and never asks for a
            // different size.
            livesplit_gui::widgets::Widget::render(
                &mut self.$($root).+,
                canvas,
                fonts,
                width,
                height,
                state,
            )
            .map(|()| None)
        }

        fn ime_allowed(&self) -> bool {
            livesplit_gui::widgets::Widget::ime_allowed(&self.$($root).+)
        }

        fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
            livesplit_gui::widgets::Widget::ime_cursor_area(&self.$($root).+)
        }

        fn editing(&self) -> Option<livesplit_gui::EditingContext> {
            livesplit_gui::widgets::Widget::editing(&self.$($root).+)
        }

        fn cursor_icon(&self) -> livesplit_gui::input::CursorIcon {
            livesplit_gui::widgets::Widget::cursor_icon(&self.$($root).+)
        }
    };
}

/// Expand to the application `WindowContent::accessibility_tree` method of a
/// window whose accessible content is the root widget at the field path
/// given, laid out at the window's size before its nodes are collected.
/// A window may supply a localized description of commands that have no widget.
macro_rules! widget_accessibility {
    ($($root:ident).+ $(, description = $description:ident)?) => {
        fn accessibility_tree(
            &mut self,
            window_title: &str,
            fonts: &livesplit_gui::FontContext,
            width: f32,
            height: f32,
        ) -> livesplit_gui::GuiResult<livesplit_gui::AccessibilityTreeState> {
            let tree = crate::ui::windows::rooted::widget_accessibility_tree(
                &mut self.$($root).+,
                window_title,
                fonts,
                width,
                height,
            )?;
            $(let tree = tree.with_window_description(self.$description());)?
            Ok(tree)
        }
    };
}

/// Lay out the root before collecting nodes so their bounds and action paths
/// describe the same widget tree, including on a query before the first paint.
pub fn widget_accessibility_tree<M>(
    root: &mut impl Widget<M>,
    title: &str,
    fonts: &FontContext,
    width: f32,
    height: f32,
) -> GuiResult<AccessibilityTreeState> {
    let bounds = Rect::from_xywh(0.0, 0.0, width, height);
    root.layout(fonts, bounds)?;
    let mut builder = AccessibilityBuilder::new(title, bounds);
    let mut nodes = Vec::new();
    root.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    Ok(builder.finish(nodes))
}

#[cfg(test)]
mod tests {
    //! A recording root shows what each generated method reaches. The native
    //! switch and text body passes cannot be built outside the GUI crate, so
    //! their forwarding is covered by the windows' own rendering tests.

    use crate::ui::windows::WindowContent;
    use livesplit_gui::{
        AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
        WindowDefinition, WindowKey, WindowPresentation, WindowTheme,
        accesskit::NodeId,
        graphics::{Canvas, Point, Rect, surfaces, text::FontMgr},
        input::{CursorIcon, ImeHint},
        widgets::{Event, LabelHit, RenderState, Update, Widget},
    };
    use std::{cell::RefCell, time::Instant};

    /// A root widget that records the calls the window makes on it, in
    /// order, and answers each query with a value no default would give.
    #[derive(Default)]
    struct RecordingRoot {
        calls: RefCell<Vec<&'static str>>,
    }

    impl RecordingRoot {
        fn take_calls(&self) -> Vec<&'static str> {
            self.calls.take()
        }
    }

    /// Where the root's IME cursor area is, so a forwarded answer cannot be
    /// mistaken for the default None.
    const IME_POSITION: Point = Point::new(3.0, 4.0);

    impl Widget for RecordingRoot {
        fn handle_event(&mut self, event: Event<'_>) -> Update<()> {
            let call = match event {
                Event::InspectLabel(_) => "inspect label",
                _ => "event",
            };
            self.calls.borrow_mut().push(call);
            Update::none()
        }

        fn layout(&mut self, _fonts: &FontContext, _rect: Rect) -> GuiResult<()> {
            self.calls.borrow_mut().push("layout");
            Ok(())
        }

        fn draw(&mut self, _canvas: &Canvas, _fonts: &FontContext, _caret: bool) -> GuiResult<()> {
            self.calls.borrow_mut().push("draw");
            Ok(())
        }

        fn append_accessibility(
            &self,
            _builder: &mut AccessibilityBuilder,
            _path: &mut Vec<usize>,
            _nodes: &mut Vec<NodeId>,
        ) {
            self.calls.borrow_mut().push("accessibility");
        }

        fn frame_request(&self) -> FrameRequest {
            FrameRequest::animation()
        }

        fn ime_allowed(&self) -> bool {
            true
        }

        fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
            Some(ImeCursorArea {
                position: IME_POSITION,
                size: (1.0, 1.0),
                hint: ImeHint::empty(),
                surrounding: None,
            })
        }

        // Only the GUI crate can make the focus token a context needs, so
        // the query is recorded instead of answered.
        fn editing(&self) -> Option<EditingContext> {
            self.calls.borrow_mut().push("editing");
            None
        }

        fn cursor_icon(&self) -> CursorIcon {
            CursorIcon::Text
        }
    }

    /// The root sits one field deeper, as in the splits editor, so the
    /// macros' field paths are exercised beyond a single name.
    #[derive(Default)]
    struct Shell {
        root: RecordingRoot,
    }

    #[derive(Default)]
    struct Window {
        shell: Shell,
    }

    impl WindowPresentation for Window {
        widget_presentation!(shell.root);
    }

    impl WindowContent for Window {
        fn definition(&self, theme: Option<WindowTheme>) -> WindowDefinition {
            WindowDefinition::new(WindowKey::new(1), "Rooted").theme(theme)
        }

        widget_accessibility!(shell.root);
    }

    /// A window that also wakes for a poll of its own.
    struct PollingWindow {
        root: RecordingRoot,
        next_poll: Instant,
    }

    impl PollingWindow {
        fn poll_deadline(&self) -> FrameRequest {
            FrameRequest::deadline(Some(self.next_poll))
        }
    }

    impl WindowPresentation for PollingWindow {
        widget_presentation!(root, deadlines = poll_deadline);
    }

    #[test]
    fn queries_answer_with_the_root() {
        let window = Window::default();

        assert_eq!(window.frame_request(), FrameRequest::animation());
        assert!(window.ime_allowed());
        assert_eq!(window.cursor_icon(), CursorIcon::Text);
        assert_eq!(
            window.ime_cursor_area().map(|area| area.position),
            Some(IME_POSITION)
        );
        assert!(window.editing().is_none());
        assert_eq!(window.shell.root.take_calls(), ["editing"]);
    }

    #[test]
    fn label_inspection_reaches_the_root() {
        let mut window = Window::default();
        let fonts = FontContext::new(FontMgr::new());

        LabelHit::inspect(
            Point::new(1.0, 1.0),
            &fonts,
            |hit| window.inspect_label(hit),
            |_, _| {},
        );

        assert_eq!(window.shell.root.take_calls(), ["inspect label"]);
    }

    #[test]
    fn a_window_s_own_deadlines_join_the_root_s_frame_request() {
        let next_poll = Instant::now();
        let window = PollingWindow {
            root: RecordingRoot::default(),
            next_poll,
        };

        assert_eq!(
            window.frame_request(),
            FrameRequest::new(true, Some(next_poll))
        );
    }

    #[test]
    fn rendering_draws_the_root_and_requests_no_size() {
        let mut window = Window::default();
        let fonts = FontContext::new(FontMgr::new());
        let mut surface = surfaces::raster_n32_premul((40, 30)).unwrap();

        let size = window
            .render(surface.canvas(), &fonts, 40.0, 30.0, RenderState::default())
            .unwrap();

        assert_eq!(size, None);
        assert_eq!(window.shell.root.take_calls().last(), Some(&"draw"));
    }

    #[test]
    fn the_accessibility_tree_lays_out_the_root_before_collecting_it() {
        let mut window = Window::default();
        let fonts = FontContext::new(FontMgr::new());

        window
            .accessibility_tree("Rooted", &fonts, 40.0, 30.0)
            .unwrap();

        assert_eq!(window.shell.root.take_calls(), ["layout", "accessibility"]);
    }
}
