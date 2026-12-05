//! Mount the complete color picker inside a widget tree. The panel owns the
//! window and its background. All picker geometry, color controls, text fields,
//! swatches and color publication use the same implementation as a standalone
//! picker, expressed in the host window's logical coordinates.

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, GuiResult, ImeCursorArea,
    PopupCommandProducer, PopupStyles, TextClipboard,
    accessibility::is_accessible_rect,
    accesskit::{ActionRequest, NodeId},
    appearance::theme::Appearance,
    graphics::{
        Canvas, Point, Rect, Size,
        color::editing::{ColorValue, PickedColor},
    },
    interaction::{bindings, events::CursorIcon},
    popup::{
        PopupContent, PopupUpdate,
        content::{
            Input,
            color_picker::{
                ColorPickerPopup,
                navigation::{ColorAction, Target},
            },
        },
        drawing::material::Backdrop,
    },
    widgets::{
        ColorPickerLabels, ColorPickerPopupRequest, ColorPickerStyle, Event, Measure, Update,
        Widget,
    },
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// The owning form can select a different stop between events. Both the form
/// and its widget are UI-thread confined; neither stores a callback to the
/// other. A new selection keeps the format and starts a fresh text history.
#[derive(Clone)]
pub struct ColorEditorHandle(Rc<RefCell<ColorPickerPopup>>);

impl ColorEditorHandle {
    pub fn new(
        color: ColorValue,
        style: ColorPickerStyle,
        labels: Rc<ColorPickerLabels>,
        clipboard: TextClipboard,
        producer: &PopupCommandProducer,
    ) -> Self {
        let request = ColorPickerPopupRequest {
            color,
            logical_width: f64::from(style.popup_width),
            style,
            labels,
            clipboard,
        };
        Self(Rc::new(RefCell::new(ColorPickerPopup::new(
            request,
            producer.clone(),
        ))))
    }

    pub fn draft(&self) -> PickedColor {
        self.0.borrow().draft
    }

    pub fn select(&self, color: PickedColor) {
        let mut picker = self.0.borrow_mut();
        let mode = picker.inputs.borrow().mode();
        // A result for the old gradient stop cannot recolor its replacement.
        picker.sample_source = crate::PopupSourceId::new();
        picker.sample_deadline = None;
        picker.swatch_editing.reset_target();
        picker.copied_color = None;
        picker.draft = color;
        picker.inputs.borrow_mut().reset(mode, color);
        picker.drag_target = None;
    }
}

/// An embedded view of the standard color picker, laid out in window coordinates.
pub struct ColorEditor {
    handle: ColorEditorHandle,
    appearance: Appearance,
    material: Rc<Cell<bool>>,
    bounds: Rect,
}

impl ColorEditor {
    pub fn new(handle: ColorEditorHandle, appearance: Appearance, styles: &PopupStyles) -> Self {
        Self {
            handle,
            appearance,
            material: styles.material_visible(),
            bounds: Rect::new_empty(),
        }
    }
}

impl<M> Widget<M> for ColorEditor {
    fn measure(&mut self, _: &FontContext, width: f32) -> GuiResult<Measure> {
        let mut picker = self.handle.0.borrow_mut();
        picker.request.logical_width = f64::from(width);
        Ok(Measure {
            width,
            height: picker.popup_height() as f32,
        })
    }

    fn layout(&mut self, fonts: &FontContext, bounds: Rect) -> GuiResult<()> {
        let mut picker = self.handle.0.borrow_mut();
        // Windows can query a range between layout and paint. The old
        // paragraph still has its previous window coordinates until draw.
        #[cfg(win32_backend)]
        if self.bounds != bounds {
            picker.inputs.borrow_mut().invalidate_geometry();
        }
        self.bounds = bounds;
        picker.origin = Point::new(bounds.left, bounds.top);
        picker.request.logical_width = f64::from(bounds.width());
        picker.prepare_preview(fonts)
    }

    #[cfg(win32_backend)]
    fn set_viewport(&mut self, viewport: Rect) {
        self.handle.0.borrow().inputs.borrow_mut().viewport = Some(viewport);
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret: bool) -> GuiResult<()> {
        let mut picker = self.handle.0.borrow_mut();
        let height = picker.popup_height() as f32;
        let backdrop = Backdrop::for_content(
            picker.request.style.colors.popup_fill,
            self.appearance,
            self.material.get(),
        );
        picker.render_controls(
            canvas,
            fonts,
            Size::new(self.bounds.width(), height),
            caret,
            self.appearance,
            backdrop,
        )
    }

    fn handle_event(&mut self, event: Event<'_>) -> Update<M> {
        let mut picker = self.handle.0.borrow_mut();
        let update = match event {
            Event::PointerPosition { position } => {
                picker.cursor_position = position;
                PopupUpdate::from(picker.update_hover_state())
            }
            Event::MouseInput {
                state,
                button,
                position,
                window,
                ..
            } => {
                if !picker.captures_pointer() && !position.is_some_and(|p| self.bounds.contains(p))
                {
                    return Update::none();
                }
                picker.window_id = Some(window.id());
                // Only a context-menu request needs native owner information.
                // A drag or ordinary hover can proceed entirely in logical units.
                if bindings::context_menu_mouse_requested(state, button) {
                    picker.on_window_opened(window);
                }
                picker.input(Input::Widget(event))
            }
            Event::ContextMenu { window } => {
                picker.on_window_opened(window);
                if picker.focused_target() == Some(Target::Action(ColorAction::Copy)) {
                    return Update::redraw_if(picker.request_swatch_menu().redraw_popup);
                }
                picker
                    .open_focused_context_menu()
                    .unwrap_or_else(PopupUpdate::none)
            }
            Event::Focused(false) => {
                drop(picker);
                return Update::redraw_if(Widget::<M>::clear_focus(self));
            }
            Event::WindowFocused(false) => picker.handle_focused(false),
            _ => picker.input(Input::Widget(event)),
        };
        Update::redraw_if(update.redraw_popup)
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        if is_accessible_rect(self.bounds) {
            nodes.extend(self.handle.0.borrow().accessibility_at(builder, path));
        }
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<M> {
        Update::redraw_if(
            self.handle
                .0
                .borrow_mut()
                .handle_accessibility_request(path, request)
                .redraw_popup,
        )
    }

    fn frame_request(&self) -> crate::FrameRequest {
        let picker = self.handle.0.borrow();
        crate::FrameRequest::new(picker.animating(), picker.next_update_at())
    }

    fn has_focus(&self) -> bool {
        self.handle.0.borrow().focused_target().is_some()
    }

    fn contains_focused_text(&self, position: Point) -> bool {
        // The parent reconciles focus before delivering a press. Retain the
        // editing session when the user grabs its already selected text.
        let picker = self.handle.0.borrow();
        matches!(picker.focused_target(), Some(field @ Target::Field(_)) if field.rect(&picker).contains(position))
    }

    fn captures_pointer(&self) -> bool {
        self.handle.0.borrow().captures_pointer()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.handle.0.borrow().cursor_icon()
    }

    fn focused_rect(&self) -> Option<Rect> {
        let picker = self.handle.0.borrow();
        picker.focused_target().map(|target| target.rect(&picker))
    }

    fn editing(&self) -> Option<EditingContext> {
        self.handle.0.borrow().editing()
    }

    fn ime_allowed(&self) -> bool {
        self.handle.0.borrow().ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        self.handle.0.borrow().ime_cursor_area()
    }

    fn focus_first(&mut self) -> bool {
        self.handle.0.borrow_mut().enter_focus(false)
    }

    fn focus_last(&mut self) -> bool {
        self.handle.0.borrow_mut().enter_focus(true)
    }

    fn clear_focus(&mut self) -> bool {
        let mut picker = self.handle.0.borrow_mut();
        picker.drag_target = None;
        picker.pressed_button = None;
        picker.update_preset_feedback();
        picker.focus(None, false)
    }

    fn should_dispatch_tab_to_focused_child(&self, _: bool) -> bool {
        // Give an active composition the same first refusal as in a standalone
        // picker, before the parent tries to advance to its next widget.
        self.handle.0.borrow().inputs.borrow().has_active_preedit()
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        self.handle.0.borrow_mut().advance_focus(backwards)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        ColorEditor, ColorEditorHandle, PopupCommandQueue, PopupStyles,
        appearance::theme::Appearance,
        graphics::{
            Rect,
            color::editing::{ColorValue, PREDEFINED_COLORS},
        },
        interaction::events::{Key, NamedKey},
        popup::content::color_picker::{channel::Channel, navigation::Target},
        widgets::{ColorPickerLabels, Widget},
    };
    use std::rc::Rc;

    #[test]
    fn keyboard_can_choose_a_preset_and_edit_each_axis_after_a_stop_switch() {
        let style = Appearance::Light.color_picker_style();
        let styles = PopupStyles::new(style.colors.popup_fill);
        let queue = PopupCommandQueue::new();
        let handle = ColorEditorHandle::new(
            ColorValue::default(),
            style,
            Rc::new(ColorPickerLabels::for_tests()),
            Default::default(),
            &queue.producer(),
        );
        let mut editor = ColorEditor::new(handle.clone(), Appearance::Light, &styles);
        editor.bounds = Rect::from_xywh(7.0, 23.0, 272.0, 360.0);
        assert!(!Widget::<()>::has_focus(&editor));
        Widget::<()>::focus_last(&mut editor);
        handle
            .0
            .borrow_mut()
            .control_key(Key::Named(NamedKey::ArrowDown));
        handle.0.borrow_mut().control_key(Key::Character(" "));
        assert_eq!(handle.draft().color(), PREDEFINED_COLORS[7]);
        let first = handle.draft();
        handle
            .0
            .borrow_mut()
            .focus(Some(Target::Channel(Channel::Hue)), true);
        handle
            .0
            .borrow_mut()
            .control_key(Key::Named(NamedKey::ArrowRight));
        assert_ne!(handle.draft(), first);
        handle.select(first);
        assert_eq!(handle.draft(), first);
        Widget::<()>::focus_first(&mut editor);
        handle
            .0
            .borrow_mut()
            .control_key(Key::Named(NamedKey::ArrowDown));
        assert_eq!(
            Channel::Brightness.read(handle.draft()).round(),
            Channel::Brightness.read(first).round() - 1.0
        );
    }

    #[cfg(not(native_text))]
    #[test]
    fn embedded_field_keeps_focus_until_its_selection_passes_to_the_platform() {
        use crate::{
            ClickSettings, FontContext,
            graphics::{Point, surfaces, text::FontMgr},
            interaction::{
                events::{ElementState, MouseButton},
                text_drag::fixtures::Receiver,
            },
            popup::PopupContent,
        };
        let appearance = Appearance::Light;
        let style = appearance.color_picker_style();
        let styles = PopupStyles::new(style.colors.popup_fill);
        let queue = PopupCommandQueue::new();
        let handle = ColorEditorHandle::new(
            ColorValue::default(),
            style,
            Rc::new(ColorPickerLabels::for_tests()),
            Default::default(),
            &queue.producer(),
        );
        let mut editor = ColorEditor::new(handle.clone(), appearance, &styles);
        let fonts = FontContext::new(FontMgr::new());
        let mut surface = surfaces::raster_n32_premul((350, 480)).unwrap();
        Widget::<()>::layout(
            &mut editor,
            &fonts,
            Rect::from_xywh(12.0, 20.0, 300.0, 420.0),
        )
        .unwrap();
        handle.0.borrow_mut().inputs.borrow_mut().select_all(0);
        Widget::<()>::draw(&mut editor, surface.canvas(), &fonts, true).unwrap();
        let press = Target::Field(0).rect(&handle.0.borrow()).center();
        assert!(Widget::<()>::contains_focused_text(&editor, press));
        let receiver = Receiver::default();
        handle.0.borrow_mut().handle_mouse_input(
            ElementState::Pressed,
            MouseButton::Left,
            Some(press),
            ClickSettings::SINGLE,
            Some(&receiver),
        );
        assert!(Widget::<()>::captures_pointer(&editor));
        handle
            .0
            .borrow_mut()
            .move_pointer(press + Point::new(12.0, 0.0), Some(&receiver));
        assert!(!Widget::<()>::captures_pointer(&editor));
        assert_eq!(
            receiver.0.borrow()[0].0,
            handle.0.borrow().inputs.borrow().text(0)
        );
    }

    #[cfg(win32_backend)]
    #[test]
    fn tsf_color_range_tracks_embedded_clipping_and_relayout() {
        use crate::{
            FontContext,
            graphics::{surfaces, text::FontMgr},
            tsf::test_support::Document,
        };
        let appearance = Appearance::Light;
        let style = appearance.color_picker_style();
        let styles = PopupStyles::new(style.colors.popup_fill);
        let queue = PopupCommandQueue::new();
        let handle = ColorEditorHandle::new(
            ColorValue::default(),
            style,
            Rc::new(ColorPickerLabels::for_tests()),
            Default::default(),
            &queue.producer(),
        );
        let mut editor = ColorEditor::new(handle.clone(), appearance, &styles);
        let fonts = FontContext::new(FontMgr::new());
        let mut surface = surfaces::raster_n32_premul((350, 480)).unwrap();
        let bounds = Rect::from_xywh(12.0, 20.0, 300.0, 420.0);
        Widget::<()>::layout(&mut editor, &fonts, bounds).unwrap();
        handle.0.borrow_mut().focus(Some(Target::Field(0)), true);
        Widget::<()>::draw(&mut editor, surface.canvas(), &fonts, true).unwrap();
        let doc = Document::attach(&Widget::<()>::editing(&editor).unwrap()).unwrap();
        let (original, clipped) = doc.read(|e| e.bounds(0..1)).unwrap();
        assert!(!clipped);
        assert!(original.right > original.left);
        Widget::<()>::set_viewport(&mut editor, Rect::new_empty());
        let (hidden, clipped) = doc.read(|e| e.bounds(0..1)).unwrap();
        assert!(clipped);
        assert_eq!(hidden.right, hidden.left);

        let moved = bounds.with_offset(crate::graphics::Point::new(0.0, 10.0));
        Widget::<()>::set_viewport(&mut editor, moved);
        Widget::<()>::layout(&mut editor, &fonts, moved).unwrap();
        assert!(doc.read(|e| e.bounds(0..1)).is_err());
        Widget::<()>::draw(&mut editor, surface.canvas(), &fonts, true).unwrap();
        let (updated, clipped) = doc.read(|e| e.bounds(0..1)).unwrap();
        assert!(!clipped);
        assert_eq!(updated.top, original.top + 10);
    }

    #[test]
    fn sampling_waits_for_selection_and_targets_the_originating_stop() {
        use crate::{
            PopupResult, PopupValue,
            accesskit::{Action, ActionRequest, TreeId},
            popup::PopupContent,
        };
        let style = Appearance::Light.color_picker_style();
        let queue = PopupCommandQueue::new();
        let original = ColorValue::new(0.5, 0.25, 0.0, 0.25);
        let handle = ColorEditorHandle::new(
            original,
            style,
            Rc::new(ColorPickerLabels::for_tests()),
            Default::default(),
            &queue.producer(),
        );
        let mut picker = handle.0.borrow_mut();
        let bounds = Rect::from_wh(300.0, 400.0);
        let mut tree = crate::AccessibilityBuilder::new("fixture", bounds);
        let nodes = picker.accessibility_nodes(&mut tree);
        let (tree, paths) = tree.finish(nodes).into_parts();
        let (id, node) = tree
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(picker.request.labels.eyedropper.as_str()))
            .unwrap();
        assert!(node.supports_action(Action::Click));
        let action = ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: *id,
            data: None,
        };
        assert!(
            picker
                .handle_accessibility_request(&paths[id], &action)
                .redraw_popup
        );
        assert!(picker.sample_deadline.is_some());
        assert_eq!(picker.draft.color(), original);
        let sampled = ColorValue::from_rgb8(28, 102, 214);
        let result = PopupResult::new(picker.sample_source.clone(), PopupValue::Color(sampled));
        assert_eq!(
            picker.handle_result(&result).result,
            Some(PopupValue::Color(sampled))
        );
        drop(picker);
        handle.select(crate::widgets::PickedColor::new(original));
        assert!(
            handle
                .0
                .borrow_mut()
                .handle_result(&result)
                .result
                .is_none()
        );
        assert_eq!(handle.draft().color(), original);
    }
}
