//! Hosts an ordinary widget tree in a focusable, anchored popup. The opener
//! supplies its contents and interprets their messages. The runner owns all
//! native windows, clipboard integration, focus handoffs and dismissal.

mod styles;

pub use styles::PopupStyles;

/// Named action button whose editor callback can open an arbitrary popup panel.
pub type ActionButton<T> =
    crate::widgets::controls::action_button::ActionButton<T, PopupCommandProducer>;

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, GuiResult, ImeCursorArea,
    PopupCommandProducer, PopupQueueClosed, PopupSourceId, Window,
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
        drawing::{
            clip_to_popup_panel, draw_popup_border, draw_popup_panel_fill, material::PopupSurface,
        },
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

    fn next_update_at(&self) -> Option<Instant> {
        self.root.frame_request().deadline
    }

    fn animating(&self) -> bool {
        self.root.frame_request().needs_frame()
    }

    fn animation_frame(
        &mut self,
        now: Instant,
        window: &Window,
        scroll: crate::ScrollFrame<'_>,
    ) -> PopupUpdate {
        self.handle_event(Event::Frame {
            now,
            window,
            scroll,
        })
    }

    fn keyboard_event(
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
        let escape = matches!(&event, Event::KeyboardInput(key) if key.state == ElementState::Pressed && key.logical_key == Key::Named(NamedKey::Escape))
            || matches!(
                &event,
                Event::Edit {
                    command: EditCommand::Cancel,
                    ..
                }
            );
        let update = self.root.handle_event(event);
        // Let a field cancel an active composition before dismissing its host.
        if escape && !update.needs_redraw && update.message.is_none() {
            return PopupUpdate::close();
        }
        self.update(update, may_edit)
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
        let backdrop = PopupSurface {
            appearance: paint.appearance,
            material: paint.material,
        }
        .backdrop_for(style.colors.popup_fill);
        if let Some(styles) = &self.material_styles {
            styles.present(backdrop);
        }
        canvas.clear(Color::TRANSPARENT);
        let _clip = clip_to_popup_panel(canvas, bounds, style.popup_border_radius);
        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_color(style.colors.popup_fill);
        draw_popup_panel_fill(canvas, bounds, style.popup_border_radius, &fill, backdrop);
        draw_popup_border(
            canvas,
            bounds,
            style.popup_border_radius,
            style.popup_border_width,
            style.colors.popup_border,
            true,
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
    /// Paint the real panel and its controls with the presenter's material
    /// decision. This exercises alpha composition on a windowless surface.
    pub fn paint_for_tests(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        appearance: Appearance,
        material: bool,
        labels: &crate::text::editor::TextInputContextMenuLabelsHandle,
    ) -> GuiResult<()> {
        self.prepare(fonts)?;
        self.render(
            canvas,
            fonts,
            self.size.width as f32,
            self.size.height as f32,
            false,
            PopupPaintInputs {
                appearance,
                material,
                text_input_menu_labels: labels,
            },
        )
    }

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

    pub fn action_for_tests(&mut self, path: &[usize], request: &ActionRequest) -> PopupUpdate {
        self.handle_accessibility_action(path, request)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        FontContext, PopupPanel, PopupUpdate,
        appearance::theme::Appearance,
        graphics::text::FontMgr,
        popup::PopupContent,
        text::editor::EditCommand,
        widgets::{Column, Event, PercentageHandle, PercentageSlider},
    };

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
}
