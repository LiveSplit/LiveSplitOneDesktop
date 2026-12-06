//! Hosts an ordinary widget tree in a focusable, anchored popup. The opener
//! supplies its contents and interprets their messages. The runner owns all
//! native windows, clipboard integration, focus handoffs and dismissal.

mod styles;

pub use styles::PopupStyles;

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    PopupCommandProducer, PopupQueueClosed, PopupSourceId, ScrollFrame, Window,
    accesskit::{ActionRequest, NodeId},
    appearance::theme::Appearance,
    dpi::LogicalSize,
    graphics::{Canvas, Color, Paint, Point, Rect},
    interaction::{
        bindings,
        events::{CursorIcon, ElementState, Key, KeyEvent, ModifiersState, NamedKey},
    },
    popup::{
        PopupAccessibilityInputs, PopupContent, PopupPaintInputs, PopupUpdate,
        content::Input,
        drawing::{clip_to_popup_panel, draw_popup_border, draw_popup_panel_fill},
    },
    text::editor::EditCommand,
    widgets::{DropdownStyle, Event, RenderState, Update, Widget},
};
use std::time::Instant;

/// A widget tree and its result mapping for one opening. Storing the tree
/// here gives its fields and nested popup sources the same lifetime.
pub struct PopupPanel<M> {
    root: Box<dyn Widget<M>>,
    size: LogicalSize<f64>,
    style: DropdownStyle,
    material_styles: Option<PopupStyles>,
    pointer: Option<Point>,
    active: bool,
    on_edit: Box<dyn FnMut(Option<M>) -> PopupUpdate>,
}

impl<M> PopupPanel<M> {
    /// The width is in logical pixels. Content determines its height. After editing input or an
    /// accessible action, `on_edit` can publish a change to a retained model.
    /// Layout, paint, hover and focus notifications never publish edits.
    pub fn new(
        root: impl Widget<M> + 'static,
        width: f32,
        style: DropdownStyle,
        on_edit: impl FnMut(Option<M>) -> PopupUpdate + 'static,
    ) -> Self {
        Self {
            root: Box::new(root),
            size: LogicalSize::new(f64::from(width), 0.0),
            style,
            material_styles: None,
            pointer: None,
            active: true,
            on_edit: Box::new(on_edit),
        }
    }

    /// Build the tree once, with control styles that use the current frame's
    /// actual surface. A presenter switch preserves drafts, focus and geometry.
    pub fn with_styles<W: Widget<M> + 'static>(
        width: f32,
        style: DropdownStyle,
        build: impl FnOnce(&PopupStyles) -> W,
        on_edit: impl FnMut(Option<M>) -> PopupUpdate + 'static,
    ) -> Self {
        let styles = PopupStyles::new(style.colors.popup_fill);
        let mut panel = Self::new(build(&styles), width, style, on_edit);
        panel.material_styles = Some(styles);
        panel
    }

    /// Open horizontally centered below the button using its local bounds. Both coordinates and
    /// all painting metrics stay logical until the backend places the surface.
    pub fn open(
        self,
        source: PopupSourceId,
        owner: &Window,
        anchor: Rect,
        producer: &PopupCommandProducer,
    ) -> Result<(), PopupQueueClosed>
    where
        M: 'static,
    {
        producer.open_custom(source, owner, anchor, self.style.popup_border_radius, self)
    }

    // Native activation is independent of widget focus. Only navigation
    // enters the tree, including when the panel hosts a single leaf widget.
    fn enter_focus(&mut self, backwards: bool) -> PopupUpdate {
        let changed = if backwards {
            self.root.focus_last()
        } else {
            self.root.focus_first()
        };
        PopupUpdate::from(changed)
    }

    fn update(&mut self, update: Update<M>, may_edit: bool) -> PopupUpdate {
        let mut result = if update.message.is_some() || may_edit {
            (self.on_edit)(update.message)
        } else {
            PopupUpdate::none()
        };
        result.redraw_popup |= update.needs_redraw;
        result
    }

    /// A key the runner forwarded, which can enter the panel's focus or
    /// request a context menu with the platform's shortcut.
    fn native_key(
        &mut self,
        key: &KeyEvent,
        window: &Window,
        modifiers: ModifiersState,
    ) -> PopupUpdate {
        if key.state == ElementState::Pressed
            && key.logical_key == Key::Named(NamedKey::Tab)
            && !self.root.has_focus()
        {
            return self.enter_focus(modifiers.contains(ModifiersState::SHIFT));
        }
        self.handle_event(if bindings::context_menu_requested(key, modifiers) {
            Event::ContextMenu { window }
        } else {
            Event::KeyboardInput(key)
        })
    }

    /// Widget input for the panel's tree. Editing input and results publish
    /// through `on_edit`, and an Escape the tree leaves unhandled closes the
    /// panel.
    fn handle_event(&mut self, event: Event<'_>) -> PopupUpdate {
        if let Event::Edit {
            command: EditCommand::NextField { backwards },
            ..
        } = &event
            && !self.root.has_focus()
        {
            return self.enter_focus(*backwards);
        }
        let may_edit = match &event {
            event if event.is_text_transfer_edit() => true,
            Event::CursorMoved { position, .. } => {
                self.pointer = Some(*position);
                self.root.captures_pointer()
            }
            Event::CursorLeft => {
                self.pointer = None;
                false
            }
            Event::WindowFocused(active) => {
                self.active = *active;
                false
            }
            Event::MouseInput { position, .. } => {
                self.pointer = *position;
                true
            }
            Event::NativeSwitchActivated(_)
            | Event::MouseWheel { .. }
            | Event::PopupResult(_)
            | Event::NativeText(_)
            | Event::Ime(_)
            | Event::KeyboardInput(_)
            | Event::Edit { .. } => true,
            _ => false,
        };
        let escape = matches!(
            &event,
            Event::KeyboardInput(key)
                if key.state == ElementState::Pressed
                    && key.logical_key == Key::Named(NamedKey::Escape)
        ) || matches!(
            &event,
            Event::Edit {
                command: EditCommand::Cancel,
                ..
            }
        );
        let update = self.root.handle_event(event);
        // Let a field cancel an active composition before dismissing its host,
        // and let any control that claims the key keep it even when it has
        // nothing to repaint.
        if escape && !update.needs_redraw && !update.owns_key() {
            return PopupUpdate::close();
        }
        self.update(update, may_edit)
    }
}

impl<M> PopupContent for PopupPanel<M> {
    fn prepare(&mut self, fonts: &FontContext) -> GuiResult<()> {
        let width = self.size.width as f32;
        let height = self.root.measure(fonts, width)?.height.ceil();
        self.size.height = f64::from(height);
        // Make hit testing and the accessibility tree available as soon as the
        // window opens, including before the presenter admits its first frame.
        let bounds = Rect::from_wh(width, height);
        self.root.layout(fonts, bounds)?;
        self.root.set_viewport(bounds);
        Ok(())
    }

    fn logical_size(&self) -> LogicalSize<f64> {
        self.size
    }

    fn frame_request(&self) -> FrameRequest {
        self.root.frame_request()
    }

    fn admitted_frame(
        &mut self,
        now: Instant,
        window: &Window,
        scroll: ScrollFrame<'_>,
    ) -> PopupUpdate {
        self.handle_event(Event::Frame {
            now,
            window,
            scroll,
        })
    }

    fn input(&mut self, input: Input<'_>) -> PopupUpdate {
        match input {
            Input::Widget(event) => self.handle_event(event),
            Input::NativeKey {
                key,
                window,
                modifiers,
            } => self.native_key(key, window, modifiers),
        }
    }

    fn accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        _: PopupAccessibilityInputs<'_>,
    ) -> Vec<NodeId> {
        let mut nodes = Vec::new();
        self.root
            .append_accessibility(builder, &mut Vec::new(), &mut nodes);
        nodes
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> PopupUpdate {
        let update = self.root.handle_accessibility_action(path, request);
        self.update(update, true)
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        caret_visible: bool,
        paint: PopupPaintInputs<'_>,
    ) -> GuiResult<()> {
        let bounds = Rect::from_wh(width, height);
        let style = &self.style;
        let backdrop = paint.surface().backdrop_for(style.colors.popup_fill);
        if let Some(styles) = &self.material_styles {
            styles.present(backdrop);
        }
        canvas.clear(Color::TRANSPARENT);
        let radius = paint.chrome.radius(style.popup_border_radius);
        let _clip = clip_to_popup_panel(canvas, bounds, radius);
        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_color(style.colors.popup_fill);
        draw_popup_panel_fill(canvas, bounds, radius, &fill, backdrop);
        draw_popup_border(
            canvas,
            bounds,
            radius,
            style.popup_border_width,
            style.colors.popup_border,
            paint.chrome.border,
            backdrop,
        );
        self.root.render(
            canvas,
            fonts,
            width,
            height,
            RenderState {
                selection_active: self.active,
                caret_visible,
                pointer_position: self.pointer,
            },
        )
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.root.cursor_icon()
    }

    fn panel_fill(&self, _: Appearance) -> Color {
        self.style.colors.popup_fill
    }

    fn ime_allowed(&self) -> bool {
        self.root.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        self.root.ime_cursor_area()
    }

    fn editing(&self) -> Option<EditingContext> {
        self.root.editing()
    }
}

// Windowless application tests can lay out the real form, discover its action
// paths and exercise those actions without fabricating a native window.
#[cfg(any(test, feature = "test-support"))]
impl<M> PopupPanel<M> {
    pub fn tree_for_tests(
        &mut self,
        fonts: &FontContext,
    ) -> GuiResult<crate::AccessibilityTreeState> {
        self.prepare(fonts)?;
        let bounds = Rect::from_wh(self.size.width as f32, self.size.height as f32);
        let mut builder = AccessibilityBuilder::new("", bounds);
        let mut nodes = Vec::new();
        self.root
            .append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
        Ok(builder.finish(nodes))
    }

    /// Dispatch a widget event through the ordinary edit/result mapping.
    pub fn event_for_tests(&mut self, event: Event<'_>) -> PopupUpdate {
        self.handle_event(event)
    }

    pub fn action_for_tests(&mut self, path: &[usize], request: &ActionRequest) -> PopupUpdate {
        self.handle_accessibility_action(path, request)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        FontContext, FrameRequest, GuiResult, PopupPanel, PopupUpdate, ScrollFrame, Window,
        appearance::theme::Appearance,
        graphics::{Canvas, Rect, text::FontMgr},
        host::scroll::{Region, RegionHost},
        interaction::events::{KeyEvent, NamedKey},
        popup::{PopupContent, content::Input},
        text::editor::EditCommand,
        widgets::{Column, Event, PercentageHandle, PercentageSlider, Update, Widget},
    };
    use std::time::Instant;

    #[test]
    fn first_navigation_enters_a_fresh_panel_at_the_correct_end() {
        let fonts = FontContext::new(FontMgr::new());
        let appearance = Appearance::Dark;
        for (backwards, label) in [(false, "first"), (true, "last")] {
            let slider = |label| {
                PercentageSlider::new(
                    PercentageHandle::new(0.5),
                    label,
                    "%",
                    appearance.slider_style(),
                )
            };
            let mut panel = PopupPanel::<()>::new(
                Column::new().push(slider("first")).push(slider("last")),
                200.0,
                appearance.dropdown_style(),
                |_| PopupUpdate::none(),
            );
            panel.prepare(&fonts).unwrap();
            panel.handle_event(Event::WindowFocused(true));
            assert!(!panel.root.has_focus());
            assert!(
                panel
                    .handle_event(Event::Edit {
                        command: EditCommand::NextField { backwards },
                        repeat: false,
                        kill_buffer: &Default::default(),
                        viewport: None,
                    })
                    .redraw_popup
            );
            let (tree, _) = panel.tree_for_tests(&fonts).unwrap().into_parts();
            let focused = &tree
                .nodes
                .iter()
                .find(|(id, _)| *id == tree.focus)
                .unwrap()
                .1;
            assert_eq!(focused.label(), Some(label));
        }
    }

    /// A root that answers Escape as `consumes` says, without repainting.
    struct EscapeProbe {
        consumes: bool,
    }

    impl Widget for EscapeProbe {
        fn handle_event(&mut self, _event: Event<'_>) -> Update<()> {
            if self.consumes {
                Update::none().handled_key()
            } else {
                Update::none()
            }
        }

        fn layout(&mut self, _fonts: &FontContext, _rect: Rect) -> GuiResult<()> {
            Ok(())
        }

        fn draw(&mut self, _canvas: &Canvas, _fonts: &FontContext, _caret: bool) -> GuiResult<()> {
            Ok(())
        }
    }

    #[test]
    fn escape_closes_the_panel_unless_its_tree_claims_the_key() {
        for consumes in [false, true] {
            let mut panel = PopupPanel::<()>::new(
                EscapeProbe { consumes },
                200.0,
                Appearance::Dark.dropdown_style(),
                |_| PopupUpdate::none(),
            );
            let escape = KeyEvent::press_for_tests(NamedKey::Escape);

            let update = panel.input(Input::Widget(Event::KeyboardInput(&escape)));

            assert_eq!(update.should_close(), !consumes, "consumes={consumes}");
        }
    }

    /// A scroll host without native regions, as on a platform without them.
    struct NoRegions;

    impl RegionHost for NoRegions {
        fn register(&self, _depth: usize) -> GuiResult<Option<Box<dyn Region>>> {
            Ok(None)
        }
    }

    /// A root that needs one frame to mount a native view, and is mounted
    /// once a frame reaches it.
    #[derive(Default)]
    struct MountingRoot {
        mounted: bool,
    }

    impl Widget for MountingRoot {
        fn handle_event(&mut self, event: Event<'_>) -> Update<()> {
            if let Event::Frame { .. } = event {
                self.mounted = true;
            }
            Update::none()
        }

        fn layout(&mut self, _fonts: &FontContext, _rect: Rect) -> GuiResult<()> {
            Ok(())
        }

        fn draw(&mut self, _canvas: &Canvas, _fonts: &FontContext, _caret: bool) -> GuiResult<()> {
            Ok(())
        }

        fn frame_request(&self) -> FrameRequest {
            if self.mounted {
                FrameRequest::default()
            } else {
                FrameRequest::native_mount()
            }
        }
    }

    #[test]
    fn a_root_s_native_mount_asks_for_a_frame_without_animating() {
        let mut panel = PopupPanel::<()>::new(
            MountingRoot::default(),
            200.0,
            Appearance::Dark.dropdown_style(),
            |_| PopupUpdate::none(),
        );

        // The panel passes the root's request on whole, so the runner
        // admits the mounting frame without treating the popup as animated.
        let request = panel.frame_request();
        assert!(request.needs_frame());
        assert!(!request.animation);
        assert_eq!(request.deadline, None);

        // The admitted frame reaches the root, which mounts, so the popup
        // asks for no further frames.
        let window = Window::for_widget_test();
        panel.admitted_frame(Instant::now(), &window, ScrollFrame::new(&NoRegions));
        assert_eq!(panel.frame_request(), FrameRequest::default());
    }
}
