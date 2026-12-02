//! Compact picker widget, UI-thread model handle and popup request construction.
//!
//! Popup editing content and native window lifecycles live elsewhere. Callers keep
//! model and borrowed owner windows on the UI thread; platform/window/popup interprets handles.
//! Construction captures caller-supplied styles and does not own preference policy.
//! Windowless color values/conversions live below the widget and retain their public
//! re-exports here; shared checkerboard painting belongs to drawing primitives.

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, PopupValue, TextClipboard,
    Window,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    diagnostics,
    graphics::{
        Canvas, Paint, Point, RRect, Rect,
        drawing::{draw_checkerboard, draw_control_outline},
    },
    host::window::anchor::RectAnchor,
    interaction::{
        bindings,
        events::{CursorIcon, ElementState, MouseButton},
    },
    widgets::{
        ButtonVisualState, Event, Measure, OverlayProducer, Update, Widget,
        overlays::anchored::AnchoredPopup,
    },
};
pub use crate::{
    appearance::styles::{ColorPickerColors, ColorPickerStyle},
    graphics::color::editing::{
        ColorValue, PREDEFINED_COLORS, PickedColor, PresetColor, format_hex, hsv_to_rgb, parse_hex,
        rgb_to_hsv,
    },
};
use accesskit::{Action, ActionRequest, HasPopup, Node, NodeId, Role};
use std::{cell::RefCell, rc::Rc, time::Instant};

mod clipboard;
pub use clipboard::{ColorButtonEdit, ColorButtonEditing, ColorMenuLabels};

struct ColorPickerLayout {
    rect: Rect,
}

impl ColorPickerLayout {
    fn contains(&self, point: Point) -> bool {
        self.rect.contains_point_inclusive(point)
    }
}

struct ColorPickerState {
    color: ColorValue,
}

pub struct ColorPickerHandle(Rc<RefCell<ColorPickerState>>);

impl Clone for ColorPickerHandle {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl ColorPickerHandle {
    pub fn new(color: ColorValue) -> Self {
        Self(Rc::new(RefCell::new(ColorPickerState { color })))
    }

    pub fn get(&self) -> ColorValue {
        self.0.borrow().color
    }

    pub fn set(&self, color: ColorValue) -> bool {
        let mut state = self.0.borrow_mut();

        if state.color == color {
            return false;
        }

        state.color = color;
        true
    }
}

/// Localized names indexed by the same identities that supply the swatch colors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetNames([String; PresetColor::ALL.len()]);

impl PresetNames {
    pub fn new(mut name: impl FnMut(PresetColor) -> String) -> Self {
        Self(std::array::from_fn(|i| name(PresetColor::ALL[i])))
    }

    pub fn get(&self, color: PresetColor) -> &str {
        &self.0[color as usize]
    }
}

/// Localized names shared by hover tooltips and assistive technology. Field
/// names expand the visible abbreviations, including A (alpha) and V (value).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColorPickerLabels {
    pub presets: PresetNames,
    pub red: String,
    pub green: String,
    pub blue: String,
    pub hue: String,
    pub saturation: String,
    pub brightness: String,
    pub opacity: String,
    pub alpha: String,
    pub value: String,
    pub hex: String,
    /// Corrections for invalid drafts, resolved by the caller in the same
    /// language as the channel names. Percentages also cover opacity.
    pub invalid_hex: String,
    pub invalid_rgb: String,
    pub invalid_hue: String,
    pub invalid_percentage: String,
    /// The button switching between RGB, HSV and hex fields.
    pub format: String,
    /// Accessible name of the screen color sampler.
    pub eyedropper: String,
    /// Tooltip and accessible name of the preview swatch.
    pub copy_color: String,
    pub clipboard_menu: ColorMenuLabels,
    /// Announced after the clipboard accepts the current swatch.
    pub color_copied: String,
    /// Clear opacity while keeping the current hue and RGB.
    pub transparent: String,
}

#[cfg(any(test, feature = "test-support"))]
impl ColorPickerLabels {
    /// Labels for tests that do not localize.
    pub fn for_tests() -> Self {
        Self {
            presets: PresetNames::new(|color| format!("fixture.preset.{color:?}")),
            red: "fixture.red".to_owned(),
            green: "fixture.green".to_owned(),
            blue: "fixture.blue".to_owned(),
            hue: "fixture.hue".to_owned(),
            saturation: "fixture.saturation".to_owned(),
            brightness: "fixture.brightness".to_owned(),
            opacity: "fixture.opacity".to_owned(),
            alpha: "fixture.alpha".to_owned(),
            value: "fixture.value".to_owned(),
            hex: "fixture.hex".to_owned(),
            invalid_hex: "fixture.invalid_hex".to_owned(),
            invalid_rgb: "fixture.invalid_rgb".to_owned(),
            invalid_hue: "fixture.invalid_hue".to_owned(),
            invalid_percentage: "fixture.invalid_percentage".to_owned(),
            format: "fixture.format".to_owned(),
            eyedropper: "fixture.eyedropper".to_owned(),
            copy_color: "fixture.copy_color".to_owned(),
            clipboard_menu: ColorMenuLabels {
                copy: "fixture.copy",
                paste: "fixture.paste",
            },
            color_copied: "fixture.color_copied".to_owned(),
            transparent: "fixture.transparent".to_owned(),
        }
    }
}

#[derive(Clone)]
pub(crate) struct ColorPickerPopupRequest {
    pub clipboard: TextClipboard,
    pub color: ColorValue,
    pub style: ColorPickerStyle,
    /// Shared with the widget, which opens a request with them every time.
    pub labels: Rc<ColorPickerLabels>,
    pub logical_width: f64,
}

pub struct ColorPicker {
    handle: ColorPickerHandle,
    style: ColorPickerStyle,
    popup: AnchoredPopup,
    layout: Option<ColorPickerLayout>,
    cursor_position: Point,
    hovered: bool,
    pressed: bool,
    focused: bool,
    focus_visible: bool,
    pending_open: Option<Instant>,
    accessible_label: String,
    labels: Rc<ColorPickerLabels>,
    editing: ColorButtonEditing,
}

impl ColorPicker {
    // Require an application-supplied label, just as for visible widget text:
    // a screen reader must not receive a hard-coded English fallback.
    /// Captures the supplied style; the caller chooses its appearance.
    /// The caller supplies localized label text. The constructor does not itself
    /// read or change the shared, live color model; label conversion may run caller code.
    /// Popup identity is allocated before that conversion, which runs last.
    /// Nested picker content uses the supplied weak UI-thread popup producer.
    /// `labels` name the popup's controls for assistive technology.
    pub(crate) fn with_overlay_style(
        handle: ColorPickerHandle,
        accessible_label: impl Into<String>,
        labels: Rc<ColorPickerLabels>,
        style: ColorPickerStyle,
        popups: &OverlayProducer,
    ) -> Self {
        Self {
            handle,
            style,
            popup: AnchoredPopup::observed(popups),
            layout: None,
            cursor_position: Point::new(0.0, 0.0),
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            pending_open: None,
            editing: ColorButtonEditing::new(
                TextClipboard::default(),
                labels.clipboard_menu,
                popups,
            ),
            accessible_label: accessible_label.into(),
            labels,
        }
    }

    /// Keep text copied from a channel field available after the popup closes.
    pub fn with_text_clipboard(mut self, clipboard: TextClipboard) -> Self {
        self.editing.clipboard = clipboard;
        self
    }

    pub fn with_style(mut self, style: ColorPickerStyle) -> Self {
        self.style = style;
        self
    }

    pub fn with_accessible_label(mut self, label: impl Into<String>) -> Self {
        self.accessible_label = label.into();
        self
    }

    fn apply_edit<M>(&self, edit: ColorButtonEdit) -> Update<M> {
        match edit {
            ColorButtonEdit::Paste(color) => Update::redraw_if(self.handle.set(color)),
            ColorButtonEdit::Menu(changed) => Update::redraw_if(changed),
            ColorButtonEdit::Copied(_) => Update::none(),
        }
    }

    fn open_popup(&mut self, window: &Window) -> bool {
        let Some(layout) = &self.layout else {
            return false;
        };
        let request = ColorPickerPopupRequest {
            clipboard: self.editing.clipboard.clone(),
            color: self.handle.get(),
            style: self.style.clone(),
            labels: self.labels.clone(),
            logical_width: f64::from(self.style.popup_width),
        };
        self.popup.open(layout.rect, |source, commands| {
            commands
                .request_color_open(
                    source,
                    window.id(),
                    RectAnchor::editor(
                        layout.rect,
                        window.surface_screen_position(),
                        window.scale_factor(),
                    ),
                    self.style.popup_border_radius,
                    request,
                )
                .inspect_err(|error| {
                    diagnostics::report(format_args!("Failed to request color picker: {error}"))
                })
                .is_ok()
        })
    }
}

impl<Message> Widget<Message> for ColorPicker {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        if let Some(edit) = self.editing.event(
            &event,
            self.focused,
            self.layout.as_ref().map_or_else(Rect::default, |l| l.rect),
            || Some(self.handle.get()),
        ) {
            return self.apply_edit(edit);
        }
        match event {
            Event::PopupResult(result) => {
                let changed = match result.for_source(&self.popup.source) {
                    Some(PopupValue::Color(color)) => self.handle.set(color),
                    _ => false,
                };

                Update::redraw_if(changed)
            }
            // Activation must not grant keyboard focus to an untouched control.
            Event::WindowFocused(true) => Update::none(),
            Event::Focused(focused) | Event::WindowFocused(focused) => {
                let changed =
                    self.focused != focused || (!focused && (self.focus_visible || self.pressed));
                self.focused = focused;

                if !focused {
                    self.focus_visible = false;
                    self.pressed = false;
                    self.pending_open = None;
                }

                Update::redraw_if(changed)
            }

            Event::CursorMoved { position, .. } | Event::PointerPosition { position } => {
                self.cursor_position = position;
                let hovered = self
                    .layout
                    .as_ref()
                    .is_some_and(|layout| layout.contains(position));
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
                    .as_ref()
                    .is_some_and(|layout| layout.contains(self.cursor_position));

                match state {
                    ElementState::Pressed => {
                        let changed = self.hovered != hovered
                            || self.pressed != hovered
                            || self.focused != hovered
                            || self.focus_visible;
                        self.hovered = hovered;
                        self.pressed = hovered;
                        if !hovered {
                            self.editing.blur();
                        }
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
            Event::KeyboardInput(key) if self.focused && bindings::button_activation(key) => {
                if key.repeat {
                    return Update::none().handled_key();
                }
                self.pending_open.get_or_insert_with(Instant::now);
                Update::redraw().handled_key()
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
        let Some(layout) = self.layout.as_ref() else {
            return;
        };

        if !is_accessible_rect(layout.rect) {
            return;
        }

        let mut node = Node::new(Role::ColorWell);
        node.set_bounds(rect_to_accesskit(layout.rect));
        node.set_has_popup(HasPopup::Dialog);
        node.set_expanded(self.popup.expanded());
        node.set_value(self.handle.get().to_string());
        node.set_label(self.accessible_label.as_str());
        ColorButtonEditing::describe(&mut node);
        node.add_action(Action::Expand);
        node.add_action(Action::Collapse);
        node.add_action(Action::Click);
        node.add_action(Action::Focus);

        let node_id = builder.push_node(path, node, Vec::new());

        if self.focused {
            builder.set_focus(node_id);
        }

        nodes.push(node_id);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        if !path.is_empty() {
            return Update::none();
        }

        if let Some(layout) = &self.layout
            && let Some(edit) = self.editing.accessibility(request, layout.rect)
        {
            return self.apply_edit(edit);
        }
        match request.action {
            Action::Click | Action::Expand => {
                if self.popup.expanded() || self.pending_open.is_some() {
                    return Update::none();
                }
                self.focused = true;
                self.focus_visible = true;
                self.pending_open.get_or_insert_with(Instant::now);
                Update::redraw()
            }
            Action::Collapse => {
                // A request can still be waiting for the frame that supplies
                // the owner window. Cancel it even if no popup exists yet.
                let pending = self.pending_open.take().is_some();
                Update::redraw_if(self.popup.close() || pending)
            }
            Action::Focus => {
                let changed = !self.focused || !self.focus_visible;
                self.focused = true;
                self.focus_visible = true;
                self.pressed = false;
                Update::redraw_if(changed)
            }
            Action::Blur => {
                self.editing.blur();
                let changed = self.focused || self.focus_visible || self.pressed;
                self.focused = false;
                self.pending_open = None;
                self.focus_visible = false;
                self.pressed = false;
                Update::redraw_if(changed)
            }
            _ => Update::none(),
        }
    }

    // Key and accessibility actions have no window borrow. The next frame
    // supplies the correct owner, including when this picker is inside a panel.
    fn frame_request(&self) -> FrameRequest {
        FrameRequest::deadline(self.pending_open).merge(self.editing.frame_request())
    }

    fn has_focus(&self) -> bool {
        self.focused
    }

    fn editing(&self) -> Option<EditingContext> {
        self.focused.then(|| self.editing.context(true))
    }

    fn clear_focus(&mut self) -> bool {
        self.editing.blur();
        let changed = self.focused || self.focus_visible || self.pressed;
        self.focused = false;
        self.pending_open = None;
        self.focus_visible = false;
        self.pressed = false;
        changed
    }

    fn focus_first(&mut self) -> bool {
        let changed = !self.focused || !self.focus_visible;
        self.focused = true;
        self.focus_visible = true;
        self.pressed = false;
        changed
    }

    fn focus_last(&mut self) -> bool {
        let changed = !self.focused || !self.focus_visible;
        self.focused = true;
        self.focus_visible = true;
        self.pressed = false;
        changed
    }

    fn measure(&mut self, _fonts: &FontContext, available_width: f32) -> crate::GuiResult<Measure> {
        Ok(Measure {
            width: self.style.button_width.min(available_width.max(0.0)),
            height: self.style.button_height,
        })
    }

    fn layout(&mut self, _fonts: &FontContext, rect: Rect) -> crate::GuiResult<()> {
        self.popup.layout(rect);
        self.layout = Some(ColorPickerLayout { rect });
        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        _fonts: &FontContext,
        _caret_visible: bool,
    ) -> crate::GuiResult<()> {
        let Some(layout) = self.layout.as_ref() else {
            return Ok(());
        };

        draw_color_button(
            canvas,
            layout.rect,
            self.handle.get(),
            &self.style,
            ButtonVisualState {
                hovered: self.hovered,
                pressed: self.pressed && self.hovered,
            },
            self.focus_visible,
        );
        Ok(())
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.layout
            .as_ref()
            .filter(|_| self.focused)
            .map(|layout| layout.rect)
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self
            .layout
            .as_ref()
            .is_some_and(|layout| layout.contains(self.cursor_position))
        {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }
}

/// Draw a single authored color as a full picker button, including transparency
/// and the current pointer or keyboard focus treatment.
pub fn draw_color_button(
    canvas: &Canvas,
    bounds: Rect,
    color: ColorValue,
    style: &ColorPickerStyle,
    state: ButtonVisualState,
    focused: bool,
) {
    let rect = draw_swatch_frame(canvas, bounds, style, state, focused);
    draw_color_swatch(canvas, rect, style.button_inner_radius(), color, style);
}

/// Paint the color button's outer outline and state-dependent border. The
/// returned interior is inset from the snapped outer bounds, so every fill
/// meets the same rounded frame even when its layout is fractional.
pub fn draw_swatch_frame(
    canvas: &Canvas,
    rect: Rect,
    style: &ColorPickerStyle,
    state: ButtonVisualState,
    focused: bool,
) -> Rect {
    let outer_rect = snap_rect(rect);
    let border_color = if state.pressed {
        style.colors.button_pressed_border
    } else if focused {
        style.colors.button_focus_border
    } else if state.hovered {
        style.colors.button_hover_border
    } else {
        style.colors.button_border
    };

    // A one-point keyline outside the border separates light swatches from
    // light surfaces and dark swatches from dark surfaces.
    const OUTLINE: f32 = 1.0;
    draw_control_outline(
        canvas,
        outer_rect.with_outset((OUTLINE, OUTLINE)),
        style.button_border_radius + OUTLINE,
        OUTLINE,
        style.colors.button_outline,
    );

    let mut border = Paint::default();
    border.set_anti_alias(true);
    border.set_color(border_color);

    canvas.draw_round_rect(
        outer_rect,
        style.button_border_radius,
        style.button_border_radius,
        &border,
    );

    Rect::from_xywh(
        outer_rect.left + style.button_border_width,
        outer_rect.top + style.button_border_width,
        (outer_rect.width() - style.button_border_width * 2.0).max(0.0),
        (outer_rect.height() - style.button_border_width * 2.0).max(0.0),
    )
}

/// Paint the authored color over a checkerboard when it has transparency.
/// The caller supplies the swatch interior and paints the button's own chrome.
pub fn draw_color_swatch(
    canvas: &Canvas,
    rect: Rect,
    radius: f32,
    color: ColorValue,
    style: &ColorPickerStyle,
) {
    draw_swatch_content(canvas, rect, radius, style, color.a < 1.0, || {
        let mut fill = Paint::default();
        fill.set_color(color.to_color());
        canvas.draw_rect(rect, &fill);
    });
}

/// Clip a preview and its transparency checkerboard together. Painters fill
/// the supplied rect; applying the antialiased edge only once keeps translucent
/// stops, flat colors and images flush with the same rounded frame.
pub fn draw_swatch_content<T>(
    canvas: &Canvas,
    rect: Rect,
    radius: f32,
    style: &ColorPickerStyle,
    show_checkerboard: bool,
    draw: impl FnOnce() -> T,
) -> T {
    let save = canvas.save();
    canvas.clip_rrect(RRect::new_rect_xy(rect, radius, radius), true);
    if show_checkerboard {
        draw_checkerboard(
            canvas,
            rect,
            style.checker_size,
            style.colors.checker_light,
            style.colors.checker_dark,
        );
    }
    let result = draw();
    canvas.restore_to_count(save);
    result
}

fn snap_rect(rect: Rect) -> Rect {
    Rect::from_ltrb(
        rect.left.round(),
        rect.top.round(),
        rect.right.round(),
        rect.bottom.round(),
    )
}

#[cfg(test)]
mod tests;
