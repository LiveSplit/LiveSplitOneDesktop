//! A scrollable viewport ([`ScrollViewport`]) with conditional scrollbar chrome.
//! Default measurement conservatively includes its inset; layout first measures
//! without it and remeasures when testing scrollbar visibility.
//!
//! Unlike [`super::scroll_panel::ScrollPanel`], the viewport owns its own layout type
//! ([`ScrollViewportLayout`]) and normally remeasures the child when scrollbar
//! visibility changes the width available to it.
//! Fixed-width viewports can instead use a caller-reserved trailing gap: their
//! content never reflows when scrolling becomes necessary. Callers must keep that
//! gap free and allow chrome to paint there; it is outside the child's clip.

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    graphics::{Canvas, Paint, Point, Rect},
    input::{CursorIcon, ElementState, Key, MouseButton, NamedKey},
    text_input::EditCommand,
    widgets::{
        Event, FlexProperties, Measure, PanelStyle, ScrollState, Update, Widget,
        containers::{
            geometry::{self, rect_contains},
            scrollbar::{ThumbAxis, ThumbSpan},
            wheel_gesture::WheelGesture,
        },
        form::ScrollLayout,
    },
};
use accesskit::{Action, ActionRequest, NodeId};

const SCROLL_VIEWPORT_CLIP_BLEED: f32 = 0.0;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
enum ViewportSizing {
    Fill,
    ExternalScrollbar { width: f32, gap: f32 },
}

#[derive(Clone)]
struct ScrollViewportLayout {
    panel_rect: Rect,
    content_rect: Rect,
    total_content_height: f32,
    scrollbar_track_rect: Option<Rect>,
    // The resting thumb, for hit testing, dragging and track clicks.
    scrollbar_thumb_rect: Option<Rect>,
    // The thumb as painted, compressed while AppKit rubber-bands the content
    // (see `ThumbAxis::painted`); otherwise the resting thumb.
    scrollbar_painted_thumb_rect: Option<Rect>,
    scrollbar_hit_clip: Option<Rect>,
}

impl ScrollViewportLayout {
    fn panel_rect(&self) -> Rect {
        self.panel_rect
    }

    fn content_rect(&self) -> Rect {
        self.content_rect
    }

    fn max_scroll_offset(&self) -> f32 {
        (self.total_content_height - self.content_rect.height()).max(0.0)
    }

    fn scrollbar_contains(&self, rect: Rect, point: Point) -> bool {
        // External chrome must not steal the last pixel of a button or the
        // first pixel of its neighboring panel through the usual hit slop.
        self.scrollbar_hit_clip.is_none_or(|clip| {
            point.x >= clip.left
                && point.x < clip.right
                && point.y >= clip.top
                && point.y <= clip.bottom
        }) && rect_contains(rect, point, 4.0)
    }
}

impl ScrollLayout for ScrollViewportLayout {
    fn scrollbar_thumb_contains(&self, point: Point) -> bool {
        self.scrollbar_thumb_rect
            .is_some_and(|thumb_rect| self.scrollbar_contains(thumb_rect, point))
    }

    fn scrollbar_thumb_drag_offset(&self, point: Point) -> Option<f32> {
        let thumb_rect = self.scrollbar_thumb_rect?;
        self.scrollbar_contains(thumb_rect, point)
            .then_some(point.y - thumb_rect.top)
    }

    fn scrollbar_track_contains(&self, point: Point) -> bool {
        self.scrollbar_track_rect
            .is_some_and(|track_rect| self.scrollbar_contains(track_rect, point))
    }

    fn scroll_offset_for_track_click(&self, pointer_y: f32, max_scroll_offset: f32) -> Option<f32> {
        let thumb_rect = self.scrollbar_thumb_rect?;
        self.scroll_offset_for_thumb_drag(pointer_y, thumb_rect.height() * 0.5, max_scroll_offset)
    }

    fn scroll_offset_for_thumb_drag(
        &self,
        pointer_y: f32,
        thumb_offset_y: f32,
        max_scroll_offset: f32,
    ) -> Option<f32> {
        let track_rect = self.scrollbar_track_rect?;
        let thumb_rect = self.scrollbar_thumb_rect?;
        let thumb_travel = (track_rect.height() - thumb_rect.height()).max(0.0);

        if thumb_travel <= f32::EPSILON || max_scroll_offset <= f32::EPSILON {
            return Some(0.0);
        }

        let thumb_top = (pointer_y - thumb_offset_y)
            .clamp(track_rect.top, track_rect.bottom - thumb_rect.height());
        let progress = (thumb_top - track_rect.top) / thumb_travel;
        Some(progress * max_scroll_offset)
    }
}

pub struct ScrollViewport<Message> {
    style: PanelStyle,
    child: Box<dyn Widget<Message>>,
    scroll: ScrollState,
    wheel_gesture: WheelGesture<bool>,
    layout: Option<ScrollViewportLayout>,
    rect: Rect,
    cursor_in_bounds: bool,
    pending_scroll_to_focus: bool,
    sizing: ViewportSizing,
}

impl<Message> ScrollViewport<Message> {
    pub fn new<W>(style: PanelStyle, child: W) -> Self
    where
        W: Widget<Message> + 'static,
    {
        Self {
            style,
            child: Box::new(child),
            scroll: ScrollState::new(),
            wheel_gesture: WheelGesture::default(),
            layout: None,
            rect: Rect::new_empty(),
            cursor_in_bounds: false,
            pending_scroll_to_focus: false,
            sizing: ViewportSizing::Fill,
        }
    }

    /// Keep exactly `width` logical pixels, drawing overflow chrome in the next
    /// `gap` pixels instead of subtracting a scrollbar lane from the content.
    ///
    /// The parent must reserve that trailing gap (for example with row spacing)
    /// and permit painting/input there. Measurement excludes the gap; flex growth
    /// and shrink are disabled. The child retains the same width with or without
    /// overflow, so scrollbar visibility cannot cause a reflow feedback loop.
    /// Negative dimensions clamp to zero; the track narrows to fit a small gap.
    pub fn fixed_width_with_external_scrollbar(mut self, width: f32, gap: f32) -> Self {
        self.sizing = ViewportSizing::ExternalScrollbar {
            width: width.max(0.0),
            gap: gap.max(0.0),
        };

        self
    }

    fn contains_cursor_position(&self, position: Point) -> bool {
        position.x >= self.rect.left
            && position.x
                <= self.rect.right
                    + match self.sizing {
                        ViewportSizing::ExternalScrollbar { gap, .. }
                            if self
                                .layout
                                .as_ref()
                                .is_some_and(|layout| layout.scrollbar_track_rect.is_some()) =>
                        {
                            gap
                        }

                        _ => 0.0,
                    }
            && position.y >= self.rect.top
            && position.y <= self.rect.bottom
    }

    fn right_inset(&self, scrollbar_visible: bool) -> f32 {
        if scrollbar_visible && matches!(self.sizing, ViewportSizing::Fill) {
            self.style.content_padding.right
                + self.style.scrollbar_width
                + self.style.scrollbar_gutter
        } else {
            self.style.content_padding.right
        }
    }

    fn panel_rect_for(&self, rect: Rect) -> Rect {
        Rect::from_xywh(
            rect.left + self.style.viewport_padding,
            rect.top + self.style.viewport_padding,
            (rect.width() - self.style.viewport_padding * 2.0).max(0.0),
            (rect.height() - self.style.viewport_padding * 2.0).max(0.0),
        )
    }

    fn visible_content_height(&self, panel_rect: Rect) -> f32 {
        (panel_rect.height() - self.style.content_padding.top - self.style.content_padding.bottom)
            .max(0.0)
    }

    fn child_measure_for_width(
        &mut self,
        fonts: &FontContext,
        panel_rect: Rect,
        right_inset: f32,
    ) -> GuiResult<Measure> {
        self.child.measure(
            fonts,
            (panel_rect.width() - self.style.content_padding.left - right_inset).max(0.0),
        )
    }

    fn build_layout(
        &self,
        panel_rect: Rect,
        child_height: f32,
        scrollbar_visible: bool,
    ) -> ScrollViewportLayout {
        let right_inset = self.right_inset(scrollbar_visible);

        let content_rect = Rect::from_xywh(
            panel_rect.left + self.style.content_padding.left,
            panel_rect.top + self.style.content_padding.top,
            (panel_rect.width() - self.style.content_padding.left - right_inset).max(0.0),
            self.visible_content_height(panel_rect),
        );

        let scrollbar_track_rect = scrollbar_visible.then(|| {
            let (lane_left, lane_width) = match self.sizing {
                ViewportSizing::Fill => {
                    let width = right_inset.max(self.style.scrollbar_width);
                    (panel_rect.right - width, width)
                }
                ViewportSizing::ExternalScrollbar { gap, .. } => (self.rect.right, gap),
            };

            let track_width = self.style.scrollbar_width.min(lane_width);
            let track_left = lane_left + (lane_width - track_width) * 0.5;
            Rect::from_xywh(
                track_left,
                panel_rect.top + self.style.scrollbar_margin,
                track_width,
                (panel_rect.height() - self.style.scrollbar_margin * 2.0).max(1.0),
            )
        });
        let offset = self.scroll.scroll_offset();
        let thumbs = scrollbar_track_rect.map(|track_rect| {
            let axis = ThumbAxis {
                track_start: track_rect.top,
                track_length: track_rect.height(),
                visible: content_rect.height(),
                content: child_height,
                min_thumb: self.style.scrollbar_min_thumb_height,
                thickness: track_rect.width(),
            };
            let thumb_rect = |thumb: ThumbSpan| {
                Rect::from_xywh(
                    track_rect.left,
                    thumb.start,
                    track_rect.width(),
                    thumb.length,
                )
            };
            (
                thumb_rect(axis.thumb(offset)),
                thumb_rect(axis.painted(offset)),
            )
        });

        ScrollViewportLayout {
            panel_rect,
            content_rect,
            total_content_height: child_height,
            scrollbar_track_rect,
            scrollbar_thumb_rect: thumbs.map(|(resting, _)| resting),
            scrollbar_painted_thumb_rect: thumbs.map(|(_, painted)| painted),
            scrollbar_hit_clip: match self.sizing {
                ViewportSizing::Fill => None,
                ViewportSizing::ExternalScrollbar { gap, .. } => Some(Rect::from_xywh(
                    self.rect.right,
                    self.rect.top,
                    gap,
                    self.rect.height(),
                )),
            },
        }
    }

    fn sync_scroll_to_focused_area(&mut self) -> bool {
        let Some(layout) = self.layout.as_ref() else {
            return false;
        };

        let Some(focused_rect) = self.child.focused_rect().or_else(|| {
            self.child.ime_cursor_area().map(|area| {
                Rect::from_xywh(area.position.x, area.position.y, area.size.0, area.size.1)
            })
        }) else {
            return false;
        };

        self.scroll.ensure_visible(
            focused_rect.top,
            focused_rect.bottom,
            (layout.content_rect().top, layout.content_rect().bottom),
        )
    }

    fn request_scroll_to_focus(&mut self) {
        self.pending_scroll_to_focus = true;
    }

    fn flush_pending_scroll_to_focus(&mut self) -> bool {
        if !self.pending_scroll_to_focus {
            return false;
        }

        let changed = self.sync_scroll_to_focused_area();

        if self.layout.is_some() {
            self.pending_scroll_to_focus = false;
        }

        changed
    }

    fn handle_child_event(
        &mut self,
        event: Event<'_>,
        request_scroll_to_focus: bool,
    ) -> Update<Message> {
        let event = if let Some(layout) = self.layout.as_ref() {
            event.with_edit_viewport(layout.content_rect())
        } else {
            event
        };
        let mut update = self.child.handle_event(event);

        if request_scroll_to_focus {
            self.request_scroll_to_focus();
        }

        update.needs_redraw |= self.flush_pending_scroll_to_focus();

        // Apply after pending focus visibility so it cannot undo deliberate
        // scrolling.
        self.consume_scroll_request(&mut update);
        update
    }

    /// Apply a child's explicit scroll request (a reveal, a page) here, at
    /// the nearest viewport, even where the offset cannot change, so that no
    /// outer viewport acts on it too. Keyboard and pointer events and
    /// accessibility actions both deliver such requests: an assistive
    /// technology selecting text out of view expects it revealed.
    fn consume_scroll_request(&mut self, update: &mut Update<Message>) {
        if let Some(request) = update.scroll_request.take() {
            let viewport = self
                .layout
                .as_ref()
                .map_or_default(|layout| layout.content_rect());
            update.needs_redraw |= self.scroll.apply_request(request, viewport);
        }
    }
}

impl<Message> Widget<Message> for ScrollViewport<Message> {
    fn flex_properties(&self) -> FlexProperties {
        match self.sizing {
            ViewportSizing::Fill => FlexProperties::default(),
            ViewportSizing::ExternalScrollbar { width, .. } => FlexProperties {
                grow: Some(0.0),
                shrink: Some(0.0),
                min_width: Some(width),
                ..Default::default()
            },
        }
    }

    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        match event {
            Event::Frame {
                now,
                window,
                scroll,
            } => {
                // Introduce this viewport to the window's native scroll host,
                // then let nested viewports register one level deeper.
                self.scroll.bind_native(scroll);
                let glided = self.scroll.advance_glide(now);
                let mut update = self.handle_child_event(
                    Event::Frame {
                        now,
                        window,
                        scroll: scroll.child(),
                    },
                    false,
                );
                update.needs_redraw |= glided;
                update
            }
            Event::CursorMoved { position, .. } | Event::PointerPosition { position } => {
                let cursor_in_bounds = self.contains_cursor_position(position);
                let scroll_changed = if matches!(event, Event::CursorMoved { .. }) {
                    self.scroll
                        .handle_cursor_moved(self.layout.as_ref(), position)
                } else {
                    self.scroll.set_pointer_position(position);
                    false
                };

                let bounds_changed = self.cursor_in_bounds != cursor_in_bounds;
                self.cursor_in_bounds = cursor_in_bounds;

                if self.scroll.is_dragging() {
                    Update::redraw_if(scroll_changed)
                } else if cursor_in_bounds
                    || (matches!(event, Event::CursorMoved { .. }) && self.child.captures_pointer())
                {
                    let mut update = self.handle_child_event(event, false);
                    update.needs_redraw |= scroll_changed || bounds_changed;
                    update
                } else {
                    let mut update = Update::redraw_if(bounds_changed);

                    if bounds_changed || matches!(event, Event::PointerPosition { .. }) {
                        update.needs_redraw |=
                            self.child.handle_event(Event::CursorLeft).needs_redraw;
                    }

                    update
                }
            }
            Event::Focused(false) | Event::WindowFocused(false) => {
                self.wheel_gesture.clear();
                self.handle_child_event(event, false)
            }
            Event::CursorLeft => {
                self.cursor_in_bounds = false;
                self.handle_child_event(event, false)
            }
            Event::MouseInput { state, button, .. } => {
                if state == ElementState::Released {
                    if self
                        .scroll
                        .handle_mouse_input(self.layout.as_ref(), state, button)
                    {
                        return Update::redraw();
                    }

                    return self.handle_child_event(event, button == MouseButton::Left);
                }

                if !self.cursor_in_bounds && !self.scroll.is_dragging() {
                    return Update::none();
                }

                if self
                    .scroll
                    .handle_mouse_input(self.layout.as_ref(), state, button)
                {
                    Update::redraw()
                } else {
                    self.handle_child_event(event, button == MouseButton::Left)
                }
            }
            Event::MouseWheel {
                delta,
                phase,
                source,
            } => {
                match self.wheel_gesture.route(phase, self.cursor_in_bounds) {
                    Some(false) => Update::none(),
                    Some(true) => {
                        let mut update = self.handle_child_event(event, false);
                        if self.wheel_gesture.claim(
                            delta,
                            0.0,
                            self.scroll.max_scroll_offset(),
                            &mut update,
                        ) {
                            update.needs_redraw |= self.scroll.handle_mouse_wheel(
                                delta,
                                source,
                                self.style.wheel_glide,
                            );
                        }
                        update
                    }
                    // Cancellation must reach nested areas even when this
                    // wrapper was not a target; no scroll delta is applied.
                    None => self.handle_child_event(event, false),
                }
            }

            Event::KeyboardInput(key_event)
                if key_event.state == ElementState::Pressed
                    && matches!(key_event.logical_key.as_ref(), Key::Named(NamedKey::Tab)) =>
            {
                self.handle_child_event(event, true)
            }

            Event::Edit {
                command: EditCommand::NextField { .. },
                ..
            } => self.handle_child_event(event, true),
            _ => self.handle_child_event(event, false),
        }
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        self.child.append_accessibility(builder, path, nodes);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        let mut update = self.child.handle_accessibility_action(path, request);

        if request.action == Action::Focus {
            self.request_scroll_to_focus();
        }

        update.needs_redraw |= self.flush_pending_scroll_to_focus();
        self.consume_scroll_request(&mut update);
        update
    }

    fn set_viewport(&mut self, viewport: Rect) {
        // While AppKit scrolls this panel, the content is painted up to the
        // panel's edges (its padding scrolls with it), so that is the area
        // where children's native views (text fields, switches) and the native
        // region's wheel routing apply. The retained path keeps publishing the
        // padded content area: children also use their viewport for selection
        // autoscroll and paging, which must stay as it was there.
        let native = self.scroll.is_native();
        let visible = self.layout.as_ref().map_or(viewport, |layout| {
            if native {
                layout.panel_rect()
            } else {
                layout.content_rect()
            }
        });
        let clip = geometry::clipped_rect(visible, viewport);
        self.scroll.set_visible_clip(clip);
        self.child.set_viewport(clip);
    }

    fn captures_pointer(&self) -> bool {
        self.child.captures_pointer()
    }

    fn has_focus(&self) -> bool {
        self.child.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
        self.child.clear_focus()
    }

    fn focus_first(&mut self) -> bool {
        let changed = self.child.focus_first();

        if changed {
            self.request_scroll_to_focus();
        }

        changed || self.flush_pending_scroll_to_focus()
    }

    fn focus_last(&mut self) -> bool {
        let changed = self.child.focus_last();

        if changed {
            self.request_scroll_to_focus();
        }

        changed || self.flush_pending_scroll_to_focus()
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        let changed = self.child.advance_focus_within(backwards);

        if changed {
            self.request_scroll_to_focus();
        }

        changed || self.flush_pending_scroll_to_focus()
    }

    fn should_dispatch_tab_to_focused_child(&self, backwards: bool) -> bool {
        self.child.should_dispatch_tab_to_focused_child(backwards)
    }

    fn frame_request(&self) -> FrameRequest {
        self.child
            .frame_request()
            .merge(self.scroll.frame_request())
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        let width = match self.sizing {
            ViewportSizing::Fill => available_width,
            ViewportSizing::ExternalScrollbar { width, .. } => width,
        };

        let panel_rect = self.panel_rect_for(Rect::from_xywh(0.0, 0.0, width, 0.0));
        let child = self.child_measure_for_width(fonts, panel_rect, self.right_inset(true))?;
        Ok(Measure {
            width,
            height: child.height
                + self.style.viewport_padding * 2.0
                + self.style.content_padding.top
                + self.style.content_padding.bottom,
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        let panel_rect = self.panel_rect_for(rect);
        let visible_content_height = self.visible_content_height(panel_rect);

        let mut child_measure =
            self.child_measure_for_width(fonts, panel_rect, self.right_inset(false))?;
        let mut scrollbar_visible = child_measure.height > visible_content_height;

        if scrollbar_visible && matches!(self.sizing, ViewportSizing::Fill) {
            child_measure =
                self.child_measure_for_width(fonts, panel_rect, self.right_inset(true))?;
            scrollbar_visible = child_measure.height > visible_content_height;

            if !scrollbar_visible {
                child_measure =
                    self.child_measure_for_width(fonts, panel_rect, self.right_inset(false))?;
            }
        }

        let mut layout = self.build_layout(panel_rect, child_measure.height, scrollbar_visible);

        if self.scroll.sync_layout(
            layout.content_rect(),
            child_measure.height,
            layout.max_scroll_offset(),
        ) {
            layout = self.build_layout(panel_rect, child_measure.height, scrollbar_visible);
        }

        self.layout = Some(layout.clone());

        if self.flush_pending_scroll_to_focus() {
            self.scroll.sync_layout(
                layout.content_rect(),
                child_measure.height,
                layout.max_scroll_offset(),
            );
            layout = self.build_layout(panel_rect, child_measure.height, scrollbar_visible);
            self.layout = Some(layout.clone());
        }

        let child_rect = Rect::from_xywh(
            layout.content_rect().left,
            layout.content_rect().top - self.scroll.scroll_offset(),
            layout.content_rect().width(),
            child_measure.height,
        );

        self.child.layout(fonts, child_rect)?;
        self.scroll.did_layout();
        self.layout = Some(layout);
        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        if let Some(layout) = self.layout.as_ref() {
            let save_count = canvas.save();
            let panel_rect = layout.panel_rect();

            // As in the scroll panel: scrolled content stays visible up to the
            // panel's edges, but elastic overscroll must not show it through
            // the focus-ring bleed outside the panel.
            let clip_rect = if self.scroll.is_native() {
                panel_rect
            } else {
                Rect::from_xywh(
                    panel_rect.left - SCROLL_VIEWPORT_CLIP_BLEED,
                    panel_rect.top - SCROLL_VIEWPORT_CLIP_BLEED,
                    panel_rect.width() + SCROLL_VIEWPORT_CLIP_BLEED * 2.0,
                    panel_rect.height() + SCROLL_VIEWPORT_CLIP_BLEED * 2.0,
                )
            };

            canvas.clip_rect(clip_rect, false);
            let result = self.child.draw(canvas, fonts, caret_visible);
            canvas.restore_to_count(save_count);
            result?;

            if let Some(track_rect) = layout.scrollbar_track_rect {
                let mut track = Paint::default();
                track.set_anti_alias(true);
                track.set_color(self.style.scrollbar_track);

                canvas.draw_round_rect(
                    track_rect,
                    self.style.scrollbar_radius,
                    self.style.scrollbar_radius,
                    &track,
                );

                if let Some(thumb_rect) = layout.scrollbar_painted_thumb_rect {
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

            Ok(())
        } else {
            self.child.draw(canvas, fonts, caret_visible)
        }
    }

    fn ime_allowed(&self) -> bool {
        self.child.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        self.child.ime_cursor_area()
    }

    fn contains_focused_text(&self, position: Point) -> bool {
        self.layout.as_ref().is_some_and(|layout| {
            layout.panel_rect().contains(position) && !layout.scrollbar_track_contains(position)
        }) && self.child.contains_focused_text(position)
    }

    fn editing(&self) -> Option<EditingContext> {
        self.child.editing()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.child.focused_rect()
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.cursor_in_bounds || self.scroll.is_dragging() {
            self.child.cursor_icon()
        } else {
            CursorIcon::Default
        }
    }
}
