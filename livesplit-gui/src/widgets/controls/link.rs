//! Link interaction, accessibility, layout and painting.
//!
//! Callers supply content and style data. Palette policy and the shared style
//! vocabulary live elsewhere; callers keep mutable control state on the UI thread.

pub use crate::appearance::styles::{LinkColors, LinkStyle};
use crate::{
    AccessibilityBuilder, FontContext, RichClipboard,
    accessibility::{action_node, is_accessible_rect, rect_to_accesskit},
    graphics::{
        Canvas, Image, Paint, Point, RRect, Rect, Sampling, drawing::draw_control_outline, paint,
    },
    interaction::events::{CursorIcon, ElementState, Key, MouseButton, NamedKey},
    widgets::{
        ButtonData, ContextMenuTrigger, Event, Icon, LinkMenuLabels, Measure, OverlayProducer,
        Update, Widget,
        content::typography::{build_paragraph, measure_text},
        overlays::link_menu::{Choice, Destination, Menu},
    },
};
use accesskit::{Action, ActionRequest, NodeId};
use std::rc::Rc;

#[derive(Clone, Copy)]
struct LinkLayout {
    rect: Rect,
}

impl LinkLayout {
    fn rect(&self) -> Rect {
        self.rect
    }

    fn contains(&self, point: Point) -> bool {
        self.rect.contains_point_inclusive(point)
    }
}

enum Visual {
    Text,
    Icon(Box<Icon>),
    Portrait {
        diameter: f32,
        gap: f32,
        image: Box<dyn Fn() -> Option<Image>>,
    },
}

pub struct Link<T> {
    data: T,
    destination: Option<Box<(Rc<str>, Menu<()>)>>,
    style: LinkStyle,
    visual: Visual,
    layout: Option<LinkLayout>,
    cursor_position: Point,
    enabled: bool,
    hovered: bool,
    pressed: bool,
    focused: bool,
    focus_visible: bool,
}

impl<T> Link<T> {
    /// Read the interaction state for a caller that paints rich link content.
    /// Hover decoration can use this without duplicating pointer/focus policy.
    pub fn is_hovered(&self) -> bool {
        self.enabled && self.hovered
    }

    /// Paint only the keyboard focus outline at caller-supplied control bounds.
    /// Rich text calls this once per padded fragment, so wrapped links keep
    /// the ordinary link's shape and focus-visible policy without outlining the
    /// unrelated text inside their combined bounding rectangle. This does not
    /// draw content, change focus, or reshape text. The supplied bounds include
    /// the link padding; nothing is painted without keyboard-visible focus.
    pub(crate) fn draw_focus(&self, canvas: &Canvas, rect: Rect) {
        if self.enabled && self.focus_visible {
            draw_control_outline(
                canvas,
                rect,
                self.style.border_radius,
                self.style.focused_border_width,
                self.style.colors.focused_border,
            );
        }
    }

    pub fn with_style(data: T, style: LinkStyle) -> Self {
        Self {
            data,
            destination: None,
            style,
            visual: Visual::Text,
            layout: None,
            cursor_position: Point::new(0.0, 0.0),
            enabled: true,
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
        }
    }

    pub(crate) fn data(&self) -> &T {
        &self.data
    }

    /// Give a navigable link an address to copy. A link-styled local command
    /// such as Retry has no destination and keeps its ordinary activation.
    pub(crate) fn with_overlay_destination(
        mut self,
        address: impl Into<Rc<str>>,
        labels: LinkMenuLabels,
        popups: &OverlayProducer,
        clipboard: RichClipboard,
    ) -> Self {
        self.destination = Some(Box::new((
            address.into(),
            Menu::new(labels, popups, clipboard),
        )));
        self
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
    pub fn with_icon(mut self, icon: Icon) -> Self {
        self.visual = Visual::Icon(Box::new(icon));
        self
    }

    /// Center a circular portrait above the label. The lookup returns a shared
    /// raster handle and must never start IO. Reserving its slot while loading
    /// keeps links under the pointer stable, including when a download fails.
    pub fn with_portrait(
        mut self,
        diameter: f32,
        gap: f32,
        image: impl Fn() -> Option<Image> + 'static,
    ) -> Self {
        self.visual = Visual::Portrait {
            diameter,
            gap,
            image: Box::new(image),
        };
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

impl<T> Widget<T> for Link<T>
where
    T: ButtonData + Clone,
{
    fn handle_event(&mut self, event: Event<'_>) -> Update<T> {
        if self.enabled
            && let Some((address, menu)) = self.destination.as_deref_mut()
        {
            if let Event::PopupResult(result) = &event {
                if let Some(Choice::Open(())) = menu.finish(result) {
                    return Update::with_message(self.data.clone());
                }
            } else if let Some(layout) = self.layout
                && let Some((window, trigger)) = ContextMenuTrigger::from_event(
                    &event,
                    |p| layout.contains(p),
                    || self.focused.then_some(layout.rect),
                )
            {
                let opened = menu.open(
                    window,
                    trigger,
                    Some(Destination {
                        address: address.clone(),
                        activation: (),
                    }),
                    None,
                );
                if opened && matches!(trigger, ContextMenuTrigger::Pointer(_)) {
                    self.focused = true;
                    self.focus_visible = false;
                    self.pressed = false;
                }
                return Update::redraw_if(opened);
            }
        }

        match event {
            Event::Focused(focused) | Event::WindowFocused(focused) => {
                if !self.enabled {
                    return Update::redraw_if(self.sync_disabled_state());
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

                if !self.enabled {
                    return Update::redraw_if(self.sync_disabled_state());
                }

                Update::redraw_if(self.sync_hover(position))
            }
            Event::CursorLeft => {
                self.cursor_position = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
                let changed = self.hovered || self.pressed;
                self.hovered = false;
                self.pressed = false;
                Update::redraw_if(changed)
            }
            Event::MouseInput { state, button, .. } => {
                if button != MouseButton::Left {
                    return Update::none();
                }

                if !self.enabled {
                    return Update::redraw_if(self.sync_disabled_state());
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
                        Update::redraw_if(changed || hovered)
                    }
                    ElementState::Released => {
                        let clicked = self.pressed && hovered;
                        let changed = self.hovered != hovered || self.pressed;
                        self.hovered = hovered;
                        self.pressed = false;

                        if clicked {
                            self.focused = true;
                            self.focus_visible = false;
                            Update::redraw_with(self.data.clone())
                        } else {
                            Update::redraw_if(changed)
                        }
                    }
                }
            }

            Event::KeyboardInput(event)
                if self.enabled
                    && self.focused
                    && event.state == ElementState::Pressed
                    && is_activation_key(event.logical_key.as_ref()) =>
            {
                self.pressed = false;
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

        // Standalone links own their Open/Copy destination. Embedded links share
        // the document's menu and carry the resolved address in their action.
        let url = self
            .destination
            .as_deref()
            .map(|(url, _)| url.as_ref())
            .or_else(|| self.data.link_url());
        let mut node = action_node(self.data.label(), url);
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
    ) -> Update<T> {
        if !self.enabled || !path.is_empty() {
            return Update::none();
        }

        match request.action {
            Action::Click => Update::redraw_with(self.data.clone()),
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

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> crate::GuiResult<Measure> {
        // Measurement consumes synchronized state; its change flag needs no redraw here.
        let _ = self.sync_disabled_state();

        if let Visual::Icon(icon) = &mut self.visual {
            let measure = <Icon as Widget<T>>::measure(
                icon,
                fonts,
                (available_width - self.style.padding_x * 2.0).max(0.0),
            )?;
            return Ok(Measure {
                width: (measure.width + self.style.padding_x * 2.0).max(self.style.min_width),
                height: (measure.height + self.style.padding_y * 2.0).max(self.style.min_height),
            });
        }

        let text = measure_text(
            fonts,
            self.data.label(),
            self.style.font_size,
            self.style.font_families,
            (available_width - self.style.padding_x * 2.0).max(0.0),
            false,
            false,
        );

        let (width, height) = match self.visual {
            Visual::Portrait { diameter, gap, .. } => {
                (text.width.max(diameter), text.height + diameter + gap)
            }
            _ => (text.width, text.height),
        };
        Ok(Measure {
            width: (width + self.style.padding_x * 2.0).max(self.style.min_width),
            height: (height + self.style.padding_y * 2.0).max(self.style.min_height),
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> crate::GuiResult<()> {
        // Layout consumes synchronized state; its change flag needs no redraw here.
        let _ = self.sync_disabled_state();
        self.layout = Some(LinkLayout { rect });

        if let Visual::Icon(icon) = &mut self.visual {
            let width = (rect.width() - self.style.padding_x * 2.0).max(0.0);
            let height = (rect.height() - self.style.padding_y * 2.0).max(0.0);
            let measure = <Icon as Widget<T>>::measure(icon, fonts, width)?;
            let side = measure.width.min(height);
            <Icon as Widget<T>>::layout(
                icon,
                fonts,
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
        fonts: &FontContext,
        _caret_visible: bool,
    ) -> crate::GuiResult<()> {
        // The current draw already consumes the synchronized disabled state.
        let _ = self.sync_disabled_state();

        let Some(layout) = self.layout else {
            return Ok(());
        };

        self.draw_focus(canvas, layout.rect());

        let text_color = if !self.enabled {
            self.style.colors.disabled_text
        } else if self.hovered || (matches!(self.visual, Visual::Icon(_)) && self.focus_visible) {
            self.style.colors.hover_text
        } else {
            self.style.colors.text
        };

        if let Visual::Icon(icon) = &mut self.visual {
            // Recolor the cached paths rather than rebuilding the icon on hover.
            icon.set_color(text_color);
            return <Icon as Widget<T>>::draw(icon, canvas, fonts, false);
        }

        let paragraph = build_paragraph(
            fonts,
            self.data.label(),
            self.style.font_size,
            self.style.font_families,
            text_color,
            (layout.rect().width() - self.style.padding_x * 2.0).max(1.0),
            false,
            false,
        );

        let rect = layout.rect();
        let (text_x, text_y) = if let Visual::Portrait {
            diameter,
            gap,
            image,
        } = &self.visual
        {
            let top = rect.top + self.style.padding_y;
            let radius = diameter * 0.5;
            if let Some(image) = image() {
                let dst = Rect::from_xywh(rect.center_x() - radius, top, *diameter, *diameter);
                canvas.save();
                canvas.clip_rrect(RRect::new_rect_xy(dst, radius, radius), true);
                canvas.draw_image_rect(
                    &image,
                    None,
                    dst,
                    Sampling::LinearMipmapLinear,
                    &Paint::default(),
                );
                canvas.restore();
            }
            (
                (rect.center_x() - paragraph.longest_line() * 0.5).max(rect.left),
                top + diameter + gap,
            )
        } else {
            (
                rect.left + self.style.padding_x,
                rect.top + ((rect.height() - paragraph.height()) * 0.5).max(0.0),
            )
        };
        paragraph.paint(canvas, Point::new(text_x, text_y));

        if self.enabled && self.hovered {
            let mut underline = Paint::default();
            // Match the textbox caret policy: snap the underline to integer
            // coordinates and draw it as a 1 px fill, which avoids the soft
            // fractional antialiasing that made hovered links look blurry.
            underline.set_anti_alias(false);
            underline.set_style(paint::Style::Fill);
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
