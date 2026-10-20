//! Owns the table's two-axis viewport, fixed header and Widget routing contract.
//! Scrollbar geometry lives in the child module; row selection and editor commands
//! remain outside this panel. Callers keep both children on the UI thread and pass
//! their existing content width/style; focus visibility is flushed after dispatch
//! and layout in the original order, without introducing extra steady-state work.
//! Scrollbars retain the supplied style; fill/divider/border paint uses the supplied
//! caller's live color callback, independently of scrolling and focus state.

use crate::{
    AccessibilityBuilder, FontContext, FrameRequest, GuiResult,
    accesskit::ActionRequest,
    skia_safe::{Canvas, Color, Paint, Point, Rect, paint},
    widgets::{PanelStyle, Widget, WidgetEvent, WidgetMeasure, WidgetUpdate},
    winit::{
        cursor::CursorIcon,
        event::{ElementState, MouseButton, MouseScrollDelta},
        keyboard::{Key, NamedKey},
    },
};

use crate::drawing::draw_rect_stroke;

mod scrollbar;

#[cfg(test)]
mod appearance_tests;
#[cfg(test)]
mod focus_tests;

const HORIZONTAL_SCROLL_CLIP_BLEED: f32 = 2.0;
const TABLE_SCROLL_BORDER_INSET: f32 = 1.0;
const SCROLLBAR_GUTTER_CLIP_BLEED: f32 = 10.0;

/// Live viewport paint roles, independent of captured scrollbar chrome.
#[derive(Clone, Copy)]
pub struct TableViewportColors {
    /// Body background, including unoccupied space below the rows.
    pub fill: Color,
    /// Outer border and the divider beneath the fixed header.
    pub border: Color,
}

/// Two-axis table viewport with a vertically fixed, horizontally scrolling header.
/// Children own their content and focus; this wrapper translates their coordinates
/// and reveals focused cells without changing the children's accessible paths.
pub struct TableViewport<Message, P> {
    style: PanelStyle,
    content_width: f32,
    header_height: f32,
    child_width: f32,
    child_height: f32,
    header: Box<dyn Widget<Message>>,
    body: Box<dyn Widget<Message>>,
    scroll_offset_x: f32,
    scroll_offset_y: f32,
    max_scroll_offset_x: f32,
    max_scroll_offset_y: f32,
    thumb_drag_offset_x: Option<f32>,
    thumb_drag_offset_y: Option<f32>,
    rect: Rect,
    inner_rect: Rect,
    header_rect: Rect,
    content_rect: Rect,
    cursor_position: Point,
    cursor_in_bounds: bool,
    cursor_in_header: bool,
    cursor_in_viewport: bool,
    pending_scroll_to_focus: bool,
    // The caller owns live paint policy; the concrete callback is stored inline
    // and sampled once per draw, without allocating or requesting frames.
    colors: P,
}

impl<Message, P> TableViewport<Message, P> {
    /// Retain the header/body on the UI thread with a shared logical content width.
    ///
    /// The header's measured height stays fixed above the independently scrolling
    /// body. Scrollbar geometry/colors are captured from `style`; `colors` supplies
    /// live fill/border paint once per draw and must not reenter these children.
    /// The callback does not schedule redraws: the owner invalidates changed paint.
    pub fn new<H, B>(style: PanelStyle, content_width: f32, header: H, body: B, colors: P) -> Self
    where
        H: Widget<Message> + 'static,
        B: Widget<Message> + 'static,
    {
        Self {
            style,
            content_width,
            header_height: 0.0,
            child_width: 0.0,
            child_height: 0.0,
            header: Box::new(header),
            body: Box::new(body),
            scroll_offset_x: 0.0,
            scroll_offset_y: 0.0,
            max_scroll_offset_x: 0.0,
            max_scroll_offset_y: 0.0,
            thumb_drag_offset_x: None,
            thumb_drag_offset_y: None,
            rect: Rect::new_empty(),
            inner_rect: Rect::new_empty(),
            header_rect: Rect::new_empty(),
            content_rect: Rect::new_empty(),
            cursor_position: Point::new(0.0, 0.0),
            cursor_in_bounds: false,
            cursor_in_header: false,
            cursor_in_viewport: false,
            pending_scroll_to_focus: false,
            colors,
        }
    }

    fn sync_scroll_to_focused_area(&mut self) -> bool {
        let (focused_rect, viewport) = if let Some(focused_rect) = self.body.focused_rect() {
            (focused_rect, self.content_rect)
        } else if let Some(focused_rect) = self.header.focused_rect() {
            (focused_rect, self.header_rect)
        } else if let Some(area) = self.body.ime_cursor_area() {
            (
                Rect::from_xywh(area.position.x, area.position.y, area.size.0, area.size.1),
                self.content_rect,
            )
        } else if let Some(area) = self.header.ime_cursor_area() {
            (
                Rect::from_xywh(area.position.x, area.position.y, area.size.0, area.size.1),
                self.header_rect,
            )
        } else {
            return false;
        };

        let next_scroll_offset_x = if focused_rect.left < viewport.left {
            self.scroll_offset_x - (viewport.left - focused_rect.left)
        } else if focused_rect.right > viewport.right {
            self.scroll_offset_x + (focused_rect.right - viewport.right)
        } else {
            self.scroll_offset_x
        }
        .clamp(0.0, self.max_scroll_offset_x);

        let next_scroll_offset_y = if focused_rect.top < viewport.top {
            self.scroll_offset_y - (viewport.top - focused_rect.top)
        } else if focused_rect.bottom > viewport.bottom {
            self.scroll_offset_y + (focused_rect.bottom - viewport.bottom)
        } else {
            self.scroll_offset_y
        }
        .clamp(0.0, self.max_scroll_offset_y);

        let changed_x = (next_scroll_offset_x - self.scroll_offset_x).abs() > f32::EPSILON;
        let changed_y = (next_scroll_offset_y - self.scroll_offset_y).abs() > f32::EPSILON;
        self.scroll_offset_x = next_scroll_offset_x;
        self.scroll_offset_y = next_scroll_offset_y;
        changed_x || changed_y
    }

    fn request_scroll_to_focus(&mut self) {
        self.pending_scroll_to_focus = true;
    }

    fn flush_pending_scroll_to_focus(&mut self) -> bool {
        if !self.pending_scroll_to_focus {
            return false;
        }

        let changed = self.sync_scroll_to_focused_area();
        if self.child_width > 0.0 || self.child_height > 0.0 {
            self.pending_scroll_to_focus = false;
        }
        changed
    }

    fn handle_header_event(
        &mut self,
        event: WidgetEvent<'_>,
        request_scroll_to_focus: bool,
    ) -> WidgetUpdate<Message> {
        let mut update = self.header.handle_event(event);
        if request_scroll_to_focus {
            self.request_scroll_to_focus();
        }
        update.needs_redraw |= self.flush_pending_scroll_to_focus();
        update
    }

    fn handle_body_event(
        &mut self,
        event: WidgetEvent<'_>,
        request_scroll_to_focus: bool,
    ) -> WidgetUpdate<Message> {
        let mut update = self.body.handle_event(event);
        if request_scroll_to_focus {
            self.request_scroll_to_focus();
        }
        update.needs_redraw |= self.flush_pending_scroll_to_focus();
        update
    }
}

impl<Message, P: Fn() -> TableViewportColors> Widget<Message> for TableViewport<Message, P> {
    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<Message> {
        match event {
            WidgetEvent::CursorMoved { position, .. }
            | WidgetEvent::PointerPosition { position } => {
                self.cursor_position = position;
                let cursor_in_bounds = self.contains_cursor(position);
                let cursor_in_header = self.contains_header_cursor(position);
                let cursor_in_viewport = self.contains_viewport_cursor(position);
                let bounds_changed = self.cursor_in_bounds != cursor_in_bounds
                    || self.cursor_in_header != cursor_in_header
                    || self.cursor_in_viewport != cursor_in_viewport;
                self.cursor_in_bounds = cursor_in_bounds;
                self.cursor_in_header = cursor_in_header;
                self.cursor_in_viewport = cursor_in_viewport;

                if matches!(event, WidgetEvent::CursorMoved { .. })
                    && let Some(thumb_offset_x) = self.thumb_drag_offset_x
                {
                    let Some(next_scroll_offset) =
                        self.horizontal_scroll_offset_for_thumb_drag(position.x, thumb_offset_x)
                    else {
                        return WidgetUpdate::redraw_if(bounds_changed);
                    };
                    let next_scroll_offset =
                        next_scroll_offset.clamp(0.0, self.max_scroll_offset_x);
                    let changed = (next_scroll_offset - self.scroll_offset_x).abs() > f32::EPSILON;
                    self.scroll_offset_x = next_scroll_offset;
                    return WidgetUpdate::redraw_if(changed || bounds_changed);
                }

                if matches!(event, WidgetEvent::CursorMoved { .. })
                    && let Some(thumb_offset_y) = self.thumb_drag_offset_y
                {
                    let Some(next_scroll_offset) =
                        self.vertical_scroll_offset_for_thumb_drag(position.y, thumb_offset_y)
                    else {
                        return WidgetUpdate::redraw_if(bounds_changed);
                    };
                    let next_scroll_offset =
                        next_scroll_offset.clamp(0.0, self.max_scroll_offset_y);
                    let changed = (next_scroll_offset - self.scroll_offset_y).abs() > f32::EPSILON;
                    self.scroll_offset_y = next_scroll_offset;
                    return WidgetUpdate::redraw_if(changed || bounds_changed);
                }

                if cursor_in_viewport {
                    let mut update = self.handle_body_event(event, false);
                    if cursor_in_header {
                        update.needs_redraw |= self
                            .handle_header_event(WidgetEvent::CursorLeft, false)
                            .needs_redraw;
                    }
                    update.needs_redraw |= bounds_changed;
                    update
                } else if cursor_in_header {
                    let mut update = self.handle_header_event(event, false);
                    update.needs_redraw |= self
                        .handle_body_event(WidgetEvent::CursorLeft, false)
                        .needs_redraw;
                    update.needs_redraw |= bounds_changed;
                    update
                } else {
                    let mut update = WidgetUpdate::redraw_if(bounds_changed);
                    if bounds_changed {
                        update.needs_redraw |= self
                            .handle_body_event(WidgetEvent::CursorLeft, false)
                            .needs_redraw;
                        update.needs_redraw |= self
                            .handle_header_event(WidgetEvent::CursorLeft, false)
                            .needs_redraw;
                    }
                    update
                }
            }
            WidgetEvent::CursorLeft => {
                self.cursor_in_bounds = false;
                self.cursor_in_header = false;
                self.cursor_in_viewport = false;
                let mut update = self.handle_header_event(event.clone(), false);
                update.needs_redraw |= self.handle_body_event(event, false).needs_redraw;
                update
            }
            WidgetEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => match state {
                ElementState::Pressed => {
                    if let Some(thumb_offset_y) = self.vertical_scrollbar_thumb_drag_offset() {
                        self.thumb_drag_offset_y = Some(thumb_offset_y);
                        return WidgetUpdate::redraw();
                    }

                    if let Some(thumb_offset_x) = self.horizontal_scrollbar_thumb_drag_offset() {
                        self.thumb_drag_offset_x = Some(thumb_offset_x);
                        return WidgetUpdate::redraw();
                    }

                    if self.vertical_scrollbar_track_contains() {
                        let next_scroll_offset =
                            self.vertical_scroll_offset_for_track_click().unwrap_or(0.0);
                        let next_scroll_offset =
                            next_scroll_offset.clamp(0.0, self.max_scroll_offset_y);
                        let changed =
                            (next_scroll_offset - self.scroll_offset_y).abs() > f32::EPSILON;
                        self.scroll_offset_y = next_scroll_offset;
                        return WidgetUpdate::redraw_if(changed);
                    }

                    if self.horizontal_scrollbar_track_contains() {
                        let next_scroll_offset = self
                            .horizontal_scroll_offset_for_track_click()
                            .unwrap_or(0.0);
                        let next_scroll_offset =
                            next_scroll_offset.clamp(0.0, self.max_scroll_offset_x);
                        let changed =
                            (next_scroll_offset - self.scroll_offset_x).abs() > f32::EPSILON;
                        self.scroll_offset_x = next_scroll_offset;
                        return WidgetUpdate::redraw_if(changed);
                    }

                    if self.cursor_in_viewport {
                        self.handle_body_event(event, true)
                    } else if self.cursor_in_header {
                        self.handle_header_event(event, true)
                    } else {
                        WidgetUpdate::none()
                    }
                }
                ElementState::Released => {
                    let was_dragging = self.thumb_drag_offset_x.take().is_some()
                        || self.thumb_drag_offset_y.take().is_some();
                    if was_dragging {
                        WidgetUpdate::redraw()
                    } else {
                        let mut update = self.handle_header_event(event.clone(), true);
                        if self.cursor_in_viewport {
                            let body_update = self.handle_body_event(event, true);
                            update.needs_redraw |= body_update.needs_redraw;
                            if update.message.is_none() {
                                update.message = body_update.message;
                            }
                            update
                        } else {
                            update
                        }
                    }
                }
            },
            WidgetEvent::MouseWheel(delta) => {
                if !self.cursor_in_bounds {
                    return WidgetUpdate::none();
                }

                let mut changed = false;
                match delta {
                    MouseScrollDelta::LineDelta(x, y) => {
                        let next_scroll_y =
                            (self.scroll_offset_y - y * 56.0).clamp(0.0, self.max_scroll_offset_y);
                        changed |= (next_scroll_y - self.scroll_offset_y).abs() > f32::EPSILON;
                        self.scroll_offset_y = next_scroll_y;

                        let next_scroll_x =
                            (self.scroll_offset_x - x * 56.0).clamp(0.0, self.max_scroll_offset_x);
                        changed |= (next_scroll_x - self.scroll_offset_x).abs() > f32::EPSILON;
                        self.scroll_offset_x = next_scroll_x;
                    }
                    MouseScrollDelta::PixelDelta(delta) => {
                        let next_scroll_y = (self.scroll_offset_y - delta.y as f32)
                            .clamp(0.0, self.max_scroll_offset_y);
                        changed |= (next_scroll_y - self.scroll_offset_y).abs() > f32::EPSILON;
                        self.scroll_offset_y = next_scroll_y;

                        let next_scroll_x = (self.scroll_offset_x - delta.x as f32)
                            .clamp(0.0, self.max_scroll_offset_x);
                        changed |= (next_scroll_x - self.scroll_offset_x).abs() > f32::EPSILON;
                        self.scroll_offset_x = next_scroll_x;
                    }
                    // Ignore future delta units until we can convert them explicitly.
                    _ => {}
                }

                if self.cursor_in_viewport {
                    let mut update = self.handle_body_event(event, false);
                    update.needs_redraw |= changed;
                    update
                } else {
                    WidgetUpdate::redraw_if(changed)
                }
            }
            WidgetEvent::KeyboardInput(key_event)
                if key_event.state == ElementState::Pressed
                    && matches!(
                        key_event.logical_key.as_ref(),
                        Key::Named(NamedKey::Tab)
                            | Key::Named(NamedKey::ArrowUp)
                            | Key::Named(NamedKey::ArrowDown)
                    ) =>
            {
                // The segment table moves focus vertically with the arrow keys
                // inside the body widget itself. From the scroll panel's point
                // of view that looks like an ordinary keyboard event, so we
                // need to opt those keys into the same "keep the newly focused
                // cell visible" path that Tab already uses.
                if self.header.has_focus() {
                    self.handle_header_event(event, true)
                } else if self.body.has_focus() {
                    self.handle_body_event(event, true)
                } else {
                    WidgetUpdate::none()
                }
            }
            WidgetEvent::ContextMenu { .. } => {
                if self.header.has_focus() {
                    self.handle_header_event(event, true)
                } else if self.body.has_focus() {
                    self.handle_body_event(event, true)
                } else {
                    WidgetUpdate::none()
                }
            }
            _ => {
                let mut update = self.handle_header_event(event.clone(), false);
                let body_update = self.handle_body_event(event, false);
                update.needs_redraw |= body_update.needs_redraw;
                if update.message.is_none() {
                    update.message = body_update.message;
                }
                update
            }
        }
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<crate::accesskit::NodeId>,
    ) {
        // Header controls and body cells are separate focus groups. Prefix both
        // paths so a comparison header cannot alias the first editable row.
        path.push(0);
        self.header.append_accessibility(builder, path, nodes);
        path.pop();
        path.push(1);
        self.body.append_accessibility(builder, path, nodes);
        path.pop();
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<Message> {
        let Some((&group, rest)) = path.split_first() else {
            return WidgetUpdate::none();
        };
        let mut update = match group {
            0 => {
                if request.action == crate::accesskit::Action::Focus {
                    self.body.clear_focus();
                }
                self.header.handle_accessibility_action(rest, request)
            }
            1 => {
                if request.action == crate::accesskit::Action::Focus {
                    self.header.clear_focus();
                }
                self.body.handle_accessibility_action(rest, request)
            }
            _ => return WidgetUpdate::none(),
        };
        if request.action == crate::accesskit::Action::Focus {
            self.request_scroll_to_focus();
            update.needs_redraw |= self.flush_pending_scroll_to_focus();
        }
        update
    }

    fn has_focus(&self) -> bool {
        self.header.has_focus() || self.body.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
        self.header.clear_focus() | self.body.clear_focus()
    }

    fn focus_first(&mut self) -> bool {
        let changed = self.header.focus_first() || self.body.focus_first();
        if changed {
            self.request_scroll_to_focus();
        }
        changed || self.flush_pending_scroll_to_focus()
    }

    fn focus_last(&mut self) -> bool {
        let changed = self.body.focus_last() || self.header.focus_last();
        if changed {
            self.request_scroll_to_focus();
        }
        changed || self.flush_pending_scroll_to_focus()
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        // Traverse the current group before crossing the fixed header/body
        // boundary. Dispatching Tab to both would create two focused controls.
        let changed = if self.header.has_focus() {
            self.header.advance_focus_within(backwards) || (!backwards && self.body.focus_first())
        } else if self.body.has_focus() {
            self.body.advance_focus_within(backwards) || (backwards && self.header.focus_last())
        } else if backwards {
            self.focus_last()
        } else {
            self.focus_first()
        };
        if changed {
            self.request_scroll_to_focus();
        }
        changed || self.flush_pending_scroll_to_focus()
    }

    fn frame_request(&self) -> FrameRequest {
        self.header.frame_request().merge(self.body.frame_request())
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<WidgetMeasure> {
        let child_width = self
            .content_width
            .max((available_width - self.style.scrollbar_width).max(0.0));
        let header = self.header.measure(fonts, child_width)?;
        let body = self.body.measure(fonts, child_width)?;
        Ok(WidgetMeasure {
            width: available_width,
            height: header.height + body.height,
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        self.inner_rect = Rect::from_xywh(
            rect.left + TABLE_SCROLL_BORDER_INSET,
            rect.top + TABLE_SCROLL_BORDER_INSET,
            (rect.width() - TABLE_SCROLL_BORDER_INSET * 2.0).max(0.0),
            (rect.height() - TABLE_SCROLL_BORDER_INSET * 2.0).max(0.0),
        );
        let base_content_width = (self.inner_rect.width() - self.style.scrollbar_width).max(0.0);
        self.child_width = self.content_width.max(base_content_width);
        let header_measure = self.header.measure(fonts, self.child_width)?;
        self.header_height = header_measure.height;
        let body_measure = self.body.measure(fonts, self.child_width)?;
        self.child_height = body_measure.height;

        let has_horizontal = self.child_width > base_content_width;
        let body_available_height = (self.inner_rect.height() - self.header_height).max(0.0);
        let content_height = (body_available_height
            - if has_horizontal {
                self.style.scrollbar_width
            } else {
                0.0
            })
        .max(0.0);

        self.header_rect = Rect::from_xywh(
            self.inner_rect.left,
            self.inner_rect.top,
            base_content_width,
            self.header_height,
        );

        self.content_rect = Rect::from_xywh(
            self.inner_rect.left,
            self.inner_rect.top + self.header_height,
            base_content_width,
            content_height,
        );
        self.max_scroll_offset_x = (self.child_width - self.content_rect.width()).max(0.0);
        self.max_scroll_offset_y = (self.child_height - self.content_rect.height()).max(0.0);
        self.scroll_offset_x = self.scroll_offset_x.clamp(0.0, self.max_scroll_offset_x);
        self.scroll_offset_y = self.scroll_offset_y.clamp(0.0, self.max_scroll_offset_y);

        self.header.layout(
            fonts,
            Rect::from_xywh(
                self.header_rect.left - self.scroll_offset_x,
                self.header_rect.top,
                self.child_width,
                self.header_height,
            ),
        )?;

        self.body.layout(
            fonts,
            Rect::from_xywh(
                self.content_rect.left - self.scroll_offset_x,
                self.content_rect.top - self.scroll_offset_y,
                self.child_width,
                body_measure.height,
            ),
        )?;

        if self.flush_pending_scroll_to_focus() {
            self.header.layout(
                fonts,
                Rect::from_xywh(
                    self.header_rect.left - self.scroll_offset_x,
                    self.header_rect.top,
                    self.child_width,
                    self.header_height,
                ),
            )?;

            self.body.layout(
                fonts,
                Rect::from_xywh(
                    self.content_rect.left - self.scroll_offset_x,
                    self.content_rect.top - self.scroll_offset_y,
                    self.child_width,
                    body_measure.height,
                ),
            )?;
        }

        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        // These three roles are live; scrollbar chrome deliberately stays in the
        // captured PanelStyle. One read adds no allocation or frame request.
        let colors = (self.colors)();
        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_color(colors.fill);
        canvas.draw_rect(self.rect, &fill);

        let header_save_count = canvas.save();
        let header_clip_rect = Rect::from_xywh(
            self.header_rect.left,
            self.header_rect.top - HORIZONTAL_SCROLL_CLIP_BLEED,
            self.header_rect.width() + SCROLLBAR_GUTTER_CLIP_BLEED,
            self.header_rect.height() + HORIZONTAL_SCROLL_CLIP_BLEED * 2.0,
        );
        canvas.clip_rect(header_clip_rect, None, false);
        let header_draw_result = self.header.draw(canvas, fonts, caret_visible);
        canvas.restore_to_count(header_save_count);
        header_draw_result?;

        let save_count = canvas.save();
        let clip_rect = Rect::from_xywh(
            self.content_rect.left,
            self.content_rect.top,
            self.content_rect.width() + SCROLLBAR_GUTTER_CLIP_BLEED,
            self.content_rect.height() + SCROLLBAR_GUTTER_CLIP_BLEED,
        );
        canvas.clip_rect(clip_rect, None, false);
        let draw_result = self.body.draw(canvas, fonts, caret_visible);
        canvas.restore_to_count(save_count);
        draw_result?;

        let mut header_divider = Paint::default();
        header_divider.set_anti_alias(true);
        header_divider.set_color(colors.border);
        header_divider.set_stroke_width(1.0);
        canvas.draw_line(
            Point::new(self.inner_rect.left, self.header_rect.bottom - 0.5),
            Point::new(self.inner_rect.right, self.header_rect.bottom - 0.5),
            &header_divider,
        );

        if let Some(track_rect) = self.horizontal_scrollbar_track_rect() {
            let mut track = Paint::default();
            track.set_anti_alias(true);
            track.set_color(self.style.scrollbar_track);
            canvas.draw_round_rect(
                track_rect,
                self.style.scrollbar_radius,
                self.style.scrollbar_radius,
                &track,
            );

            if let Some(thumb_rect) = self.horizontal_scrollbar_thumb_rect() {
                let mut thumb = Paint::default();
                thumb.set_anti_alias(true);
                thumb.set_color(self.style.scrollbar_thumb);
                canvas.draw_round_rect(
                    thumb_rect,
                    self.style.scrollbar_radius,
                    self.style.scrollbar_radius,
                    &thumb,
                );
            }
        }

        if let Some(track_rect) = self.vertical_scrollbar_track_rect() {
            let mut track = Paint::default();
            track.set_anti_alias(true);
            track.set_color(self.style.scrollbar_track);
            canvas.draw_round_rect(
                track_rect,
                self.style.scrollbar_radius,
                self.style.scrollbar_radius,
                &track,
            );

            if let Some(thumb_rect) = self.vertical_scrollbar_thumb_rect() {
                let mut thumb = Paint::default();
                thumb.set_anti_alias(true);
                thumb.set_color(self.style.scrollbar_thumb);
                canvas.draw_round_rect(
                    thumb_rect,
                    self.style.scrollbar_radius,
                    self.style.scrollbar_radius,
                    &thumb,
                );
            }
        }

        let mut border = Paint::default();
        border.set_anti_alias(true);
        border.set_style(paint::Style::Stroke);
        border.set_stroke_width(1.0);
        border.set_color(colors.border);
        draw_rect_stroke(canvas, self.rect, 1.0, &border);
        Ok(())
    }

    fn ime_allowed(&self) -> bool {
        self.header.ime_allowed() || self.body.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<crate::ImeCursorArea> {
        self.body
            .ime_cursor_area()
            .or_else(|| self.header.ime_cursor_area())
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.body
            .focused_rect()
            .or_else(|| self.header.focused_rect())
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.cursor_in_viewport {
            self.body.cursor_icon()
        } else if self.cursor_in_header {
            self.header.cursor_icon()
        } else {
            CursorIcon::Default
        }
    }
}
