//! Dropdown model, widget interaction and popup request construction.
//!
//! Native handle interpretation belongs to platform/popup; the runner owns popup
//! windows and focus. Callers keep model and borrowed owner windows on the UI thread.
//! Construction captures caller-supplied styles and does not own preference policy.

pub use crate::style_model::{DropdownColors, DropdownStyle};
use crate::{
    AccessibilityBuilder, FontContext, FrameRequest, PopupCommandProducer, PopupValue, Window,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    diagnostics,
    drawing::draw_control_outline,
    graphics::{Canvas, Color, Paint, Point, Rect, paint, text::Paragraph},
    input::{CursorIcon, ElementState, MouseButton},
    list_navigation::{RowBoundary, RowDirection, adjacent_row},
    platform::input::popup,
    popup_runtime::PopupSourceId,
    style_model::SurfaceStyle,
    widgets::{
        ButtonVisualState, Event, Measure, Update, Widget,
        text::{build_paragraph, measure_text},
    },
};
use accesskit::{Action, ActionData, ActionRequest, HasPopup, Node, NodeId, Role};
use dpi::PhysicalPosition;
use std::{cell::RefCell, rc::Rc, time::Instant};

struct DropdownState {
    items: Vec<String>,
    selected: Option<usize>,
    hints: ItemHints,
}

/// Immutable advisory descriptions shared by the control and an open list.
#[derive(Clone, Default)]
pub(crate) struct ItemHints(Option<Rc<MutedOptions>>);

struct MutedOptions {
    rows: Box<[bool]>,
    description: Box<str>,
}

impl ItemHints {
    pub(crate) fn get(&self, index: usize) -> Option<&str> {
        let hints = self.0.as_ref()?;
        hints
            .rows
            .get(index)
            .copied()
            .unwrap_or(false)
            .then_some(&hints.description)
    }
}

pub struct DropdownHandle(Rc<RefCell<DropdownState>>);

impl Clone for DropdownHandle {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl DropdownHandle {
    pub fn new<I, S>(items: I, selected: Option<usize>) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let items = items.into_iter().map(Into::into).collect::<Vec<_>>();
        let selected = selected.filter(|index| *index < items.len());
        Self(Rc::new(RefCell::new(DropdownState {
            items,
            selected,
            hints: ItemHints::default(),
        })))
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.0.borrow().selected
    }

    pub fn selected_text(&self) -> Option<String> {
        let state = self.0.borrow();
        state
            .selected
            .and_then(|index| state.items.get(index).cloned())
    }

    pub fn items(&self) -> Vec<String> {
        self.0.borrow().items.clone()
    }

    /// De-emphasize the indicated options and describe them to assistive
    /// technology. They keep their normal selection and navigation behavior.
    pub fn set_muted_options(&self, description: &str, muted: impl FnMut(usize) -> bool) {
        let count = self.0.borrow().items.len();
        let rows = (0..count).map(muted).collect();
        self.0.borrow_mut().hints = ItemHints(Some(Rc::new(MutedOptions {
            rows,
            description: description.into(),
        })));
    }

    pub(crate) fn item_hints(&self) -> ItemHints {
        self.0.borrow().hints.clone()
    }

    pub fn set_selected(&self, selected: Option<usize>) -> bool {
        let mut state = self.0.borrow_mut();
        let selected = selected.filter(|index| *index < state.items.len());

        if state.selected == selected {
            return false;
        }

        state.selected = selected;
        true
    }

    pub fn set_items<I, S>(&self, items: I) -> bool
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut state = self.0.borrow_mut();
        let items = items.into_iter().map(Into::into).collect::<Vec<_>>();
        let selected = state.selected.filter(|index| *index < items.len());
        let items_changed = state.items != items;
        let changed = items_changed || state.selected != selected;
        if items_changed {
            // Hints refer to indices in the old list.
            state.hints = ItemHints::default();
        }
        state.items = items;
        state.selected = selected;
        changed
    }
}

#[derive(Clone)]
pub(crate) struct DropdownPopupRequest {
    pub style: DropdownStyle,
    pub items: Vec<String>,
    pub hints: ItemHints,
    pub selected: Option<usize>,
    pub logical_position: Point,
    pub screen_position: PhysicalPosition<i32>,
    pub logical_width: f64,
}

/// Logical bounds shared by list dropdowns and fields that open a chooser.
#[derive(Clone, Copy)]
pub struct DropdownLayout {
    rect: Rect,
    /// Space for the selected value, excluding the disclosure and its gap.
    pub value_rect: Rect,
    indicator_rect: Rect,
}

impl DropdownLayout {
    /// Reserve the trailing chevron before allocating the value's width.
    /// Reduce padding first in narrow rows so the chevron stays inside the field.
    pub fn new(rect: Rect, style: &DropdownStyle) -> Self {
        let size = style
            .indicator_size
            .min(rect.width())
            .min(rect.height())
            .max(0.0);
        let padding = style.padding_x.min(((rect.width() - size) * 0.5).max(0.0));
        let indicator_rect = Rect::from_xywh(
            rect.right - padding - size,
            rect.center_y() - size * 0.5,
            size,
            size,
        );
        let left = rect.left + padding;
        let value_rect = Rect::new(
            left,
            rect.top,
            (indicator_rect.left - style.indicator_gap).max(left),
            rect.bottom,
        );
        Self {
            rect,
            value_rect,
            indicator_rect,
        }
    }

    /// Paint the complete field around a caller-shaped value. List dropdowns and
    /// dialog launchers can differ in text shaping and popup behavior while
    /// sharing the background, outline, label placement and trailing chevron.
    pub fn draw(
        &self,
        canvas: &Canvas,
        style: &DropdownStyle,
        paragraph: &Paragraph,
        state: ButtonVisualState,
        enabled: bool,
        focus_visible: bool,
    ) {
        let fill_color = if !enabled {
            Color::TRANSPARENT
        } else if state.pressed {
            style.colors.pressed_fill
        } else if state.hovered || focus_visible {
            style.colors.hover_fill
        } else {
            style.colors.fill
        };

        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_color(fill_color);

        canvas.draw_round_rect(self.rect, style.border_radius, style.border_radius, &fill);

        draw_control_outline(
            canvas,
            self.rect,
            style.border_radius,
            if focus_visible {
                style.focused_border_width
            } else {
                style.border_width
            },
            if focus_visible {
                style.colors.focused_border
            } else {
                style.colors.border
            },
        );

        let save_count = canvas.save();
        canvas.clip_rect(self.value_rect, true);
        let text_y =
            self.value_rect.top + ((self.value_rect.height() - paragraph.height()) * 0.5).max(0.0);
        paragraph.paint(canvas, Point::new(self.value_rect.left, text_y));
        canvas.restore_to_count(save_count);

        self.draw_indicator(canvas, style, enabled);
    }

    /// Paint the chevron over the field background, clear of any value preview.
    pub fn draw_indicator(&self, canvas: &Canvas, style: &DropdownStyle, enabled: bool) {
        draw_dropdown_indicator(
            canvas,
            self.indicator_rect,
            style.indicator_stroke_width,
            if enabled {
                style.colors.indicator
            } else {
                style.colors.disabled_text
            },
        );
    }

    fn contains(&self, point: Point) -> bool {
        point.x >= self.rect.left
            && point.x <= self.rect.right
            && point.y >= self.rect.top
            && point.y <= self.rect.bottom
    }
}

pub struct Dropdown {
    handle: DropdownHandle,
    style: SurfaceStyle<DropdownStyle>,
    placeholder: String,
    accessibility_label: Option<String>,
    enabled: Option<Box<dyn Fn() -> bool>>,
    popup_source_id: PopupSourceId,
    layout: Option<DropdownLayout>,
    cursor_position: Point,
    hovered: bool,
    pressed: bool,
    focused: bool,
    focus_visible: bool,
    window_active: bool,
    pending_open: Option<Instant>,
    // Only the originating consumer owns pending requests; this handle is weak.
    popups: PopupCommandProducer,
}

impl Dropdown {
    // UI text belongs to the application, which knows the selected language.
    // Requiring a placeholder prevents new dropdowns from silently inheriting
    // English; callers may explicitly pass an empty string when appropriate.
    /// Captures the supplied style; the caller chooses its appearance.
    /// The placeholder remains caller-provided UI text; popup identity is allocated
    /// after its conversion, so caller code runs before identity allocation.
    /// Retains only a weak clone of the supplied UI-thread popup producer.
    pub fn new_with_style(
        handle: DropdownHandle,
        placeholder: impl Into<String>,
        style: impl Into<SurfaceStyle<DropdownStyle>>,
        popups: &PopupCommandProducer,
    ) -> Self {
        Self {
            handle,
            style: style.into(),
            placeholder: placeholder.into(),
            accessibility_label: None,
            enabled: None,
            popup_source_id: PopupSourceId::new(),
            layout: None,
            cursor_position: Point::new(0.0, 0.0),
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            window_active: true,
            pending_open: None,
            popups: popups.clone(),
        }
    }

    pub fn with_style(mut self, style: DropdownStyle) -> Self {
        self.style = style.into();
        self
    }

    /// Keep dependent choices visible at their usual size. Disabled controls
    /// retain their selection and leave keyboard and assistive navigation.
    pub fn with_enabled_reader(mut self, enabled: impl Fn() -> bool + 'static) -> Self {
        self.enabled = Some(Box::new(enabled));
        self
    }

    fn is_enabled(&self) -> bool {
        self.enabled.as_ref().is_none_or(|read| read())
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Name a control whose visible label is drawn by its surrounding table.
    /// The name does not add an internal caption or change control geometry.
    pub fn with_accessibility_label(mut self, label: impl Into<String>) -> Self {
        self.accessibility_label = Some(label.into());
        self
    }

    fn popup_request(&self, window: &Window) -> Option<DropdownPopupRequest> {
        let layout = self.layout?;
        let inner_position = window.surface_screen_position();
        let scale_factor = window.scale_factor();
        let logical_position = Point::new(layout.rect.left, layout.rect.bottom);

        let screen_position = PhysicalPosition::new(
            inner_position.x + (logical_position.x as f64 * scale_factor).round() as i32,
            inner_position.y + (logical_position.y as f64 * scale_factor).round() as i32,
        );

        Some(DropdownPopupRequest {
            style: self.style.clone(),
            items: self.handle.items(),
            hints: self.handle.item_hints(),
            selected: self.handle.selected_index(),
            logical_position,
            screen_position,
            logical_width: layout.rect.width() as f64,
        })
    }

    fn open_popup(&self, window: &Window) -> bool {
        let Some(request) = self.popup_request(window) else {
            return false;
        };

        match self
            .popups
            .request_dropdown_open(self.popup_source_id.clone(), window.id(), request)
        {
            Ok(()) => true,
            Err(error) => {
                diagnostics::report(format_args!("Failed to request dropdown: {error}"));
                false
            }
        }
    }

    fn move_selection(&self, direction: RowDirection) -> bool {
        let next = {
            // Navigation only needs count/selection, not a copy of every label.
            // End the read borrow before publishing through the shared model.
            let state = self.handle.0.borrow();
            adjacent_row(
                state.selected,
                state.items.len(),
                direction,
                RowBoundary::Wrap,
            )
        };

        self.handle.set_selected(next)
    }
}

#[cfg(test)]
mod tests;

impl<Message> Widget<Message> for Dropdown {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        if !self.is_enabled() {
            // A deferred keyboard opening and a returning child selection both
            // belong to the old mode. Neither may edit a disabled setting.
            let hovered = std::mem::take(&mut self.hovered);
            let blurred = <Self as Widget<Message>>::clear_focus(self);
            if let Event::WindowFocused(active) = event {
                self.window_active = active;
            }
            return Update::redraw_if(hovered || blurred);
        }
        match event {
            Event::PopupResult(result) => {
                let changed = match result.for_source(&self.popup_source_id) {
                    Some(PopupValue::Dropdown(index)) => self.handle.set_selected(Some(index)),
                    _ => false,
                };

                Update::redraw_if(changed)
            }
            Event::WindowFocused(active) => {
                if !active {
                    self.pending_open = None;
                    self.pressed = false;
                }

                let changed = self.focused && self.window_active != active;
                self.window_active = active;
                Update::redraw_if(changed)
            }
            Event::Focused(focused) => {
                let changed = self.focused != focused || (!focused && self.focus_visible);
                self.focused = focused;

                if !focused {
                    self.focus_visible = false;
                    self.pending_open = None;
                }

                self.pressed = false;
                // Opening the native dropdown can transfer focus away from this
                // widget. The popup manager closes it when focus leaves the whole
                // hierarchy; closing here would dismiss it as soon as it opens.
                Update::redraw_if(changed)
            }

            Event::CursorMoved { position, .. } | Event::PointerPosition { position } => {
                self.cursor_position = position;
                let hovered = self.layout.is_some_and(|layout| layout.contains(position));
                let changed = self.hovered != hovered;
                self.hovered = hovered;
                Update::redraw_if(changed)
            }
            Event::CursorLeft => {
                self.cursor_position = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
                let changed = self.hovered || self.pressed;
                self.hovered = false;
                self.pressed = false;
                Update::redraw_if(changed)
            }

            Event::MouseInput {
                state,
                button: MouseButton::Left,
                window,
                ..
            } => {
                let hovered = self
                    .layout
                    .is_some_and(|layout| layout.contains(self.cursor_position));

                match state {
                    ElementState::Pressed => {
                        let changed = self.hovered != hovered
                            || self.pressed != hovered
                            || self.focused != hovered
                            || self.focus_visible;
                        self.hovered = hovered;
                        self.pressed = hovered;
                        self.focused = hovered;
                        self.focus_visible = false;
                        Update::redraw_if(changed)
                    }
                    ElementState::Released => {
                        let activated = self.pressed && hovered;
                        let changed = self.hovered != hovered || self.pressed;
                        self.hovered = hovered;
                        self.pressed = false;

                        if !activated {
                            return Update::redraw_if(changed);
                        }

                        Update::redraw_if(self.open_popup(window) || changed)
                    }
                }
            }

            Event::KeyboardInput(event) if self.focused && event.state == ElementState::Pressed => {
                if popup::opens_from_button(event) && !self.handle.0.borrow().items.is_empty() {
                    self.pending_open.get_or_insert_with(Instant::now);
                    self.focus_visible = true;
                    return Update::redraw();
                }

                match popup::key_action(popup::Kind::Selection, event) {
                    popup::KeyAction::Next => {
                        Update::redraw_if(self.move_selection(RowDirection::Next))
                    }
                    popup::KeyAction::Previous => {
                        Update::redraw_if(self.move_selection(RowDirection::Previous))
                    }
                    popup::KeyAction::First => {
                        let changed = self.handle.set_selected(Some(0));
                        Update::redraw_if(changed)
                    }
                    popup::KeyAction::Last => {
                        let last = self.handle.0.borrow().items.len().checked_sub(1);
                        let changed =
                            last.is_some_and(|index| self.handle.set_selected(Some(index)));
                        Update::redraw_if(changed)
                    }
                    _ => Update::none(),
                }
            }
            Event::Frame { window, .. } if self.pending_open.take().is_some() => {
                Update::redraw_if(self.open_popup(window))
            }
            _ => Update::none(),
        }
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        let Some(layout) = self.layout else {
            return;
        };

        if !is_accessible_rect(layout.rect) {
            return;
        }

        let mut node = Node::new(Role::ComboBox);

        if let Some(label) = &self.accessibility_label {
            node.set_label(label);
        }

        {
            let state = self.handle.0.borrow();
            if let Some(hint) = state.selected.and_then(|i| state.hints.get(i)) {
                node.set_description(hint);
            }
        }
        node.set_bounds(rect_to_accesskit(layout.rect));
        node.set_has_popup(HasPopup::Listbox);
        node.set_expanded(false);
        if self.is_enabled() {
            node.add_action(Action::Focus);
            node.add_action(Action::SetValue);
        } else {
            node.set_disabled();
        }

        if let Some(value) = self.handle.selected_text() {
            node.set_value(value.as_str());
        } else if !self.placeholder.is_empty() {
            node.set_placeholder(self.placeholder.as_str());
        }

        let node_id = builder.push_node(path, node, Vec::new());

        if self.is_enabled() && self.focused {
            builder.set_focus(node_id);
        }

        nodes.push(node_id);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        if !self.is_enabled() || !path.is_empty() {
            return Update::none();
        }

        match (&request.action, &request.data) {
            (Action::Focus, _) => {
                let changed = !self.focused || !self.focus_visible || self.pressed;
                self.focused = true;
                self.focus_visible = true;
                self.pressed = false;
                Update::redraw_if(changed)
            }
            (Action::Blur, _) => {
                let changed = self.focused || self.focus_visible || self.pressed;
                self.focused = false;
                self.focus_visible = false;
                self.pressed = false;

                self.pending_open = None;

                if let Err(error) = self.popups.request_popup_close(&self.popup_source_id) {
                    diagnostics::report(format_args!("Failed to request dropdown close: {error}"));
                }

                Update::redraw_if(changed)
            }
            (Action::SetValue, Some(ActionData::Value(value))) => {
                let selected = self
                    .handle
                    .items()
                    .iter()
                    .position(|item| item == value.as_ref());
                // A select-only control must not turn an unlisted value into
                // a cleared selection. Empty values can be explicit list items.
                Update::redraw_if(selected.is_some() && self.handle.set_selected(selected))
            }
            _ => Update::none(),
        }
    }

    fn has_focus(&self) -> bool {
        self.is_enabled() && self.focused
    }

    fn clear_focus(&mut self) -> bool {
        let changed = self.focused || self.focus_visible || self.pressed;
        self.focused = false;
        self.focus_visible = false;
        self.pressed = false;
        self.pending_open = None;
        changed
    }

    fn focus_first(&mut self) -> bool {
        if !self.is_enabled() {
            return false;
        }
        let changed = !self.focused || !self.focus_visible;
        self.focused = true;
        self.focus_visible = true;
        self.pressed = false;
        changed
    }

    fn focus_last(&mut self) -> bool {
        <Self as Widget<Message>>::focus_first(self)
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> crate::GuiResult<Measure> {
        let display_text = self
            .handle
            .selected_text()
            .unwrap_or_else(|| self.placeholder.clone());

        let text = measure_text(
            fonts,
            &display_text,
            self.style.font_size,
            self.style.font_families,
            100_000.0,
            false,
            false,
        );

        let width = (text.width
            + self.style.padding_x * 2.0
            + self.style.indicator_gap
            + self.style.indicator_size)
            .max(self.style.min_width)
            .min(available_width.max(0.0));
        let height = (text.height + self.style.padding_y * 2.0).max(self.style.min_height);

        Ok(Measure { width, height })
    }

    fn frame_request(&self) -> FrameRequest {
        FrameRequest::deadline(self.pending_open)
    }

    fn layout(&mut self, _fonts: &FontContext, rect: Rect) -> crate::GuiResult<()> {
        self.layout = Some(DropdownLayout::new(rect, &self.style));
        Ok(())
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.layout
            .filter(|_| self.is_enabled() && self.focused)
            .map(|layout| layout.rect)
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        _caret_visible: bool,
    ) -> crate::GuiResult<()> {
        let Some(layout) = self.layout else {
            return Ok(());
        };

        let enabled = self.is_enabled();
        let focus_visible = enabled && self.focus_visible && self.window_active;
        let (display_text, text_color) = if let Some(text) = self.handle.selected_text() {
            let state = self.handle.0.borrow();
            let muted = state.selected.and_then(|i| state.hints.get(i)).is_some();
            (
                text,
                if muted {
                    self.style.colors.disabled_text
                } else {
                    self.style.colors.text
                },
            )
        } else {
            (self.placeholder.clone(), self.style.colors.placeholder)
        };

        let paragraph = build_paragraph(
            fonts,
            &display_text,
            self.style.font_size,
            self.style.font_families,
            if enabled {
                text_color
            } else {
                self.style.colors.disabled_text
            },
            100_000.0,
            false,
            false,
        );

        layout.draw(
            canvas,
            &self.style,
            &paragraph,
            ButtonVisualState {
                hovered: self.hovered,
                pressed: self.pressed && self.hovered,
            },
            enabled,
            focus_visible,
        );

        Ok(())
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.is_enabled()
            && self
                .layout
                .is_some_and(|layout| layout.contains(self.cursor_position))
        {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }
}

/// Paint the disclosure mark shared by selection fields and buttons that
/// open a chooser. The caller supplies the indicator box in logical points.
pub fn draw_dropdown_indicator(canvas: &Canvas, rect: Rect, stroke_width: f32, color: Color) {
    let center_x = rect.left + rect.width() * 0.5;
    let center_y = rect.top + rect.height() * 0.5;
    let half_width = rect.width() * 0.35;
    let half_height = rect.height() * 0.2;
    let mut indicator = Paint::default();
    indicator.set_anti_alias(true);
    indicator.set_style(paint::Style::Stroke);
    indicator.set_stroke_width(stroke_width);
    indicator.set_stroke_cap(paint::Cap::Round);
    indicator.set_color(color);

    canvas.draw_line(
        (center_x - half_width, center_y - half_height),
        (center_x, center_y + half_height),
        &indicator,
    );

    canvas.draw_line(
        (center_x, center_y + half_height),
        (center_x + half_width, center_y - half_height),
        &indicator,
    );
}
