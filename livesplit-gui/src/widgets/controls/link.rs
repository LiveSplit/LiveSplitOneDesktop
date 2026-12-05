//! Link interaction, accessibility, layout and painting.
//!
//! Callers supply content and style data. Palette policy and the shared style
//! vocabulary live elsewhere; callers keep mutable control state on the UI thread.

pub use crate::appearance::styles::{LinkColors, LinkStyle};
use crate::{
    AccessibilityBuilder, FontContext, RichClipboard,
    accessibility::{action_node, is_accessible_rect, rect_to_accesskit},
    graphics::{
        Canvas, Color, Image, Paint, Point, RRect, Rect, Sampling,
        drawing::draw_control_outline,
        text::{FontStyle, LayoutFonts, LineMetrics, RectHeightStyle, RectWidthStyle},
    },
    interaction::events::{CursorIcon, ElementState, Key, MouseButton, NamedKey},
    text::{
        accessible::{self, Font, Run},
        paragraph::Paragraph,
    },
    widgets::{
        ButtonData, ContextMenuTrigger, Event, Icon, LinkMenuLabels, Measure, OverlayProducer,
        Update, Widget,
        content::typography::{build_paragraph, measure_text},
        overlays::link_menu::{Choice, Destination, Menu},
    },
};
use accesskit::{Action, ActionRequest, NodeId, TextDecoration, TextDecorationStyle};
use std::{cell::OnceCell, ops::Range, rc::Rc};

/// The visible parts of a UTF-16 link range in a shaped paragraph. A soft
/// wrap can leave a space at the end of a line. Exclude it, and ask for
/// tight boxes so bidi runs and partial lines keep their own horizontal bounds.
pub(crate) fn visible_link_fragments<'a>(
    paragraph: &'a Paragraph,
    lines: &'a [LineMetrics],
    range: Range<usize>,
) -> impl Iterator<Item = Rect> + 'a {
    let start = lines.partition_point(|line| line.end_including_newline <= range.start);
    lines[start..]
        .iter()
        .take_while(move |line| line.start_index < range.end)
        .flat_map(move |line| {
            let visible =
                line.start_index.max(range.start)..line.end_excluding_whitespaces.min(range.end);
            if visible.is_empty() {
                Vec::new()
            } else {
                paragraph.get_rects_for_range(
                    visible,
                    RectHeightStyle::Tight,
                    RectWidthStyle::Tight,
                )
            }
        })
        .map(|text_box| text_box.rect)
}

/// Standalone captions own their paragraph. Markdown supplies fragments from
/// its existing paragraph instead, so embedded links never shape a second copy.
struct Caption {
    text: String,
    fonts: LayoutFonts,
    width: f32,
    paragraph: Paragraph,
    hovered: OnceCell<Paragraph>,
    accessible: OnceCell<Vec<Run>>,
    fragments: Vec<Rect>,
}

fn shape_caption(
    fonts: &FontContext,
    text: &str,
    style: &LinkStyle,
    width: f32,
    color: Color,
) -> Paragraph {
    build_paragraph(
        fonts,
        text,
        style.font_size,
        style.font_families,
        color,
        width,
        FontStyle::normal(),
    )
    .into()
}

#[derive(Default)]
struct LinkLayout {
    allocation: Rect,
    origin: Point,
    bounds: Rect,
    fragments: Vec<Rect>,
}

impl LinkLayout {
    /// The host may stretch a link to the width of a column. Keep that
    /// allocation for positioning and clipping, and use the visible fragments
    /// for input. Accessibility takes their union because it accepts one box.
    fn place(&mut self, allocation: Rect, origin: Point, fragments: impl Iterator<Item = Rect>) {
        self.allocation = allocation;
        self.origin = origin;
        self.bounds = Rect::new_empty();
        self.fragments.clear();
        for mut rect in fragments {
            if rect.intersect(allocation) {
                self.bounds.join(rect);
                self.fragments.push(rect);
            }
        }
    }

    fn place_fragments(&mut self, allocation: Rect, origin: Point, fragments: &[Rect]) {
        self.place(
            allocation,
            origin,
            fragments.iter().map(|r| r.with_offset(origin)),
        );
    }

    fn contains(&self, point: Point) -> bool {
        self.bounds.contains(point) && self.fragments.iter().any(|rect| rect.contains(point))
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
    caption: Option<Box<Caption>>,
    layout: LinkLayout,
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

    /// Paint the underline at the foot of each visible text fragment. Snap
    /// both ends after translation so fractional widget origins and neighboring
    /// runs agree on the same edge. Thickness is one logical pixel.
    pub(crate) fn draw_hover(&self, canvas: &Canvas, origin: Point, fragments: &[Rect]) {
        if !self.is_hovered() {
            return;
        }
        const THICKNESS: f32 = 1.0;
        let mut paint = Paint::default();
        paint
            .set_anti_alias(false)
            .set_color(self.style.colors.hover_text);
        for fragment in fragments {
            let rect = fragment.with_offset(origin);
            let left = rect.left.round();
            let right = rect.right.round();
            if left < right {
                let top = (rect.bottom - THICKNESS).round();
                canvas.draw_rect(Rect::new(left, top, right, top + THICKNESS), &paint);
            }
        }
    }

    /// Use the same fragments for keyboard focus and pointer interaction.
    /// Only the outline extends into the padding, so neighboring inline links
    /// can never both accept a click at their shared edge.
    pub(crate) fn draw_focus(&self, canvas: &Canvas) {
        if self.enabled && self.focus_visible {
            let padding = Point::new(self.style.padding_x, self.style.padding_y);
            for target in &self.layout.fragments {
                let mut rect = target.with_outset(padding);
                if rect.intersect(self.layout.allocation) {
                    draw_control_outline(
                        canvas,
                        rect,
                        self.style.border_radius,
                        self.style.focused_border_width,
                        self.style.colors.focused_border,
                    );
                }
            }
        }
    }

    pub(crate) fn place_fragments(&mut self, allocation: Rect, origin: Point, fragments: &[Rect]) {
        self.layout.place_fragments(allocation, origin, fragments);
    }

    pub(crate) fn contains(&self, point: Point) -> bool {
        self.layout.contains(point)
    }

    pub fn with_style(data: T, style: LinkStyle) -> Self {
        Self {
            data,
            destination: None,
            style,
            visual: Visual::Text,
            caption: None,
            layout: LinkLayout::default(),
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
        if self.enabled != enabled {
            self.caption = None;
        }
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
        let hovered = self.layout.contains(point);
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
            } else if let Some((window, trigger)) = ContextMenuTrigger::from_event(
                &event,
                |p| self.layout.contains(p),
                || {
                    (self.focused && is_accessible_rect(self.layout.bounds))
                        .then_some(self.layout.bounds)
                },
            ) {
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
            Event::MouseInput {
                state,
                button,
                position,
                ..
            } => {
                if let Some(point) = position {
                    self.cursor_position = point;
                }
                if button != MouseButton::Left {
                    return Update::none();
                }

                if !self.enabled {
                    return Update::redraw_if(self.sync_disabled_state());
                }

                let hovered = self.layout.contains(self.cursor_position);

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
                    && event.logical_key == Key::Named(NamedKey::Enter) =>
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
        if !is_accessible_rect(self.layout.bounds) {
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
        node.set_bounds(rect_to_accesskit(self.layout.bounds));

        if self.enabled {
            node.add_action(Action::Click);
            node.add_action(Action::Focus);
        }

        // A standalone caption owns this paragraph. Embedded Markdown links
        // receive their text runs from the paragraph that shapes the whole line.
        let children = if let Some(caption) = &self.caption {
            let foreground = if self.is_hovered() {
                self.style.colors.hover_text
            } else if self.enabled {
                self.style.colors.text
            } else {
                self.style.colors.disabled_text
            };
            Font {
                families: self.style.font_families,
                size: self.style.font_size,
                foreground,
                bold: false,
                italic: false,
            }
            .apply(&mut node);
            node.set_language(caption.fonts.fonts().locale().as_ref());
            if self.is_hovered() {
                node.set_underline(TextDecoration {
                    style: TextDecorationStyle::Solid,
                    color: accessible::color(foreground),
                });
            }
            let runs = caption
                .accessible
                .get_or_init(|| accessible::caption_runs(&caption.text, &caption.paragraph));
            builder.push_caption(path, runs, self.layout.origin, self.layout.allocation)
        } else {
            Vec::new()
        };
        let node_id = builder.push_node(path, node, children);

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
        if let (Action::ScrollIntoView, [i]) = (request.action, path)
            && let Some(run) = self
                .caption
                .as_ref()
                .and_then(|c| c.accessible.get())
                .and_then(|r| r.get(*i))
        {
            return Update::reveal(run.bounds_at(self.layout.origin));
        }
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
            FontStyle::normal(),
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
            self.layout
                .place(rect, Point::default(), std::iter::once(rect));
            return Ok(());
        }

        let width = (rect.width() - self.style.padding_x * 2.0).max(1.0);
        let text = self.data.label();
        if self.caption.as_ref().is_none_or(|cached| {
            cached.width != width || cached.text != text || !cached.fonts.matches(fonts)
        }) {
            let color = if self.enabled {
                self.style.colors.text
            } else {
                self.style.colors.disabled_text
            };
            let paragraph = shape_caption(fonts, text, &self.style, width, color);
            let fragments = visible_link_fragments(
                &paragraph,
                &paragraph.get_line_metrics(),
                0..text.encode_utf16().count(),
            )
            .collect();
            self.caption = Some(Box::new(Caption {
                text: text.to_owned(),
                fonts: LayoutFonts::new(fonts),
                width,
                paragraph,
                hovered: OnceCell::new(),
                accessible: OnceCell::new(),
                fragments,
            }));
        }
        let caption = self
            .caption
            .as_ref()
            .expect("layout has prepared the caption");
        let paragraph = &caption.paragraph;
        if let Visual::Portrait { diameter, gap, .. } = &self.visual {
            let origin = Point::new(
                (rect.center_x() - paragraph.longest_line() * 0.5).max(rect.left),
                rect.top + self.style.padding_y + diameter + gap,
            );
            // The portrait and caption form one profile tile, including the gap.
            self.layout.place(rect, origin, std::iter::once(rect));
        } else {
            let origin = Point::new(
                rect.left + self.style.padding_x,
                rect.top + ((rect.height() - paragraph.height()) * 0.5).max(0.0),
            );
            self.layout
                .place_fragments(rect, origin, &caption.fragments);
        }
        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        _caret_visible: bool,
    ) -> crate::GuiResult<()> {
        self.draw_focus(canvas);
        if let Visual::Icon(icon) = &mut self.visual {
            let color = if !self.enabled {
                self.style.colors.disabled_text
            } else if self.hovered || self.focus_visible {
                self.style.colors.hover_text
            } else {
                self.style.colors.text
            };
            icon.set_color(color);
            return <Icon as Widget<T>>::draw(icon, canvas, fonts, false);
        }
        let Some(caption) = &self.caption else {
            return Ok(());
        };
        let rect = self.layout.allocation;
        if let Visual::Portrait {
            diameter, image, ..
        } = &self.visual
            && let Some(image) = image()
        {
            let radius = diameter * 0.5;
            let dst = Rect::from_xywh(
                rect.center_x() - radius,
                rect.top + self.style.padding_y,
                *diameter,
                *diameter,
            );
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

        let origin = self.layout.origin;
        if self.is_hovered() {
            let paragraph = caption.hovered.get_or_init(|| {
                shape_caption(
                    fonts,
                    &caption.text,
                    &self.style,
                    caption.width,
                    self.style.colors.hover_text,
                )
            });
            paragraph.paint(canvas, origin);
            canvas.save();
            canvas.clip_rect(rect, false);
            self.draw_hover(canvas, origin, &caption.fragments);
            canvas.restore();
        } else {
            caption.paragraph.paint(canvas, origin);
        }

        Ok(())
    }

    fn focused_rect(&self) -> Option<Rect> {
        (self.focused && is_accessible_rect(self.layout.bounds)).then_some(self.layout.bounds)
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.enabled && self.layout.contains(self.cursor_position) {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }
}
