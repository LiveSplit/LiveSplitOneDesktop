//! Button interaction, accessibility, layout and painting.
//!
//! Callers supply content and style data. Palette policy and the shared style
//! vocabulary live elsewhere; callers keep mutable control state on the UI thread.

pub use crate::style_model::{ButtonColors, ButtonStyle};
use crate::{
    AccessibilityBuilder, FontContext,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    drawing::{draw_control_outline, draw_vertical_gradient_rect},
    graphics::{Canvas, Color, Point, RRect, Rect, text::TextAlign},
    input::{CursorIcon, ElementState, Key, MouseButton, NamedKey},
    platform::input::popup,
    style_model::SurfaceStyle,
    widgets::{
        Event, IconDefinition, IconParseError, IconStyle, Measure, Update, Widget,
        button::content::Content,
        text::{build_paragraph_aligned, measure_text},
    },
};
use accesskit::{Action, ActionRequest, HasPopup, Node, NodeId, Role};
use std::{cell::RefCell, rc::Rc};

mod content;

pub trait ButtonData {
    fn label(&self) -> &str;

    /// Expose the active state of a persistent choice to assistive technology.
    fn toggled(&self) -> Option<bool> {
        None
    }

    /// A preview button can expose its current setting independently from its
    /// stable action name. Called when assembling the accessibility tree.
    fn accessibility_value(&self) -> Option<String> {
        None
    }
}

pub struct ButtonEnabledHandle(Rc<RefCell<bool>>);

impl Clone for ButtonEnabledHandle {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl ButtonEnabledHandle {
    pub fn new(enabled: bool) -> Self {
        Self(Rc::new(RefCell::new(enabled)))
    }

    pub fn get(&self) -> bool {
        *self.0.borrow()
    }

    pub fn set(&self, enabled: bool) -> bool {
        let mut current = self.0.borrow_mut();

        if *current == enabled {
            return false;
        }
        *current = enabled;
        true
    }
}

#[derive(Clone, Copy, Default)]
pub struct ButtonVisualState {
    pub hovered: bool,
    pub pressed: bool,
}

impl ButtonVisualState {
    /// Match text or icon foregrounds to the button's current background role.
    pub fn text_color(self, colors: &ButtonColors, enabled: bool) -> Color {
        if !enabled {
            colors.disabled_text
        } else if self.pressed {
            colors.pressed_text
        } else if self.hovered {
            colors.hover_text
        } else {
            colors.text
        }
    }
}

#[derive(Clone, Copy)]
pub struct ButtonProps<'a> {
    pub label: &'a str,
    pub rect: Rect,
    pub state: ButtonVisualState,
    pub enabled: bool,
    pub focused: bool,
}

#[derive(Clone, Copy)]
pub struct ButtonLayout {
    rect: Rect,
}

impl ButtonLayout {
    pub fn rect(&self) -> Rect {
        self.rect
    }

    pub fn contains(&self, point: Point) -> bool {
        point.x >= self.rect.left
            && point.x <= self.rect.right
            && point.y >= self.rect.top
            && point.y <= self.rect.bottom
    }
}

#[derive(Clone, Copy, Default)]
pub struct ButtonResponse {
    pub changed: bool,
    pub clicked: bool,
}

pub struct Button<T> {
    data: T,
    style: SurfaceStyle<ButtonStyle>,
    content: Option<Content<T>>,
    layout: Option<ButtonLayout>,
    cursor_position: Point,
    enabled: bool,
    enabled_handle: Option<ButtonEnabledHandle>,
    hovered: bool,
    pressed: bool,
    focused: bool,
    focus_visible: bool,
    wrap_label: bool,
    popup: Option<HasPopup>,
    activate_on_press: bool,
}

impl<T> Button<T> {
    pub fn with_style(data: T, style: impl Into<SurfaceStyle<ButtonStyle>>) -> Self {
        Self {
            data,
            style: style.into(),
            content: None,
            layout: None,
            cursor_position: Point::new(0.0, 0.0),
            enabled: true,
            enabled_handle: None,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            wrap_label: false,
            popup: None,
            activate_on_press: false,
        }
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;

        if !enabled {
            self.hovered = false;
            self.pressed = false;
            self.focused = false;
            self.focus_visible = false;
        }

        self
    }

    pub fn with_enabled_handle(mut self, enabled_handle: ButtonEnabledHandle) -> Self {
        self.enabled_handle = Some(enabled_handle);
        self
    }

    pub fn with_content<W>(mut self, content: W) -> Self
    where
        W: Widget<T> + 'static,
    {
        self.content = Some(Content::Custom(Box::new(content)));
        self
    }

    /// Paint the entire allocated face, including the border and focus treatment.
    /// The button still owns input, accessibility and popup activation. Painted
    /// faces fill the available width and use the style's minimum height.
    pub fn with_painted_face(
        mut self,
        paint: impl FnMut(&T, &Canvas, &FontContext, ButtonProps<'_>) -> crate::GuiResult<()> + 'static,
    ) -> Self {
        self.content = Some(Content::Painted(Box::new(paint)));
        self
    }

    pub(crate) fn with_icon(
        mut self,
        definition: &'static IconDefinition,
        style: impl Fn(ButtonVisualState, bool) -> IconStyle + 'static,
    ) -> Result<Self, IconParseError> {
        self.content = Some(Content::icon(definition, style)?);
        Ok(self)
    }

    /// Wrap the current label within the measured width and grow vertically to
    /// fit it. Each line is centered; padding, enabled colors and the accessible
    /// name still come from the button. Custom content owns its own text layout.
    ///
    /// This is opt-in because unconstrained buttons retain their intrinsic width.
    /// A fixed-width action column can instead accommodate longer translations
    /// without widening neighboring controls or clipping a second line.
    pub fn wrap_label(mut self) -> Self {
        self.wrap_label = true;
        self
    }

    /// Use native context-menu gestures as well as primary press or keyboard
    /// activation. Only buttons that expose a menu opt into this behavior.
    pub fn opens_menu(mut self) -> Self {
        self.popup = Some(HasPopup::Menu);
        self
    }

    /// Expose a transient editor to assistive technology. A context-menu key
    /// keeps its ordinary meaning even when this button opens a dialog popup.
    pub(crate) fn opens_dialog(mut self) -> Self {
        self.popup = Some(HasPopup::Dialog);
        self
    }

    pub fn data(&self) -> &T {
        &self.data
    }

    /// Preserve press activation for compact inline actions whose owning row
    /// may disappear as soon as the action runs. Ordinary buttons use release.
    pub fn activate_on_press(mut self) -> Self {
        self.activate_on_press = true;
        self
    }

    pub(crate) fn set_style(&mut self, style: ButtonStyle) {
        self.style = style.into();
    }

    fn content_state(&self) -> ButtonVisualState {
        // Decorative content shares the chrome's visible highlight. Hit testing
        // and tooltips still read the actual pointer state; only painting treats
        // keyboard focus like hover so action glyphs remain visibly highlighted.
        self.visual_state()
    }

    pub(crate) fn is_enabled(&self) -> bool {
        self.enabled_handle
            .as_ref()
            .map_or(self.enabled, ButtonEnabledHandle::get)
    }

    fn sync_enabled_state(&mut self) -> bool {
        if self.is_enabled() {
            return false;
        }

        let changed = self.hovered || self.pressed || self.focused || self.focus_visible;
        self.hovered = false;
        self.pressed = false;
        self.focused = false;
        self.focus_visible = false;
        changed
    }

    pub fn visual_state(&self) -> ButtonVisualState {
        ButtonVisualState {
            hovered: self.hovered || self.focus_visible,
            pressed: self.pressed && self.hovered,
        }
    }

    pub fn style(&self) -> &ButtonStyle {
        &self.style
    }

    /// A menu grid owns its roving keyboard focus and press-to-activate policy.
    /// Reuse the ordinary control's content/layout/paint without manufacturing
    /// native input events or making every grid cell a separate tab stop.
    pub(crate) fn draw_composite(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        rect: Rect,
        hovered: bool,
        focused: bool,
    ) -> crate::GuiResult<()>
    where
        T: ButtonData + Clone,
    {
        self.hovered = hovered && self.is_enabled();
        self.focus_visible = focused && self.is_enabled();
        self.pressed = false;
        self.layout(fonts, rect)?;
        self.draw(canvas, fonts, false)
    }

    pub fn sync_hover(&mut self, layout: Option<&ButtonLayout>, point: Point) -> bool {
        let hovered = layout.is_some_and(|layout| layout.contains(point));
        let changed = self.hovered != hovered;
        self.hovered = hovered;
        changed
    }

    pub fn handle_mouse_input(
        &mut self,
        layout: Option<&ButtonLayout>,
        point: Point,
        state: ElementState,
        button: MouseButton,
    ) -> ButtonResponse {
        if self.popup == Some(HasPopup::Menu) {
            // The opening press can transfer input to the menu immediately.
            // Holding a pressed state until release would leave the owner
            // looking pressed when the popup receives that release.
            let changed = self.sync_hover(layout, point);
            return ButtonResponse {
                changed,
                clicked: self.hovered && popup::opens_context_menu(state, button, true),
            };
        }

        if button != MouseButton::Left {
            return ButtonResponse::default();
        }

        let hovered = layout.is_some_and(|layout| layout.contains(point));

        match state {
            ElementState::Pressed => {
                let changed = self.hovered != hovered || self.pressed != hovered;
                self.hovered = hovered;
                self.pressed = hovered;
                ButtonResponse {
                    changed,
                    clicked: self.activate_on_press && hovered,
                }
            }
            ElementState::Released => {
                let clicked = !self.activate_on_press && self.pressed && hovered;
                let changed = self.hovered != hovered || self.pressed;
                self.hovered = hovered;
                self.pressed = false;
                ButtonResponse { changed, clicked }
            }
        }
    }
}

impl<T> Widget<T> for Button<T>
where
    T: ButtonData + Clone,
{
    fn handle_event(&mut self, event: Event<'_>) -> Update<T> {
        let enabled = self.is_enabled();

        match event {
            Event::Focused(focused) | Event::WindowFocused(focused) => {
                if !enabled {
                    let changed =
                        self.focused || self.focus_visible || self.pressed || self.hovered;
                    self.focused = false;
                    self.focus_visible = false;
                    self.pressed = false;
                    self.hovered = false;
                    return Update::redraw_if(changed);
                }

                if !focused {
                    let changed = self.focused || self.focus_visible || self.pressed;
                    self.focused = false;
                    self.focus_visible = false;
                    self.pressed = false;
                    return Update::redraw_if(changed);
                }

                Update::none()
            }

            Event::CursorMoved { position, .. } | Event::PointerPosition { position } => {
                self.cursor_position = position;

                if !enabled {
                    let changed = self.hovered || self.pressed;
                    self.hovered = false;
                    self.pressed = false;
                    return Update::redraw_if(changed);
                }

                let layout = self.layout;
                Update::redraw_if(self.sync_hover(layout.as_ref(), position))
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
                button,
                position,
                ..
            } => {
                self.cursor_position =
                    position.unwrap_or(Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY));

                if !enabled {
                    let changed = self.hovered || self.pressed || self.focus_visible;
                    self.hovered = false;
                    self.pressed = false;
                    self.focus_visible = false;
                    return Update::redraw_if(changed);
                }

                let layout = self.layout;
                let response =
                    self.handle_mouse_input(layout.as_ref(), self.cursor_position, state, button);

                if state == ElementState::Pressed {
                    self.focused = self.hovered;
                    self.focus_visible = false;
                }

                if response.clicked {
                    self.focused = true;
                    self.focus_visible = false;
                    Update::redraw_with(self.data.clone())
                } else {
                    Update::redraw_if(response.changed || state == ElementState::Pressed)
                }
            }

            Event::KeyboardInput(event)
                if enabled
                    && self.focused
                    && event.state == ElementState::Pressed
                    && (self.popup != Some(HasPopup::Menu) || !event.repeat)
                    && is_activation_key(event.logical_key.as_ref()) =>
            {
                self.pressed = false;
                Update::redraw_with(self.data.clone())
            }

            Event::ContextMenu { .. }
                if enabled && self.focused && self.popup == Some(HasPopup::Menu) =>
            {
                Update::redraw_with(self.data.clone())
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

        if !is_accessible_rect(layout.rect()) {
            return;
        }

        let mut node = Node::new(Role::Button);
        node.set_label(self.data.label());
        if let Some(selected) = self.data.toggled() {
            node.set_toggled(accesskit::Toggled::from(selected));
        }
        if let Some(value) = self.data.accessibility_value() {
            node.set_value(value);
        }
        node.set_bounds(rect_to_accesskit(layout.rect()));

        if let Some(popup) = self.popup {
            node.set_has_popup(popup);

            if self.is_enabled() && popup == HasPopup::Menu {
                node.add_action(Action::ShowContextMenu);
            }
        }

        if self.is_enabled() {
            node.add_action(Action::Click);
            node.add_action(Action::Focus);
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
    ) -> Update<T> {
        if !self.is_enabled() {
            return Update::none();
        }

        if !path.is_empty() {
            return Update::none();
        }

        match request.action {
            Action::Click => Update::redraw_with(self.data.clone()),
            Action::ShowContextMenu if self.popup == Some(HasPopup::Menu) => {
                Update::redraw_with(self.data.clone())
            }
            Action::Focus => {
                let changed = !self.focused || !self.focus_visible;
                self.focused = true;
                self.focus_visible = true;
                self.pressed = false;
                Update::redraw_if(changed)
            }
            Action::Blur => {
                let changed = self.focused || self.focus_visible || self.pressed;
                self.focused = false;
                self.focus_visible = false;
                self.pressed = false;
                Update::redraw_if(changed)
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
        if !self.is_enabled() {
            return false;
        }

        let changed = !self.focused || !self.focus_visible;
        self.focused = true;
        self.focus_visible = true;
        self.pressed = false;
        changed
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> crate::GuiResult<Measure> {
        // Measurement consumes synchronized state; its change flag needs no redraw here.
        let _ = self.sync_enabled_state();

        let state = self.content_state();
        let enabled = self.is_enabled();

        if let Some(content) = self.content.as_mut() {
            let Some(content) = content.widget(state, enabled) else {
                return Ok(Measure {
                    width: available_width.max(self.style.min_width),
                    height: self.style.min_height,
                });
            };
            let content_width = (available_width - self.style.padding_x * 2.0).max(0.0);
            let measure = content.measure(fonts, content_width)?;
            Ok(Measure {
                width: (measure.width + self.style.padding_x * 2.0).max(self.style.min_width),
                height: (measure.height + self.style.padding_y * 2.0).max(self.style.min_height),
            })
        } else {
            Ok(measure_button_with_width(
                fonts,
                &self.style,
                self.data.label(),
                self.wrap_label.then_some(available_width),
            ))
        }
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> crate::GuiResult<()> {
        // Layout consumes synchronized state; its change flag needs no redraw here.
        let _ = self.sync_enabled_state();
        self.layout = Some(ButtonLayout { rect });

        let state = self.content_state();
        let enabled = self.is_enabled();

        if let Some(content) = self.content.as_mut().and_then(|c| c.widget(state, enabled)) {
            let content_bounds = Rect::from_xywh(
                rect.left + self.style.padding_x,
                rect.top + self.style.padding_y,
                (rect.width() - self.style.padding_x * 2.0).max(0.0),
                (rect.height() - self.style.padding_y * 2.0).max(0.0),
            );

            let measure = content.measure(fonts, content_bounds.width())?;
            let content_width = measure.width.min(content_bounds.width()).max(0.0);
            let content_height = measure.height.min(content_bounds.height()).max(0.0);

            let content_rect = Rect::from_xywh(
                content_bounds.left + ((content_bounds.width() - content_width) * 0.5).max(0.0),
                content_bounds.top + ((content_bounds.height() - content_height) * 0.5).max(0.0),
                content_width,
                content_height,
            );

            content.layout(fonts, content_rect)?;
        }

        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        _caret_visible: bool,
    ) -> crate::GuiResult<()> {
        // The current draw already consumes the synchronized enabled state.
        let _ = self.sync_enabled_state();

        if let Some(layout) = self.layout {
            let content_state = self.content_state();

            let props = ButtonProps {
                label: self.data.label(),
                rect: layout.rect(),
                state: self.visual_state(),
                enabled: self.is_enabled(),
                focused: self.focus_visible,
            };

            if let Some(Content::Painted(paint)) = &mut self.content {
                paint(&self.data, canvas, fonts, props)?;
            } else if let Some(content) = self
                .content
                .as_mut()
                .and_then(|c| c.widget(content_state, props.enabled))
            {
                self.layout = Some(draw_button_background(canvas, &self.style, props));
                content.draw(canvas, fonts, false)?;
            } else {
                self.layout = Some(draw_button_with_wrapping(
                    canvas,
                    fonts,
                    &self.style,
                    props,
                    self.wrap_label,
                ));
            }
        }

        Ok(())
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.layout.filter(|_| self.focused).map(|layout| {
            if self.focus_visible {
                layout
                    .rect()
                    .with_outset((self.style.focus_outset, self.style.focus_outset))
            } else {
                layout.rect()
            }
        })
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.is_enabled()
            && self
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

pub fn draw_button(
    canvas: &Canvas,
    fonts: &FontContext,
    style: &ButtonStyle,
    props: ButtonProps<'_>,
) -> ButtonLayout {
    draw_button_with_wrapping(canvas, fonts, style, props, false)
}

fn draw_button_with_wrapping(
    canvas: &Canvas,
    fonts: &FontContext,
    style: &ButtonStyle,
    props: ButtonProps<'_>,
    wrap_label: bool,
) -> ButtonLayout {
    let layout = draw_button_background(canvas, style, props);

    let paragraph = build_paragraph_aligned(
        fonts,
        props.label,
        style.font_size,
        style.font_families,
        props.state.text_color(&style.colors, props.enabled),
        (props.rect.width() - style.padding_x * 2.0).max(1.0),
        false,
        false,
        if wrap_label {
            TextAlign::Center
        } else {
            TextAlign::Left
        },
    );

    let text_x = props.rect.left
        + style.padding_x
        + if wrap_label {
            0.0
        } else {
            (((props.rect.width() - style.padding_x * 2.0) - paragraph.longest_line()) * 0.5)
                .max(0.0)
        };

    let text_y = props.rect.top + ((props.rect.height() - paragraph.height()) * 0.5).max(0.0);
    paragraph.paint(canvas, Point::new(text_x, text_y));

    layout
}

fn draw_button_background(
    canvas: &Canvas,
    style: &ButtonStyle,
    props: ButtonProps<'_>,
) -> ButtonLayout {
    let (fill_top, fill_bottom) = if !props.enabled {
        (
            style.colors.disabled_fill_top,
            style.colors.disabled_fill_bottom,
        )
    } else if props.state.pressed {
        (
            style.colors.pressed_fill_top,
            style.colors.pressed_fill_bottom,
        )
    } else if props.state.hovered {
        (style.colors.hover_fill_top, style.colors.hover_fill_bottom)
    } else {
        (style.colors.fill_top, style.colors.fill_bottom)
    };

    draw_vertical_gradient_rounded(
        canvas,
        props.rect,
        style.border_radius,
        fill_top,
        fill_bottom,
    );

    draw_control_outline(
        canvas,
        if props.focused {
            props
                .rect
                .with_outset((style.focus_outset, style.focus_outset))
        } else {
            props.rect
        },
        style.border_radius,
        if props.focused {
            style.focused_border_width
        } else {
            style.border_width
        },
        if props.focused {
            style.colors.focused_border
        } else {
            style.colors.border
        },
    );

    ButtonLayout { rect: props.rect }
}

fn draw_vertical_gradient_rounded(
    canvas: &Canvas,
    rect: Rect,
    radius: f32,
    top: Color,
    bottom: Color,
) {
    let save_count = canvas.save();
    canvas.clip_rrect(RRect::new_rect_xy(rect, radius, radius), true);
    draw_vertical_gradient_rect(canvas, rect, top, bottom);
    canvas.restore_to_count(save_count);
}

pub fn measure_button(fonts: &FontContext, style: &ButtonStyle, label: &str) -> Measure {
    measure_button_with_width(fonts, style, label, None)
}

fn measure_button_with_width(
    fonts: &FontContext,
    style: &ButtonStyle,
    label: &str,
    width: Option<f32>,
) -> Measure {
    let text = measure_text(
        fonts,
        label,
        style.font_size,
        style.font_families,
        width.map_or(100_000.0, |width| (width - style.padding_x * 2.0).max(1.0)),
        false,
        false,
    );

    Measure {
        width: (text.width + style.padding_x * 2.0).max(style.min_width),
        height: (text.height + style.padding_y * 2.0).max(style.min_height),
    }
}

fn is_activation_key(key: Key<&str>) -> bool {
    matches!(key, Key::Named(NamedKey::Enter) | Key::Character(" "))
}

#[cfg(test)]
mod wrapping_tests;

#[cfg(test)]
mod tests {
    use crate::{
        graphics::{surfaces, text::FontMgr},
        input::CursorIcon,
        platform::input,
        theme::Appearance,
        widgets::{RenderState, button::*},
    };

    #[derive(Clone)]
    struct Action;
    impl ButtonData for Action {
        fn label(&self) -> &str {
            "Test"
        }
    }

    #[test]
    fn menu_buttons_open_once_per_gesture_while_other_buttons_keep_primary_activation() {
        let layout = ButtonLayout {
            rect: Rect::from_wh(100.0, 30.0),
        };
        let button = || Button::with_style(Action, Appearance::Dark.button_style());
        for (mut button, is_menu) in [
            (button(), false),
            (button().opens_dialog(), false),
            (button().opens_menu(), true),
        ] {
            for mouse in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
                for point in [layout.rect.center(), Point::new(-1.0, -1.0)] {
                    for state in [ElementState::Pressed, ElementState::Released] {
                        let response =
                            button.handle_mouse_input(Some(&layout), point, state, mouse);
                        let activates = if is_menu {
                            (mouse == MouseButton::Left && state == ElementState::Pressed)
                                || input::context_menu_mouse_requested(state, mouse)
                        } else {
                            mouse == MouseButton::Left && state == ElementState::Released
                        };
                        assert_eq!(response.clicked, layout.contains(point) && activates);
                    }
                }
            }
        }
    }

    #[test]
    fn render_restores_hover_after_replacement_and_enable_changes() {
        let fonts = FontContext::new(FontMgr::new());
        let mut surface = surfaces::raster_n32_premul((160, 40)).unwrap();
        let enabled = ButtonEnabledHandle::new(true);

        let frame = RenderState {
            pointer_position: Some(Point::new(80.0, 20.0)),
            selection_active: true,
            caret_visible: false,
        };

        for _ in 0..3 {
            // No CursorMoved is sent, just as when an async completion replaces
            // Activate with Deactivate beneath a stationary mouse.
            let mut button = Button::with_style(Action, Appearance::Dark.button_style())
                .with_enabled_handle(enabled.clone());
            assert!(!button.visual_state().hovered);
            button
                .render(surface.canvas(), &fonts, 160.0, 40.0, frame)
                .unwrap();
            assert!(button.visual_state().hovered);
            assert_eq!(button.cursor_icon(), CursorIcon::Pointer);
            enabled.set(false);
            button
                .render(surface.canvas(), &fonts, 160.0, 40.0, frame)
                .unwrap();
            assert!(!button.visual_state().hovered);
            enabled.set(true);
            button
                .render(surface.canvas(), &fonts, 160.0, 40.0, frame)
                .unwrap();
            assert!(button.visual_state().hovered);
            // Leaving must clear both the highlight and the hand cursor.
            button
                .render(
                    surface.canvas(),
                    &fonts,
                    160.0,
                    40.0,
                    RenderState::default(),
                )
                .unwrap();
            assert!(!button.visual_state().hovered);
            assert_eq!(button.cursor_icon(), CursorIcon::Default);
        }
    }
}

#[cfg(test)]
mod drawing_tests {
    //! Golden-pixel check for this control's gradient painting.
    use crate::{drawing::tests, widgets::button};
    use std::io;

    #[test]
    fn vertical_gradient_matches_raster_baseline() -> io::Result<()> {
        tests::assert_gradient_pixels(
            |canvas, rect, top, bottom, _| {
                button::draw_vertical_gradient_rect(canvas, rect, top, bottom);
            },
            true,
        )
    }
}
