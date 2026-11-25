//! Mount the complete color picker inside a widget tree. The panel owns the
//! window and its background. All picker geometry, color controls, text fields,
//! swatches and color publication use the same implementation as a standalone
//! picker, expressed in the host window's logical coordinates.

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, GuiResult, ImeCursorArea,
    PopupCommandProducer, PopupStyles, TextClipboard,
    accessibility::is_accessible_rect,
    accesskit::{Action, ActionRequest, NodeId},
    appearance::theme::Appearance,
    graphics::{
        Canvas, Point, Rect, Size,
        color::editing::{ColorValue, PickedColor},
    },
    interaction::{
        bindings,
        events::{CursorIcon, ElementState, Key, NamedKey},
    },
    popup::{
        PopupContent, PopupUpdate,
        content::color_picker::{
            ColorPickerPopup,
            accessibility::Focus,
            navigation::{Channel, ColorAction, Target},
            render::draw_focus_ring,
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
        let mode = picker.inputs.mode();
        // A result for the old gradient stop cannot recolor its replacement.
        picker.sample_source = crate::PopupSourceId::new();
        picker.sample_deadline = None;
        picker.swatch_editing.reset_target();
        picker.copied_color = None;
        picker.draft = color;
        picker.inputs.reset(mode, color);
        picker.drag_target = None;
    }
}

/// An embedded view of the standard color picker, laid out in window coordinates.
pub struct ColorEditor {
    handle: ColorEditorHandle,
    appearance: Appearance,
    material: Rc<Cell<bool>>,
    bounds: Rect,
    focus: Option<Target>,
    outline: bool,
    pressed: bool,
}

impl ColorEditor {
    pub fn new(handle: ColorEditorHandle, appearance: Appearance, styles: &PopupStyles) -> Self {
        Self {
            handle,
            appearance,
            material: styles.material_visible(),
            bounds: Rect::new_empty(),
            focus: None,
            outline: false,
            pressed: false,
        }
    }

    fn focus(&mut self, target: Option<Target>, outline: bool) -> bool {
        let mut picker = self.handle.0.borrow_mut();
        let changed = self.focus != target || self.outline != outline;
        if !changed && target.is_none() && picker.inputs.focused().is_none() {
            return false;
        }
        self.focus = target;
        self.outline = outline;
        picker.set_action_focus(match target {
            Some(Target::Action(action)) if outline => Some(action),
            _ => None,
        });
        if let Some(Target::Field(index)) = target {
            picker.inputs.focus(index) || changed
        } else {
            picker.clear_text_input_focus() || changed
        }
    }

    fn step_key(&mut self, key: Key<&str>) -> Option<bool> {
        let target = self.focus?;
        let key = match key {
            Key::Named(named) => named,
            Key::Character(" ") => NamedKey::Enter,
            _ => return None,
        };
        let mut picker = self.handle.0.borrow_mut();
        match target {
            Target::Field(_) => None,
            Target::Action(action) if key == NamedKey::Enter => {
                Some(picker.activate_action(action).redraw_popup)
            }
            Target::Format if key == NamedKey::Enter => {
                let draft = picker.draft;
                picker.inputs.next_mode(draft);
                Some(true)
            }
            Target::Swatch(i) => {
                let palette = picker.geometry().palette;
                let last = palette.count() - 1;
                let next = match key {
                    NamedKey::ArrowLeft => i.saturating_sub(1),
                    NamedKey::ArrowRight => (i + 1).min(last),
                    NamedKey::ArrowUp => i.saturating_sub(palette.columns()),
                    NamedKey::ArrowDown => (i + palette.columns()).min(last),
                    NamedKey::Home => 0,
                    NamedKey::End => last,
                    NamedKey::Enter => {
                        return Some(picker.choose_preset(i).redraw_popup);
                    }
                    _ => return None,
                };
                self.focus = Some(Target::Swatch(next));
                Some(i != next)
            }
            Target::Channel(mut channel) => {
                if matches!(channel, Channel::Saturation | Channel::Brightness) {
                    channel = match key {
                        NamedKey::ArrowUp | NamedKey::ArrowDown => Channel::Brightness,
                        NamedKey::ArrowLeft | NamedKey::ArrowRight => Channel::Saturation,
                        _ => channel,
                    };
                }
                let current = channel.read(picker.draft).round();
                let next = match key {
                    NamedKey::ArrowUp | NamedKey::ArrowRight => current + 1.0,
                    NamedKey::ArrowDown | NamedKey::ArrowLeft => current - 1.0,
                    NamedKey::PageUp => current + 10.0,
                    NamedKey::PageDown => current - 10.0,
                    NamedKey::Home => 0.0,
                    NamedKey::End => channel.max(),
                    _ => return None,
                };
                let target = Target::Channel(channel);
                let focus_changed = self.focus.replace(target) != Some(target);
                let draft = channel.write(picker.draft, next);
                Some(picker.publish_draft(draft).redraw_popup || focus_changed)
            }
            _ => None,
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
        self.bounds = bounds;
        let mut picker = self.handle.0.borrow_mut();
        picker.origin = Point::new(bounds.left, bounds.top);
        picker.request.logical_width = f64::from(bounds.width());
        picker.prepare_preview(fonts)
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
        )?;
        if self.outline
            && let Some(target) = self.focus
            && !matches!(target, Target::Field(_) | Target::Action(_))
        {
            draw_focus_ring(
                canvas,
                target.rect(&picker).with_outset((1.0, 1.0)),
                2.0,
                &picker.request.style,
            );
        }
        Ok(())
    }

    fn handle_event(&mut self, event: Event<'_>) -> Update<M> {
        if let Event::KeyboardInput(key) = &event
            && key.state == ElementState::Pressed
            && let Some(changed) = self.step_key(key.logical_key.as_ref())
        {
            return Update::redraw_if(changed);
        }

        let mut picker = self.handle.0.borrow_mut();
        let update = match event {
            Event::Frame { window, .. } if picker.sample_deadline.take().is_some() => {
                picker.window_id = Some(window.id());
                picker.request_sample()
            }
            Event::Frame { window, now, .. } => picker.handle_frame(now, window),
            Event::CursorMoved { position, .. } => picker.handle_cursor_moved(position),
            Event::PointerPosition { position } => {
                let width = picker.request.logical_width as f32;
                let height = picker.popup_height() as f32;
                picker.cursor_position = position;
                PopupUpdate::from(picker.update_hover_state(width, height))
            }
            Event::CursorLeft => picker.handle_cursor_left(),
            Event::MouseInput {
                state,
                button,
                position,
                window,
                click_settings,
            } => {
                if !self.pressed && !position.is_some_and(|p| self.bounds.contains(p)) {
                    return Update::none();
                }
                picker.window_id = Some(window.id());
                // Only a context-menu request needs native owner information.
                // A drag or ordinary hover can proceed entirely in logical units.
                if bindings::context_menu_mouse_requested(state, button) {
                    picker.on_window_opened(window);
                }
                if let Some(position) = position {
                    picker.handle_cursor_moved(position);
                    if state == ElementState::Pressed {
                        self.focus = Target::at(&picker, position);
                        self.outline = false;
                    }
                }
                self.pressed = state == ElementState::Pressed;
                picker.handle_mouse_input(state, button, click_settings)
            }
            Event::PopupResult(result) => picker.handle_result(result),
            Event::ModifiersChanged(modifiers) => picker.handle_modifiers_changed(modifiers),
            Event::KeyboardInput(key) => picker.handle_keyboard_input(key),
            Event::Edit {
                command,
                repeat,
                kill_buffer,
                ..
            } => picker.handle_edit_command(command, repeat, kill_buffer),
            Event::ContextMenu { window } => {
                picker.on_window_opened(window);
                if picker.focused_action == Some(ColorAction::Copy) {
                    return Update::redraw_if(picker.request_swatch_menu().redraw_popup);
                }
                picker
                    .open_focused_context_menu()
                    .unwrap_or_else(PopupUpdate::none)
            }
            Event::Ime(ime) => picker.handle_ime(ime),
            Event::PresentNativeText(frame) => {
                picker.present_native_text(frame);
                PopupUpdate::none()
            }
            Event::NativeText(edit) => picker.native_text(edit),
            Event::Focused(false) => {
                drop(picker);
                return Update::redraw_if(Widget::<M>::clear_focus(self));
            }
            Event::WindowFocused(false) => {
                self.pressed = false;
                picker.drag_target = None;
                picker.handle_focused(false)
            }
            _ => PopupUpdate::none(),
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
            nodes.extend(self.handle.0.borrow().accessibility_at(
                builder,
                path,
                Focus::Embedded(self.focus),
            ));
        }
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<M> {
        let target = {
            let picker = self.handle.0.borrow();
            Target::from_path(path, picker.inputs.count(), picker.geometry().palette)
        };
        let Some(target) = target else {
            return Update::none();
        };
        if request.action == Action::Focus {
            return Update::redraw_if(self.focus(Some(target), true));
        }
        let focus_changed = if matches!(
            request.action,
            Action::Click | Action::SetValue | Action::Increment | Action::Decrement
        ) {
            self.focus(Some(target), true)
        } else {
            false
        };
        let result = self
            .handle
            .0
            .borrow_mut()
            .handle_accessibility_request(path, request);
        Update::redraw_if(focus_changed || result.redraw_popup)
    }

    fn frame_request(&self) -> crate::FrameRequest {
        let picker = self.handle.0.borrow();
        crate::FrameRequest::deadline(picker.sample_deadline).merge(picker.tooltip_frame_request())
    }

    fn has_focus(&self) -> bool {
        self.focus.is_some()
    }

    fn captures_pointer(&self) -> bool {
        self.pressed
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.handle.0.borrow().cursor_icon()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.focus.map(|t| t.rect(&self.handle.0.borrow()))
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
        self.focus(Some(Target::Channel(Channel::Saturation)), true)
    }

    fn focus_last(&mut self) -> bool {
        self.focus(Some(Target::Swatch(0)), true)
    }

    fn clear_focus(&mut self) -> bool {
        self.pressed = false;
        self.handle.0.borrow_mut().drag_target = None;
        self.focus(None, false)
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        let Some(target) = self.focus else {
            return false;
        };
        let fields = self.handle.0.borrow().inputs.count();
        let index = target.ordinal(fields);
        let next = if backwards {
            index.checked_sub(1)
        } else {
            Some(index + 1)
        }
        .and_then(|index| Target::from_ordinal(index, fields));
        self.focus(next, next.is_some());
        next.is_some()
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
        popup::content::color_picker::navigation::{Channel, Target},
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
        editor.step_key(Key::Named(NamedKey::ArrowDown));
        editor.step_key(Key::Character(" "));
        assert_eq!(handle.draft().color(), PREDEFINED_COLORS[7]);
        let first = handle.draft();
        editor.focus(Some(Target::Channel(Channel::Hue)), true);
        editor.step_key(Key::Named(NamedKey::ArrowRight));
        assert_ne!(handle.draft(), first);
        handle.select(first);
        assert_eq!(handle.draft(), first);
        Widget::<()>::focus_first(&mut editor);
        editor.step_key(Key::Named(NamedKey::ArrowDown));
        assert_eq!(
            Channel::Brightness.read(handle.draft()).round(),
            Channel::Brightness.read(first).round() - 1.0
        );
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
