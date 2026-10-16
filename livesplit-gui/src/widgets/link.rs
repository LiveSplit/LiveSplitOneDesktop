use accesskit::{Action, ActionRequest, Node, NodeId, Role};
use skia_safe::{Canvas, Color, FontMgr, Paint, Point, Rect};
use winit::{
    cursor::CursorIcon,
    event::{ElementState, MouseButton},
    keyboard::{Key, NamedKey},
};

use crate::{
    AccessibilityBuilder,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    drawing::draw_round_rect_stroke,
};

use super::{
    ButtonData, IconWidget, Widget, WidgetEvent, WidgetMeasure, WidgetUpdate,
    text::{build_paragraph, measure_text},
};

#[derive(Clone, Copy)]
pub struct LinkColors {
    pub text: Color,
    pub hover_text: Color,
    pub disabled_text: Color,
    pub focused_border: Color,
}

#[derive(Clone)]
pub struct LinkStyle {
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub border_radius: f32,
    pub focused_border_width: f32,
    pub min_width: f32,
    pub min_height: f32,
    pub font_families: &'static [&'static str],
    pub colors: LinkColors,
}

impl Default for LinkStyle {
    fn default() -> Self {
        crate::theme::link_style()
    }
}

#[derive(Clone, Copy)]
struct LinkLayout {
    rect: Rect,
}

impl LinkLayout {
    fn rect(&self) -> Rect {
        self.rect
    }

    fn contains(&self, point: Point) -> bool {
        point.x >= self.rect.left
            && point.x <= self.rect.right
            && point.y >= self.rect.top
            && point.y <= self.rect.bottom
    }
}

pub struct LinkWidget<T> {
    data: T,
    style: LinkStyle,
    icon: Option<Box<IconWidget>>,
    layout: Option<LinkLayout>,
    cursor_position: Point,
    enabled: bool,
    hovered: bool,
    pressed: bool,
    focused: bool,
    focus_visible: bool,
}

impl<T> LinkWidget<T> {
    pub fn new(data: T) -> Self {
        Self::with_style(data, LinkStyle::default())
    }

    pub fn with_style(data: T, style: LinkStyle) -> Self {
        Self {
            data,
            style,
            icon: None,
            layout: None,
            cursor_position: Point::new(0.0, 0.0),
            enabled: true,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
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

    /// Replace visible text with an icon while retaining the caller's localized
    /// action label for accessibility. Link colors also apply to the icon.
    pub fn with_icon(mut self, icon: IconWidget) -> Self {
        self.icon = Some(Box::new(icon));
        self
    }

    fn sync_disabled_state(&mut self) -> bool {
        if self.enabled {
            return false;
        }

        let changed = self.hovered || self.pressed || self.focused || self.focus_visible;
        self.hovered = false;
        self.pressed = false;
        self.focused = false;
        self.focus_visible = false;
        changed
    }

    fn sync_hover(&mut self, point: Point) -> bool {
        let hovered = self.layout.is_some_and(|layout| layout.contains(point));
        let changed = self.hovered != hovered;
        self.hovered = hovered;
        changed
    }
}

impl<T> Widget<T> for LinkWidget<T>
where
    T: ButtonData + Clone,
{
    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<T> {
        match event {
            WidgetEvent::Focused(focused) => {
                if !self.enabled {
                    return WidgetUpdate::redraw_if(self.sync_disabled_state());
                }
                if !focused {
                    let changed = self.focused || self.focus_visible || self.pressed;
                    self.focused = false;
                    self.focus_visible = false;
                    self.pressed = false;
                    return WidgetUpdate::redraw_if(changed);
                }
                WidgetUpdate::none()
            }
            WidgetEvent::CursorMoved { position, .. }
            | WidgetEvent::PointerPosition { position } => {
                self.cursor_position = position;
                if !self.enabled {
                    return WidgetUpdate::redraw_if(self.sync_disabled_state());
                }
                WidgetUpdate::redraw_if(self.sync_hover(position))
            }
            WidgetEvent::CursorLeft => {
                self.cursor_position = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
                let changed = self.hovered || self.pressed;
                self.hovered = false;
                self.pressed = false;
                WidgetUpdate::redraw_if(changed)
            }
            WidgetEvent::MouseInput { state, button, .. } => {
                if button != MouseButton::Left {
                    return WidgetUpdate::none();
                }
                if !self.enabled {
                    return WidgetUpdate::redraw_if(self.sync_disabled_state());
                }

                let hovered = self
                    .layout
                    .as_ref()
                    .is_some_and(|layout| layout.contains(self.cursor_position));

                match state {
                    ElementState::Pressed => {
                        let changed = self.hovered != hovered || self.pressed != hovered;
                        self.hovered = hovered;
                        self.pressed = hovered;
                        self.focused = hovered;
                        self.focus_visible = false;
                        WidgetUpdate::redraw_if(changed || hovered)
                    }
                    ElementState::Released => {
                        let clicked = self.pressed && hovered;
                        let changed = self.hovered != hovered || self.pressed;
                        self.hovered = hovered;
                        self.pressed = false;
                        if clicked {
                            self.focused = true;
                            self.focus_visible = false;
                            WidgetUpdate::redraw_with(self.data.clone())
                        } else {
                            WidgetUpdate::redraw_if(changed)
                        }
                    }
                }
            }
            WidgetEvent::KeyboardInput(event)
                if self.enabled
                    && self.focused
                    && event.state == ElementState::Pressed
                    && is_activation_key(event.logical_key.as_ref()) =>
            {
                self.pressed = false;
                WidgetUpdate::redraw_with(self.data.clone())
            }
            _ => WidgetUpdate::none(),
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

        let mut node = Node::new(Role::Link);
        node.set_label(self.data.label());
        node.set_bounds(rect_to_accesskit(layout.rect()));
        if self.enabled {
            node.add_action(Action::Click);
            node.add_action(Action::Focus);
        }
        let node_id = builder.push_node(path, node, Vec::new());
        if self.enabled && self.focused {
            builder.set_focus(node_id);
        }
        nodes.push(node_id);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<T> {
        if !self.enabled || !path.is_empty() {
            return WidgetUpdate::none();
        }

        match request.action {
            Action::Click => WidgetUpdate::redraw_with(self.data.clone()),
            Action::Focus => {
                let changed = !self.focused || !self.focus_visible;
                self.focused = true;
                self.focus_visible = true;
                self.pressed = false;
                WidgetUpdate::redraw_if(changed)
            }
            Action::Blur => {
                let changed = self.focused || self.focus_visible || self.pressed;
                self.focused = false;
                self.focus_visible = false;
                self.pressed = false;
                WidgetUpdate::redraw_if(changed)
            }
            _ => WidgetUpdate::none(),
        }
    }

    fn has_focus(&self) -> bool {
        self.enabled && self.focused
    }

    fn clear_focus(&mut self) -> bool {
        let changed = self.focused || self.focus_visible || self.pressed;
        self.focused = false;
        self.focus_visible = false;
        self.pressed = false;
        changed
    }

    fn focus_first(&mut self) -> bool {
        if !self.enabled {
            return false;
        }

        let changed = !self.focused || !self.focus_visible;
        self.focused = true;
        self.focus_visible = true;
        self.pressed = false;
        changed
    }

    fn focus_last(&mut self) -> bool {
        self.focus_first()
    }

    fn measure(
        &mut self,
        font_manager: &FontMgr,
        available_width: f32,
    ) -> crate::GuiResult<WidgetMeasure> {
        let _ = self.sync_disabled_state();
        if let Some(icon) = self.icon.as_mut() {
            let measure = <IconWidget as Widget<T>>::measure(
                icon,
                font_manager,
                (available_width - self.style.padding_x * 2.0).max(0.0),
            )?;
            return Ok(WidgetMeasure {
                width: (measure.width + self.style.padding_x * 2.0).max(self.style.min_width),
                height: (measure.height + self.style.padding_y * 2.0).max(self.style.min_height),
            });
        }
        let text = measure_text(
            font_manager,
            self.data.label(),
            self.style.font_size,
            self.style.font_families,
            (available_width - self.style.padding_x * 2.0).max(0.0),
            false,
            false,
        );
        Ok(WidgetMeasure {
            width: (text.width + self.style.padding_x * 2.0).max(self.style.min_width),
            height: (text.height + self.style.padding_y * 2.0).max(self.style.min_height),
        })
    }

    fn layout(&mut self, font_manager: &FontMgr, rect: Rect) -> crate::GuiResult<()> {
        let _ = self.sync_disabled_state();
        self.layout = Some(LinkLayout { rect });
        if let Some(icon) = self.icon.as_mut() {
            let width = (rect.width() - self.style.padding_x * 2.0).max(0.0);
            let height = (rect.height() - self.style.padding_y * 2.0).max(0.0);
            let measure = <IconWidget as Widget<T>>::measure(icon, font_manager, width)?;
            let side = measure.width.min(height);
            <IconWidget as Widget<T>>::layout(
                icon,
                font_manager,
                Rect::from_xywh(
                    rect.center_x() - side * 0.5,
                    rect.center_y() - side * 0.5,
                    side,
                    side,
                ),
            )?;
        }
        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        font_manager: &FontMgr,
        _caret_visible: bool,
    ) -> crate::GuiResult<()> {
        let _ = self.sync_disabled_state();

        let Some(layout) = self.layout else {
            return Ok(());
        };

        // Focus-visible should read the same way as other controls in the app,
        // so links draw the same border treatment when keyboard-focused.
        if self.enabled && self.focus_visible {
            let mut border = Paint::default();
            border.set_anti_alias(true);
            border.set_style(skia_safe::paint::Style::Stroke);
            border.set_stroke_width(self.style.focused_border_width);
            border.set_color(self.style.colors.focused_border);
            draw_round_rect_stroke(
                canvas,
                layout.rect(),
                self.style.border_radius,
                self.style.focused_border_width,
                &border,
            );
        }

        let text_color = if !self.enabled {
            self.style.colors.disabled_text
        } else if self.hovered {
            self.style.colors.hover_text
        } else {
            self.style.colors.text
        };

        if let Some(icon) = self.icon.as_mut() {
            // Recolor the cached paths rather than rebuilding the icon on hover.
            icon.set_color(text_color);
            return <IconWidget as Widget<T>>::draw(icon, canvas, font_manager, false);
        }

        let paragraph = build_paragraph(
            font_manager,
            self.data.label(),
            self.style.font_size,
            self.style.font_families,
            text_color,
            (layout.rect().width() - self.style.padding_x * 2.0).max(1.0),
            false,
            false,
        );

        let text_x = layout.rect().left + self.style.padding_x;
        let text_y =
            layout.rect().top + ((layout.rect().height() - paragraph.height()) * 0.5).max(0.0);
        paragraph.paint(canvas, Point::new(text_x, text_y));

        if self.enabled && self.hovered {
            let mut underline = Paint::default();
            // Match the textbox caret policy: snap the underline to integer
            // coordinates and draw it as a 1 px fill, which avoids the soft
            // fractional antialiasing that made hovered links look blurry.
            underline.set_anti_alias(false);
            underline.set_style(skia_safe::paint::Style::Fill);
            underline.set_color(text_color);

            let underline_y = (text_y + paragraph.height() - 1.0)
                .min(layout.rect().bottom - self.style.padding_y)
                .max(layout.rect().top + self.style.padding_y);
            let underline_end_x = (text_x + paragraph.longest_line())
                .min(layout.rect().right - self.style.padding_x)
                .max(text_x);

            if underline_end_x > text_x {
                let underline_left = text_x.round();
                let underline_top = underline_y.round();
                let underline_width = (underline_end_x.round() - underline_left).max(1.0);
                canvas.draw_rect(
                    Rect::from_xywh(underline_left, underline_top, underline_width, 1.0),
                    &underline,
                );
            }
        }

        Ok(())
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.layout
            .filter(|_| self.focused)
            .map(|layout| layout.rect())
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.enabled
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

fn is_activation_key(key: Key<&str>) -> bool {
    matches!(key, Key::Named(NamedKey::Enter) | Key::Character(" "))
}
