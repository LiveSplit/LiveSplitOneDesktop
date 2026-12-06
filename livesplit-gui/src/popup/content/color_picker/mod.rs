//! Color-picker popup coordination, color publication and nested-menu effects.
//!
//! The request supplies color state and style. Child modules own windowless channel
//! validation, the retained text form, geometry and painting; this module publishes
//! their results in input order. The runner owns the native window, the popup
//! hierarchy and focus resolution. Both hosts use window-local logical
//! coordinates; the embedded form supplies its layout origin.
//! Paint callers supply resolved appearance for live input defaults; the request's
//! colors and initial editing state remain independent of that input.

mod accessibility;
mod channel;
mod editing;
mod embedded;
mod feedback;
pub(crate) mod fields;
mod geometry;
mod navigation;
mod palette;
mod render;

#[cfg(test)]
mod navigation_tests;

#[cfg(test)]
mod preview_tests;

// The nested text menu and IME cases exercise the portable engine.
#[cfg(all(test, not(native_text)))]
mod tests;

use crate::{
    AccessibilityBuilder, ClickSettings, EditingContext, FontContext, FrameRequest, GuiResult,
    ImeCursorArea, PopupResult, PopupSourceId, PopupValue, ScrollFrame, TextDragOrigin,
    TextDragSource, TextDrop, Window, WindowId,
    accesskit::{ActionRequest, NodeId},
    appearance::theme::Appearance,
    diagnostics,
    graphics::{
        Canvas, Color, Point,
        color::editing::{ColorValue, PickedColor},
        icons::{CHECK_ICON, COPY_ICON},
    },
    interaction::{
        bindings,
        events::{
            CursorIcon, ElementState, Ime, Key, KeyEvent, ModifiersState, MouseButton, NamedKey,
        },
    },
    popup::{
        PopupClose, PopupCommandProducer, PopupUpdate,
        content::{
            Input, PopupAccessibilityInputs, PopupContent, PopupPaintInputs,
            color_picker::{
                channel::Channel,
                feedback::Feedback,
                fields::{ColorInputEdit, ColorPickerInputs, model::ColorPickerMode},
                geometry::ColorPickerGeometry,
                navigation::{ColorAction, Focus, Hover, Target},
            },
        },
    },
    text::editor::{
        EditCommand, FieldPointer, KillBuffer,
        native::{Edit as NativeTextEdit, Frame as NativeTextFrame},
    },
    widgets::{
        ColorButtonEdit, ColorButtonEditing, ColorPickerPopupRequest, ContextMenuTrigger, Event,
        Icon, Widget, overlays::tooltip::state::IconHelp,
    },
};
use dpi::{LogicalSize, PhysicalPosition};
use std::{cell::RefCell, mem, rc::Rc, time::Instant};

pub use crate::popup::content::color_picker::embedded::{ColorEditor, ColorEditorHandle};

pub(crate) struct ColorPickerPopup {
    request: ColorPickerPopupRequest,
    origin: Point,
    draft: PickedColor,
    drag_target: Option<Channel>,
    // What only the selected editing engine needs (see `editing`). The native
    // engine keeps nothing here, so it never reads the slot.
    #[allow(dead_code)]
    editing: editing::State,
    hovered: Option<Hover>,
    help: IconHelp,
    focus: Focus,
    modifiers: ModifiersState,
    swatch_editing: ColorButtonEditing,
    copy_icon: Icon,
    check_icon: Icon,
    copied_color: Option<ColorValue>,
    pressed_button: Option<ColorAction>,
    palette_feedback: Feedback,
    // Each opening addresses only this picker, even if native window IDs are reused.
    sample_source: PopupSourceId,
    sample_commands: PopupCommandProducer,
    sample_deadline: Option<Instant>,
    cursor_position: Point,
    window_id: Option<WindowId>,
    window_screen_position: PhysicalPosition<i32>,
    window_scale_factor: f64,
    inputs: Rc<RefCell<ColorPickerInputs>>,
    #[cfg(win32_backend)]
    text_store: Rc<dyn crate::text::editor::editing::retained::Model>,
    preserve_selection_on_next_blur: bool,
}

impl PopupContent for ColorPickerPopup {
    fn prepare(&mut self, fonts: &FontContext) -> GuiResult<()> {
        self.prepare_preview(fonts)
    }

    fn frame_request(&self) -> FrameRequest {
        FrameRequest::new(self.palette_feedback.animating(), self.sample_deadline)
            .merge(self.tooltip_frame_request())
    }

    fn admitted_frame(
        &mut self,
        now: Instant,
        _window: &Window,
        _scroll: ScrollFrame<'_>,
    ) -> PopupUpdate {
        self.advance_feedback(now);
        PopupUpdate::none()
    }

    fn on_window_opened(&mut self, window: &Window) {
        self.window_id = Some(window.id());
        self.window_scale_factor = window.scale_factor();
        self.window_screen_position = window.surface_screen_position();
    }

    fn panel_fill(&self, _appearance: Appearance) -> Color {
        self.request.style.colors.popup_fill
    }

    fn logical_size(&self) -> LogicalSize<f64> {
        LogicalSize::new(self.request.logical_width.max(1.0), self.popup_height())
    }

    fn input(&mut self, input: Input<'_>) -> PopupUpdate {
        match input {
            Input::Widget(event) => self.handle_event(event),
            Input::NativeKey { key, modifiers, .. } => {
                // The opener may already have Shift held when this window
                // first receives Tab.
                if self.modifiers != modifiers {
                    self.handle_modifiers_changed(modifiers);
                }
                self.handle_keyboard_input(key)
            }
        }
    }

    fn accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        _inputs: PopupAccessibilityInputs<'_>,
    ) -> Vec<NodeId> {
        self.accessibility_nodes(builder)
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> PopupUpdate {
        self.handle_accessibility_request(path, request)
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
        Self::render(
            self,
            canvas,
            fonts,
            width,
            height,
            caret_visible,
            paint.surface(),
        )
    }

    fn cursor_icon(&self) -> CursorIcon {
        match self.hovered_control() {
            Some(Target::Field(_)) => CursorIcon::Text,
            Some(Target::Action(_)) => CursorIcon::Pointer,
            Some(Target::Channel(_)) | None => CursorIcon::Default,
        }
    }

    fn ime_allowed(&self) -> bool {
        self.inputs.borrow().ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        self.inputs.borrow().ime_cursor_area()
    }

    fn editing(&self) -> Option<EditingContext> {
        if self.focused_target() == Some(Target::Action(ColorAction::Copy)) {
            Some(self.swatch_editing.context(true))
        } else {
            let context = self.inputs.borrow().editing()?;
            #[cfg(win32_backend)]
            let context = EditingContext {
                text_store: Some(self.text_store.clone()),
                ..context
            };
            Some(context)
        }
    }
}

// The picker's input handlers, which `input` dispatches to. Tests and the
// embedded picker call them directly.
impl ColorPickerPopup {
    /// Widget input, routed to the handler of each event the picker
    /// consumes.
    fn handle_event(&mut self, event: Event<'_>) -> PopupUpdate {
        match event {
            Event::TextDrop(drop) => self.text_drop(drop),
            Event::TextMoved(origin) => self.finish_text_move(origin),
            Event::PopupResult(result) => self.handle_result(result),
            Event::WindowFocused(active) => self.handle_focused(active),
            Event::CursorMoved { position, window } => self.handle_cursor_moved(position, window),
            Event::CursorLeft => self.handle_cursor_left(),
            Event::MouseInput {
                state,
                button,
                click_settings,
                position,
                window,
            } => self.handle_mouse_input(
                state,
                button,
                position,
                click_settings,
                window.text_drag_source(),
            ),
            Event::ModifiersChanged(modifiers) => self.handle_modifiers_changed(modifiers),
            Event::KeyboardInput(key) => self.handle_keyboard_input(key),
            Event::Edit {
                command,
                repeat,
                kill_buffer,
                ..
            } => self.handle_edit_command(command, repeat, kill_buffer),
            Event::Ime(ime) => self.handle_ime(ime),
            Event::NativeText(edit) => self.native_text(edit),
            Event::Frame { now, window, .. } => self.handle_frame(now, window),
            Event::PresentNativeText(frame) => {
                self.present_native_text(frame);
                PopupUpdate::none()
            }
            _ => PopupUpdate::none(),
        }
    }

    fn text_drop(&mut self, drop: TextDrop<'_>) -> PopupUpdate {
        if self.inputs.borrow_mut().text_drop(drop) {
            let target = self
                .inputs
                .borrow()
                .focused()
                .map(navigation::Target::Field);
            self.set_control_focus(target, false);
            self.apply_text_input_state()
        } else {
            PopupUpdate::none()
        }
    }

    fn finish_text_move(&mut self, origin: &Rc<TextDragOrigin>) -> PopupUpdate {
        if self.inputs.borrow_mut().finish_text_move(origin) {
            self.apply_text_input_state()
        } else {
            PopupUpdate::none()
        }
    }

    fn handle_frame(&mut self, now: Instant, window: &Window) -> PopupUpdate {
        // Embedded panels deliver admitted animation frames as widget events.
        let animated = self.palette_feedback.animating();
        self.advance_feedback(now);
        if self.sample_deadline.take().is_some() {
            self.window_id = Some(window.id());
            return self.request_sample();
        }
        if let Some(edit) = self.swatch_editing.frame(window, true) {
            return self.apply_swatch_edit(edit);
        }
        PopupUpdate::from(self.help.state.show_if_due(now, window) || animated)
    }

    /// Advance the palette's hover and press feedback to `now`.
    fn advance_feedback(&mut self, now: Instant) {
        self.palette_feedback.advance(now, &self.request.style);
    }

    fn handle_cursor_left(&mut self) -> PopupUpdate {
        self.cursor_position = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
        PopupUpdate::from(self.update_hover_state())
    }

    fn handle_focused(&mut self, focused: bool) -> PopupUpdate {
        if !focused {
            self.swatch_editing.blur();
            self.pressed_button = None;
            self.drag_target = None;
            let mut update = self.handle_cursor_left();
            update.redraw_popup |= self.copied_color.take().is_some();
            return update;
        }
        PopupUpdate::none()
    }

    fn handle_result(&mut self, result: &PopupResult) -> PopupUpdate {
        if let Some(PopupValue::Color(color)) = result.for_source(&self.sample_source) {
            return self.publish_color(color);
        }
        if let Some(edit) = self
            .swatch_editing
            .result(result, Some(self.current_color()))
        {
            return self.apply_swatch_edit(edit);
        }
        self.apply_editing_result(result)
    }

    fn handle_cursor_moved(&mut self, position: Point, window: &Window) -> PopupUpdate {
        let mut update = self.move_pointer(position, window.text_drag_source());
        update.redraw_popup |= self.help.state.show_if_due(Instant::now(), window);
        update
    }

    fn handle_mouse_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
        position: Option<Point>,
        click_settings: ClickSettings,
        source: Option<&dyn TextDragSource>,
    ) -> PopupUpdate {
        // A backend may coalesce motion into the button event. Apply the final
        // drag position before releasing capture, including its color result. A
        // hover-only notification may not have reached the text input engine.
        let motion = match position {
            Some(position) => self.move_pointer(position, source),
            _ => PopupUpdate::none(),
        };
        let mut update = self.pointer_button(state, button, click_settings, source);
        update.result = update.result.or(motion.result);
        update.redraw_owner |= motion.redraw_owner;
        update.redraw_popup |= motion.redraw_popup;
        update
    }

    fn handle_modifiers_changed(&mut self, modifiers: ModifiersState) -> PopupUpdate {
        self.modifiers = modifiers;
        self.swatch_editing.modifiers(modifiers);
        self.inputs.borrow_mut().handle_modifiers_changed(modifiers);
        PopupUpdate::none()
    }

    fn handle_keyboard_input(&mut self, event: &KeyEvent) -> PopupUpdate {
        // The platform's menu-key policy decides which edge opens a focused
        // field's menu: Windows acts on the Menu key's release, as
        // DefWindowProc does, so this must run before releases are ignored.
        if self.focused_target() == Some(Target::Action(ColorAction::Copy)) {
            if self.swatch_editing.menu_key(event) {
                return self.request_swatch_menu();
            }
            if let Some(edit) = self.swatch_editing.key(event, Some(self.current_color())) {
                return self.apply_swatch_edit(edit);
            }
        }
        if let Some(update) = self.open_keyboard_context_menu(event) {
            return update;
        }

        // A nested text menu can close and return keyboard targeting here before
        // Escape is released. Only its press belongs to a dismissal action; the
        // release must not dismiss this surviving parent as well.
        if event.state != ElementState::Pressed {
            return PopupUpdate::none();
        }

        // Escape belongs to the popup rather than the field's ordinary blur
        // action. Keep IME cancellation first so an in-progress composition can
        // be cancelled without also dismissing its picker or publishing a draft.
        if event.logical_key == Key::Named(NamedKey::Escape)
            && !self.inputs.borrow().has_active_preedit()
        {
            return PopupUpdate::close();
        }

        if event.logical_key == Key::Named(NamedKey::Tab)
            && !self.inputs.borrow().has_active_preedit()
        {
            return self.tab(self.modifiers.contains(ModifiersState::SHIFT));
        }
        if let Some(update) = self.control_key(event.logical_key.as_ref()) {
            return update;
        }
        if self.inputs.borrow_mut().handle_keyboard_input(event) {
            return self.apply_text_input_state();
        }

        PopupUpdate::none()
    }

    fn handle_ime(&mut self, event: Ime) -> PopupUpdate {
        if self.inputs.borrow_mut().handle_ime(event) {
            self.apply_text_input_state()
        } else {
            PopupUpdate::none()
        }
    }

    fn handle_edit_command(
        &mut self,
        command: EditCommand,
        _repeat: bool,
        kill_buffer: &KillBuffer,
    ) -> PopupUpdate {
        // Match ordinary Escape: composition cancellation gets the first key;
        // without composition the popup closes instead of merely blurring a field.
        if command == EditCommand::Cancel && !self.inputs.borrow().has_active_preedit() {
            return PopupUpdate::close();
        }

        if let EditCommand::NextField { backwards } = command
            && !self.inputs.borrow().has_active_preedit()
        {
            return self.tab(backwards);
        }
        if self.focused_target() == Some(Target::Action(ColorAction::Copy))
            && let Some(edit) = self
                .swatch_editing
                .command(command, Some(self.current_color()))
        {
            return self.apply_swatch_edit(edit);
        }
        if self
            .inputs
            .borrow_mut()
            .handle_edit_command(command, kill_buffer)
        {
            self.apply_text_input_state()
        } else {
            PopupUpdate::none()
        }
    }

    fn present_native_text(&self, frame: &NativeTextFrame) {
        self.inputs.borrow().present_native_text(frame);
    }

    fn native_text(&mut self, edit: &NativeTextEdit) -> PopupUpdate {
        if self.inputs.borrow_mut().native_text(edit) {
            self.apply_text_input_state()
        } else {
            PopupUpdate::none()
        }
    }
}

impl ColorPickerPopup {
    pub(crate) fn new(request: ColorPickerPopupRequest, producer: PopupCommandProducer) -> Self {
        let inputs = Rc::new(RefCell::new(ColorPickerInputs::new(
            ColorPickerMode::Hex,
            request.color,
            request.clipboard.clone(),
        )));
        let help = IconHelp::new(request.style.preview_tooltip.clone(), &producer);
        Self {
            swatch_editing: ColorButtonEditing::new(
                request.clipboard.clone(),
                request.labels.clipboard_menu,
                &producer,
            ),
            focus: Focus::Text,
            modifiers: ModifiersState::empty(),
            draft: PickedColor::new(request.color),
            request,
            origin: Point::default(),
            drag_target: None,
            sample_commands: producer.clone(),
            sample_source: PopupSourceId::new(),
            sample_deadline: None,
            help,
            copy_icon: Icon::from_definition(&COPY_ICON).expect("the built-in copy icon is valid"),
            check_icon: Icon::from_definition(&CHECK_ICON)
                .expect("the built-in check icon is valid"),
            copied_color: None,
            pressed_button: None,
            palette_feedback: Feedback::default(),
            editing: editing::State::new(producer),
            hovered: None,
            cursor_position: Point::new(0.0, 0.0),
            window_id: None,
            window_screen_position: PhysicalPosition::new(0, 0),
            window_scale_factor: 1.0,
            #[cfg(win32_backend)]
            text_store: Rc::new(Rc::downgrade(&inputs)),
            inputs,
            preserve_selection_on_next_blur: false,
        }
    }

    fn request_swatch_menu(&mut self) -> PopupUpdate {
        let center = self
            .geometry()
            .preview_rect(self.popup_height() as f32)
            .center();
        let edit = self
            .swatch_editing
            .request_menu(ContextMenuTrigger::Focus(center));
        self.apply_swatch_edit(edit)
    }

    fn tooltip_frame_request(&self) -> FrameRequest {
        self.help
            .state
            .frame_request()
            .merge(self.swatch_editing.frame_request())
    }

    fn prepare_preview(&mut self, fonts: &FontContext) -> GuiResult<()> {
        let height = self.popup_height() as f32;
        let rect = self.geometry().preview_rect(height);
        self.help.prepare(fonts);
        if !self.update_hover_state() {
            // Layout may move the same hovered control to a different anchor.
            self.refresh_hover_help();
        }

        // Leave the swatch visible around the glyph, including at fractional DPI.
        let inset = rect.width() * 0.2;
        let bounds = rect.with_inset((inset, inset));
        Widget::<()>::layout(&mut self.copy_icon, fonts, bounds)?;
        Widget::<()>::layout(&mut self.check_icon, fonts, bounds)
    }

    fn activate_action(&mut self, action: ColorAction) -> PopupUpdate {
        match action {
            ColorAction::Format => {
                self.inputs.borrow_mut().next_mode(self.draft);
                self.update_hover_state();
                PopupUpdate::redraw_popup()
            }
            ColorAction::Preset(preset) => {
                self.dismiss_help(action);
                self.palette_feedback
                    .activate(preset, Instant::now(), &self.request.style);
                let mut update = self.publish_color(preset.apply(self.current_color()));
                update.redraw_popup = true;
                update
            }
            ColorAction::Sample => self.request_sample(),
            ColorAction::Copy => {
                // Copy the displayed swatch even when a channel field contains an
                // incomplete edit. Its canonical hex includes alpha when needed.
                self.swatch_editing
                    .command(EditCommand::Copy, Some(self.current_color()))
                    .map_or_else(PopupUpdate::none, |edit| self.apply_swatch_edit(edit))
            }
        }
    }

    fn apply_swatch_edit(&mut self, edit: ColorButtonEdit) -> PopupUpdate {
        match edit {
            ColorButtonEdit::Copied(success) => self.finish_copy(success),
            ColorButtonEdit::Paste(color) => self.publish_color(color),
            ColorButtonEdit::Menu(redraw) => PopupUpdate::from(redraw),
        }
    }

    fn finish_copy(&mut self, success: bool) -> PopupUpdate {
        // A denied clipboard write cannot confirm a copy. A successful write
        // keeps its checkmark for this hover (or this keyboard focus), without
        // a timeout or any idle frames.
        let confirmed = success.then(|| self.current_color());
        let changed = mem::replace(&mut self.copied_color, confirmed) != confirmed;
        PopupUpdate::from(self.dismiss_help(ColorAction::Copy) || changed)
    }

    fn copy_confirmed(&self) -> bool {
        self.copied_color == Some(self.current_color())
    }

    fn request_sample(&mut self) -> PopupUpdate {
        self.dismiss_help(ColorAction::Sample);
        if let Some(owner) = self.window_id {
            if let Err(error) = self
                .sample_commands
                .pick_screen_color(owner, self.sample_source.clone())
            {
                diagnostics::report(format_args!("Cannot request screen color: {error}"));
            }
        } else {
            // Accessibility or keyboard activation can precede all pointer input
            // in an embedded editor. One frame supplies its actual native owner.
            self.sample_deadline = Some(Instant::now());
        }
        PopupUpdate::redraw_popup()
    }

    fn current_color(&self) -> ColorValue {
        self.draft.color()
    }

    fn geometry(&self) -> ColorPickerGeometry<'_> {
        ColorPickerGeometry::new(
            &self.request.style,
            self.request.logical_width as f32,
            self.inputs.borrow().mode(),
        )
        .at(self.origin)
    }

    fn popup_height(&self) -> f64 {
        self.geometry().popup_height()
    }

    fn sync_inputs_from_color(&mut self, preserve_focused: bool) -> bool {
        self.inputs
            .borrow_mut()
            .synchronize(self.draft, preserve_focused)
    }

    fn clear_text_input_focus(&mut self) -> bool {
        let preserve_selection = self.preserve_selection_on_next_blur;
        self.preserve_selection_on_next_blur = false;
        let changed = self.inputs.borrow_mut().blur(preserve_selection);
        self.sync_inputs_from_color(false) || changed
    }

    /// Make `color` the picker's, its fields following, and publish it to the
    /// owner if it changed, as pointer edits do.
    pub(crate) fn publish_color(&mut self, color: ColorValue) -> PopupUpdate {
        self.publish_draft(self.draft.with_color(color))
    }

    pub(crate) fn publish_draft(&mut self, draft: PickedColor) -> PopupUpdate {
        let previous = mem::replace(&mut self.draft, draft);
        let changed = previous.color() != draft.color();
        // The fields follow the color; the popup redraws for the change anyway.
        let drafts_changed = self.sync_inputs_from_color(false);

        if !changed {
            return PopupUpdate::from(drafts_changed || previous != draft);
        }

        PopupUpdate {
            result: Some(PopupValue::Color(self.current_color())),
            redraw_popup: true,
            redraw_owner: true,
            close: PopupClose::None,
        }
    }

    fn apply_text_input_state(&mut self) -> PopupUpdate {
        let color = self.current_color();

        let proposal = self.inputs.borrow_mut().edited_color(self.draft);
        let parsed = match proposal {
            ColorInputEdit::Unfocused => {
                return PopupUpdate::from(self.sync_inputs_from_color(false));
            }
            ColorInputEdit::Invalid => None,
            ColorInputEdit::Color(color) => Some(color),
        };

        // Publish before synchronizing other drafts, just as for pointer edits.
        // The form owns validation but never publishes through a hidden handle.
        let redraw_owner = parsed.is_some_and(|draft| {
            self.draft = draft;
            draft.color() != color
        });
        // This input event already redraws the popup unconditionally.
        let _ = self.sync_inputs_from_color(true);
        PopupUpdate {
            result: redraw_owner.then_some(PopupValue::Color(self.current_color())),
            redraw_popup: true,
            redraw_owner,
            close: PopupClose::None,
        }
    }

    fn dismiss_help(&mut self, action: ColorAction) -> bool {
        if self.hovered_control() != Some(Target::Action(action)) {
            return false;
        }
        // Keep the target hovered so a press does not immediately reopen its help.
        self.help.state.hover_started_at = None;
        self.help.state.close_tooltip()
    }

    fn hovered_control(&self) -> Option<Target> {
        match self.hovered {
            Some(Hover::Control(target)) => Some(target),
            Some(Hover::Caption { .. }) | None => None,
        }
    }

    fn update_hover_state(&mut self) -> bool {
        // A captured pointer is adjusting a color, even after it crosses a
        // different control. Opening help there would obscure the adjustment.
        let hit = if self.drag_target.is_some() {
            None
        } else {
            Hover::at(self, self.cursor_position)
        };
        let previous = mem::replace(&mut self.hovered, hit);
        if previous == hit {
            return false;
        }
        self.help.state.handle_event(Event::CursorLeft);
        let copy = Some(Hover::Control(Target::Action(ColorAction::Copy)));
        if previous == copy || hit == copy {
            self.copied_color = None;
        }
        self.refresh_hover_help();
        self.update_preset_feedback();
        true
    }

    fn refresh_hover_help(&mut self) {
        let labels = &self.request.labels;
        let (rect, text) = match self.hovered {
            Some(Hover::Control(target @ Target::Action(action))) => {
                (target.rect(self), action.label(labels))
            }
            Some(Hover::Control(
                target @ Target::Channel(channel @ (Channel::Hue | Channel::Opacity)),
            )) => (target.rect(self), channel.label(labels)),
            Some(Hover::Caption { mode, index }) => {
                let width = self.request.logical_width as f32;
                let geometry = self.geometry();
                let rect = geometry.caption_rect(index, width, geometry.popup_height() as f32);
                (rect, mode.input_label(index, labels))
            }
            // Keep the editing surfaces clear while choosing a shade or typing.
            Some(Hover::Control(
                Target::Field(_) | Target::Channel(Channel::Saturation | Channel::Brightness),
            ))
            | None => return,
        };
        self.help.set_target(rect, text);
        self.help.state.handle_event(Event::PointerPosition {
            position: self.cursor_position,
        });
    }

    fn update_preset_feedback(&mut self) {
        let hovered = match self.hovered_control() {
            Some(Target::Action(ColorAction::Preset(preset))) => Some(preset),
            _ => None,
        };
        let pressed = hovered.filter(|&i| self.pressed_button == Some(ColorAction::Preset(i)));
        self.palette_feedback
            .target(hovered, pressed, Instant::now(), &self.request.style);
    }

    /// A native text drag consumes the button release. Deriving capture from
    /// the active gesture also lets the embedded host release it at handoff.
    fn captures_pointer(&self) -> bool {
        self.drag_target.is_some()
            || self.pressed_button.is_some()
            || self.inputs.borrow().captures_pointer()
    }

    fn move_pointer(
        &mut self,
        position: Point,
        source: Option<&dyn TextDragSource>,
    ) -> PopupUpdate {
        self.cursor_position = position;
        let changed = self.update_hover_state()
            | self
                .inputs
                .borrow_mut()
                .handle_pointer(FieldPointer::Move(position), source);
        let mut update = match self.drag_target {
            Some(channel) => self.color_from_pointer(channel),
            None => PopupUpdate::none(),
        };
        update.redraw_popup |= changed;
        update
    }

    fn color_from_pointer(&mut self, channel: Channel) -> PopupUpdate {
        let geometry = self.geometry();
        let draft = geometry.color_at_point(
            self.request.logical_width as f32,
            geometry.popup_height() as f32,
            self.cursor_position,
            channel,
            self.draft,
        );
        self.publish_draft(draft)
    }

    fn pointer_button(
        &mut self,
        state: ElementState,
        button: MouseButton,
        click_settings: ClickSettings,
        source: Option<&dyn TextDragSource>,
    ) -> PopupUpdate {
        let height = self.popup_height() as f32;

        if bindings::context_menu_mouse_requested(state, button) {
            if self.geometry().hits_preview(height, self.cursor_position) {
                let edit = self
                    .swatch_editing
                    .request_menu(ContextMenuTrigger::Pointer(self.cursor_position));
                return self.apply_swatch_edit(edit);
            }
            if self.inputs.borrow().contains(self.cursor_position) {
                self.set_control_focus(None, false);
            }
            return self.interpret_context_press(state, button, click_settings);
        }

        if button != MouseButton::Left {
            return PopupUpdate::none();
        }

        match state {
            ElementState::Pressed => {
                let hit = Target::at(self, self.cursor_position);
                let focus_changed = self.set_control_focus(hit, false);
                // As with native buttons, a swatch press can be cancelled by
                // releasing outside. Its hit target stays put as the ink moves.
                self.pressed_button = match hit {
                    Some(Target::Action(action @ (ColorAction::Copy | ColorAction::Preset(_)))) => {
                        Some(action)
                    }
                    _ => None,
                };
                self.update_preset_feedback();
                // A field press must reach its text engine with the original
                // selection so a click or drag can position the caret.
                let blurred =
                    !matches!(hit, Some(Target::Field(_))) && self.clear_text_input_focus();
                let mut update = match hit {
                    Some(Target::Action(action @ (ColorAction::Copy | ColorAction::Preset(_)))) => {
                        self.dismiss_help(action);
                        PopupUpdate::redraw_popup()
                    }
                    Some(Target::Action(action)) => self.activate_action(action),
                    Some(Target::Channel(channel)) => {
                        self.drag_target = Some(channel);
                        // A press selects the color even when it lands on the current
                        // knob. Later drag events publish only actual color changes.
                        let mut update = self.color_from_pointer(channel);
                        update.redraw_owner = true;
                        update.with_result(PopupValue::Color(self.current_color()))
                    }
                    Some(Target::Field(_)) => {
                        PopupUpdate::from(self.inputs.borrow_mut().handle_pointer(
                            FieldPointer::Button {
                                position: self.cursor_position,
                                state,
                                button,
                                clicks: click_settings,
                            },
                            source,
                        ))
                    }
                    None => PopupUpdate::none(),
                };
                update.redraw_popup |= focus_changed | blurred | self.update_hover_state();
                update
            }
            ElementState::Released => {
                if let Some(action) = self.pressed_button.take() {
                    self.update_preset_feedback();
                    if self.hovered_control() == Some(Target::Action(action)) {
                        return self.activate_action(action);
                    }
                    return PopupUpdate::redraw_popup();
                }
                let changed = self.drag_target.take().is_some()
                    | self.inputs.borrow_mut().handle_pointer(
                        FieldPointer::Button {
                            position: self.cursor_position,
                            state,
                            button,
                            clicks: click_settings,
                        },
                        source,
                    );
                PopupUpdate::from(changed)
            }
        }
    }
}
