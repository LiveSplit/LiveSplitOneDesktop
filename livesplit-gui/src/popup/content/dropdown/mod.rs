//! Dropdown content, including wrapped row measurement, scrolling and selection.
//!
//! The request supplies items, style and initial selection. Native window creation,
//! owner focus and deferred closure belong to the window/runner layers; input
//! positions here must already be in popup-local logical coordinates.
//! Live scrollbar styling uses the originating runtime's reader, independently of
//! the request's captured row colors, font settings and initial selection. Labels
//! and row style are immutable for the open popup; model changes create a new
//! request. Row measurements are cached separately for input and actual painting
//! widths so native size rounding cannot cause alternating full-list reflows.

use crate::{
    AccessibilityBuilder, FontContext, FrameRequest, GuiResult, PopupValue, ScrollFrame, Window,
    accesskit::{ActionRequest, NodeId},
    appearance::theme::{Appearance, AppearanceHandle},
    graphics::{Canvas, Color, Paint, Point, Rect},
    interaction::{
        bindings::popup,
        events::{
            CursorIcon, ElementState, KeyEvent, MouseButton, MouseScrollDelta, ScrollSource,
            TouchPhase,
        },
        list_navigation::{RowBoundary, RowDirection, adjacent_row},
        scroll::{Glide, visible_document_offset, wheel},
    },
    popup::{
        PopupChrome, PopupUpdate,
        content::{
            Input, KeyboardReturn, PopupAccessibilityInputs, PopupContent, PopupPaintInputs,
            dropdown::cache::RowMetrics,
        },
        drawing::{
            build_paragraph, clip_to_popup_panel, draw_popup_border, draw_popup_panel_fill,
            draw_popup_shadow, material::Backdrop,
        },
    },
    text::{editing::bindings as edit_bindings, editor::EditCommand},
    widgets::{
        DropdownPopupRequest, Event,
        containers::viewports::scrollbar::{HitArea, Press, Scrollbar},
        controls::text_input::suggestion_request::SuggestionRequest,
    },
};
use dpi::LogicalSize;
#[cfg(test)]
use std::cell::Cell;
use std::{cell::Ref, time::Instant};

mod accessibility;
mod cache;

#[cfg(test)]
mod tests;

impl SuggestionRequest {
    pub(crate) fn into_dropdown(
        self,
        appearance: &AppearanceHandle,
        wheel_glides: bool,
    ) -> DropdownPopupRequest {
        DropdownPopupRequest {
            hints: Default::default(),
            items: self.items,
            selected: self.selected,
            anchor: self.anchor,
            style: appearance.get().dropdown_style_with_wheel(wheel_glides),
        }
    }
}

enum Purpose {
    Selection,
    Suggestions,
}

impl Purpose {
    fn input_kind(&self) -> popup::Kind {
        match self {
            Self::Selection => popup::Kind::Selection,
            Self::Suggestions => popup::Kind::Suggestions,
        }
    }

    fn result(&self, index: usize) -> PopupValue {
        match self {
            Self::Selection => PopupValue::Dropdown(index),
            Self::Suggestions => PopupValue::Suggestion(index),
        }
    }
}

/// Measure labels with the same padding whether the list fits or scrolls,
/// so adding an option cannot change how the other labels wrap.
struct RowLayout {
    label_left: f32,
    label_width: f32,
    scrollbar_left: f32,
}

pub(crate) struct DropdownPopup {
    purpose: Purpose,
    pointer: popup::Pointer,
    // Observe expensive shaping in performance regressions without timing limits
    // or adding instrumentation to the production input/paint paths.
    #[cfg(test)]
    measured_rows: Cell<usize>,
    #[cfg(test)]
    painted_rows: Cell<usize>,
    request: DropdownPopupRequest,
    // Keep derived cache storage out of the native-popup enum footprint.
    // This allocation happens only when opening a popup.
    cache: Box<cache::State>,
    hovered_index: Option<usize>,
    active_index: Option<usize>,
    cursor_position: Option<Point>,
    scroll_offset: f32,
    // Wheel notches gliding toward their target (see `scroll::Glide`).
    // Explicit moves (keyboard selection, scrollbar drags and clicks) cancel it.
    glide: Glide,
    scrollbar_drag_thumb_offset_y: Option<f32>,
    // Keep measurement tied to the originating runtime, including input paths
    // outside painting. None explicitly selects the fixed-row fallback.
    fonts: Option<FontContext>,
    // Measurement, hit testing and paint sample the same owner's live panel
    // defaults at their existing boundaries, without changing captured row style.
    appearance: AppearanceHandle,
}

impl PopupContent for DropdownPopup {
    fn panel_fill(&self, _appearance: Appearance) -> Color {
        self.request.style.colors.popup_fill
    }

    fn logical_size(&self) -> LogicalSize<f64> {
        LogicalSize::new(
            f64::from(self.request.anchor.rect.width()).max(1.0),
            self.popup_height(),
        )
    }

    fn input(&mut self, input: Input<'_>) -> PopupUpdate {
        match input.into_event() {
            Event::WindowFocused(focused) => self.handle_focused(focused),
            Event::CursorMoved { position, .. } => self.handle_cursor_moved(position),
            Event::CursorLeft => self.handle_cursor_left(),
            Event::MouseInput {
                state,
                button,
                position,
                ..
            } => self.mouse_input_at(state, button, position),
            Event::MouseWheel {
                delta,
                phase,
                source,
            } => self.handle_mouse_wheel(delta, phase, source),
            Event::KeyboardInput(key) => self.handle_keyboard_input(key),
            Event::Edit {
                command, repeat, ..
            } => self.handle_edit_command(command, repeat),
            _ => PopupUpdate::none(),
        }
    }

    fn frame_request(&self) -> FrameRequest {
        FrameRequest::new(self.glide.is_active(), None)
    }

    fn admitted_frame(
        &mut self,
        now: Instant,
        _window: &Window,
        _scroll: ScrollFrame<'_>,
    ) -> PopupUpdate {
        self.advance_glide(now);
        PopupUpdate::none()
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

    fn return_key_to_owner(&self, event: &KeyEvent) -> Option<KeyboardReturn> {
        self.keyboard_return(popup::key_action(self.purpose.input_kind(), event))
    }

    fn return_edit_to_owner(&self, command: EditCommand, repeat: bool) -> Option<KeyboardReturn> {
        self.keyboard_return(edit_bindings::popup::edit_action(
            self.purpose.input_kind(),
            command,
            repeat,
        ))
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        _caret_visible: bool,
        paint: PopupPaintInputs<'_>,
    ) -> GuiResult<()> {
        Self::render(
            self,
            canvas,
            fonts,
            width,
            height,
            paint.material,
            paint.chrome,
        )
    }

    fn cursor_icon(&self) -> CursorIcon {
        Self::cursor_icon(self)
    }
}

impl DropdownPopup {
    // Bound popup height by nominal rows; wrapped rows consume the same viewport
    // and scroll rather than expanding a font catalog into a screen-sized window.
    const MAX_VISIBLE_ITEMS: usize = 10;

    pub(crate) fn new(
        request: DropdownPopupRequest,
        fonts: Option<FontContext>,
        appearance: AppearanceHandle,
    ) -> Self {
        let active_index = request
            .selected
            .or_else(|| (!request.items.is_empty()).then_some(0));

        let mut popup = Self {
            purpose: Purpose::Selection,
            pointer: popup::Pointer::default(),
            #[cfg(test)]
            measured_rows: Cell::new(0),
            #[cfg(test)]
            painted_rows: Cell::new(0),
            cache: Box::default(),
            request,
            hovered_index: None,
            active_index,
            cursor_position: None,
            scroll_offset: 0.0,
            glide: Glide::default(),
            scrollbar_drag_thumb_offset_y: None,
            fonts,
            appearance,
        };

        if let Some(index) = popup.active_index {
            popup.scroll_to_item(index);
        }

        popup
    }

    pub(crate) fn suggestions(
        request: DropdownPopupRequest,
        fonts: Option<FontContext>,
        appearance: AppearanceHandle,
    ) -> Self {
        let selected = request.selected;
        let mut popup = Self::new(request, fonts, appearance);
        popup.active_index = selected;
        // Indices refer to the opener's captured suggestion-action snapshot,
        // rather than to a mutable DropdownHandle owned by another control.
        popup.purpose = Purpose::Suggestions;
        popup
    }

    /// Borrow immutable opening data for native placement.
    /// Changing row content requires a fresh popup so retained measurements stay valid.
    pub(crate) fn request(&self) -> &DropdownPopupRequest {
        &self.request
    }

    pub(crate) fn popup_height(&self) -> f64 {
        self.metrics().viewport_height as f64
    }

    fn max_scroll_offset(&self) -> f32 {
        let metrics = self.metrics();
        (metrics.total_height - metrics.viewport_height).max(0.0)
    }

    fn clamp_scroll_offset(&mut self) {
        self.scroll_offset = self.scroll_offset.clamp(0.0, self.max_scroll_offset());
    }

    fn scroll_to_item(&mut self, index: usize) {
        let (item_top, item_height, viewport_height) = {
            let metrics = self.metrics();
            let Some(&item_top) = metrics.item_tops.get(index) else {
                return;
            };

            let Some(&item_height) = metrics.item_heights.get(index) else {
                return;
            };

            (item_top, item_height, metrics.viewport_height)
        };

        let item_bottom = item_top + item_height;

        // Revealing the selected row is an explicit move, also when it is
        // already visible: a glide must not carry it out of view afterwards.
        self.glide.cancel();
        self.scroll_offset =
            visible_document_offset(self.scroll_offset, item_top, item_bottom, viewport_height);

        self.clamp_scroll_offset();
    }

    pub(crate) fn handle_mouse_wheel(
        &mut self,
        delta: &MouseScrollDelta,
        _phase: TouchPhase,
        source: ScrollSource,
    ) -> PopupUpdate {
        let scroll_amount = match delta {
            // Even though rows may wrap to multiple lines, wheel "line" deltas
            // should still feel like advancing by roughly one nominal row.
            MouseScrollDelta::LineDelta { lines: (_, y), .. } => {
                *y * self.request.style.popup_item_height
            }
            MouseScrollDelta::PixelDelta(delta) => delta.y as f32,
        };

        // Whole notches glide on the following frames where the platform and
        // the motion preference allow it; everything else lands at once.
        if self.request.style.wheel_glide && wheel::glides(delta, source) {
            let changed =
                self.glide
                    .push(-scroll_amount, self.scroll_offset, self.max_scroll_offset());
            return PopupUpdate::from(changed);
        }
        self.glide.cancel();

        let next_scroll_offset =
            (self.scroll_offset - scroll_amount).clamp(0.0, self.max_scroll_offset());
        let changed = (next_scroll_offset - self.scroll_offset).abs() > f32::EPSILON;
        self.scroll_offset = next_scroll_offset;
        PopupUpdate::from(changed)
    }

    /// Move the rows to where a wheel glide is at `now`.
    pub(crate) fn advance_glide(&mut self, now: Instant) {
        if let Some(offset) = self
            .glide
            .advance(now, self.scroll_offset, self.max_scroll_offset())
        {
            self.scroll_offset = offset;
            // The rows move under a pointer that may hold still, so the row
            // beneath it changes without a cursor event.
            let width = self.request.anchor.rect.width();
            let hovered = self
                .cursor_position
                .and_then(|position| self.row_under_pointer(width, position));
            self.apply_hover(hovered);
        }
    }

    pub(crate) fn handle_focused(&mut self, focused: bool) -> PopupUpdate {
        if focused {
            PopupUpdate::none()
        } else {
            PopupUpdate::close()
        }
    }

    pub(crate) fn handle_cursor_moved(&mut self, position: Point) -> PopupUpdate {
        let width = self.request.anchor.rect.width();
        let bar = self.scrollbar_layout(width);
        let was_highlighted = bar.is_some_and(|bar| self.bar_highlighted(bar));
        self.cursor_position = Some(position);
        let previous_hovered = self.hovered_index;
        let previous_scroll_offset = self.scroll_offset;

        if let Some(thumb_offset_y) = self.scrollbar_drag_thumb_offset_y
            && let Some(bar) = bar
        {
            // The pointer owns the offset while it drags.
            self.glide.cancel();
            self.scroll_offset = bar.offset_for_drag(position.y, thumb_offset_y);
        }

        let hovered = self.row_under_pointer(width, position);
        let changed = was_highlighted != bar.is_some_and(|bar| self.bar_highlighted(bar))
            || hovered != previous_hovered
            || (self.scroll_offset - previous_scroll_offset).abs() > f32::EPSILON;
        self.apply_hover(hovered);

        PopupUpdate::from(changed)
    }

    pub(crate) fn handle_cursor_left(&mut self) -> PopupUpdate {
        let highlighted = self.scrollbar_highlighted();
        self.cursor_position = None;
        let row_changed = self.hovered_index.take().is_some();
        PopupUpdate::from(row_changed || highlighted != self.scrollbar_highlighted())
    }

    /// The row under the pointer at `position`, unless the pointer is on the
    /// scrollbar or dragging it.
    fn row_under_pointer(&self, width: f32, position: Point) -> Option<usize> {
        if self.scrollbar_drag_thumb_offset_y.is_some() {
            None
        } else {
            self.hit_test(width, position)
        }
    }

    /// Show `hovered` as the pointer's row; a hovered row also becomes the
    /// active one, as with keyboard selection.
    fn apply_hover(&mut self, hovered: Option<usize>) {
        self.hovered_index = hovered;
        if hovered.is_some() {
            self.active_index = hovered;
        }
    }

    pub(crate) fn handle_mouse_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
    ) -> PopupUpdate {
        let gesture = self
            .pointer
            .action(self.purpose.input_kind(), state, button);

        match gesture {
            popup::PointerAction::Track => {
                let width = self.request.anchor.rect.width();

                let Some(position) = self.cursor_position else {
                    return PopupUpdate::none();
                };
                if let Some(press) = self
                    .scrollbar_layout(width)
                    .and_then(|bar| bar.press(position))
                {
                    self.pointer.cancel();
                    self.glide.cancel();
                    self.hovered_index = None;
                    return match press {
                        Press::Grab(grab) => {
                            self.scrollbar_drag_thumb_offset_y = Some(grab);
                            PopupUpdate::redraw_popup()
                        }
                        Press::Jump(offset) => {
                            let changed = (offset - self.scroll_offset).abs() > f32::EPSILON;
                            self.scroll_offset = offset;
                            PopupUpdate::from(changed)
                        }
                    };
                }

                if let Some(index) = self.hit_test(width, position) {
                    let changed = self.active_index != Some(index);
                    self.active_index = Some(index);
                    PopupUpdate::from(changed)
                } else {
                    PopupUpdate::none()
                }
            }
            popup::PointerAction::Accept => {
                let was_dragging = self.scrollbar_drag_thumb_offset_y.take().is_some();

                if was_dragging {
                    return PopupUpdate::redraw_popup();
                }

                self.cursor_position
                    .and_then(|position| self.hit_test(self.request.anchor.rect.width(), position))
                    .map_or_else(PopupUpdate::none, |index| {
                        PopupUpdate::close_with_owner_redraw()
                            .with_result(self.purpose.result(index))
                    })
            }
            popup::PointerAction::Cancel => PopupUpdate::close(),
            popup::PointerAction::None => {
                let was_dragging = state == ElementState::Released
                    && button == MouseButton::Left
                    && self.scrollbar_drag_thumb_offset_y.take().is_some();
                PopupUpdate::from(was_dragging)
            }
        }
    }

    /// A mouse button event, at its own `position` when it carries one.
    pub(crate) fn mouse_input_at(
        &mut self,
        state: ElementState,
        button: MouseButton,
        position: Option<Point>,
    ) -> PopupUpdate {
        // A press may arrive before any motion (or immediately after a
        // surface leave on Wayland). Use its own coordinates for the hit and
        // land a captured drag at the position of the final release.
        let moved = position
            .filter(|point| Some(*point) != self.cursor_position)
            .is_some_and(|point| self.handle_cursor_moved(point).redraw_popup);
        let mut update = self.handle_mouse_input(state, button);
        update.redraw_popup |= moved;
        update
    }

    pub(crate) fn handle_edit_command(
        &mut self,
        command: EditCommand,
        repeat: bool,
    ) -> PopupUpdate {
        self.handle_key_action(edit_bindings::popup::edit_action(
            self.purpose.input_kind(),
            command,
            repeat,
        ))
    }

    fn keyboard_return(&self, action: popup::KeyAction) -> Option<KeyboardReturn> {
        match action {
            popup::KeyAction::Edit => Some(KeyboardReturn { result: None }),
            popup::KeyAction::AcceptAndEdit => Some(KeyboardReturn {
                result: self
                    .commit_active_selection()
                    .map(|index| self.purpose.result(index)),
            }),
            _ => None,
        }
    }

    pub(crate) fn handle_keyboard_input(&mut self, event: &KeyEvent) -> PopupUpdate {
        if event.state != ElementState::Pressed {
            return PopupUpdate::none();
        }

        self.handle_key_action(popup::key_action(self.purpose.input_kind(), event))
    }

    fn handle_key_action(&mut self, action: popup::KeyAction) -> PopupUpdate {
        match action {
            popup::KeyAction::Cancel => PopupUpdate::close(),
            popup::KeyAction::Next => PopupUpdate::from(self.move_active(RowDirection::Next)),
            popup::KeyAction::Previous => {
                PopupUpdate::from(self.move_active(RowDirection::Previous))
            }
            popup::KeyAction::First => {
                let changed = self.active_index != Some(0) || self.hovered_index.is_some();
                self.active_index = (!self.request.items.is_empty()).then_some(0);

                if let Some(index) = self.active_index {
                    self.scroll_to_item(index);
                }

                self.hovered_index = None;
                PopupUpdate::from(changed)
            }
            popup::KeyAction::Last => {
                let last = self.request.items.len().checked_sub(1);
                let changed = last.is_some_and(|index| {
                    self.active_index != Some(index) || self.hovered_index.is_some()
                });
                self.active_index = last;

                if let Some(index) = self.active_index {
                    self.scroll_to_item(index);
                }

                self.hovered_index = None;
                PopupUpdate::from(changed)
            }
            popup::KeyAction::Accept => {
                if let Some(index) = self.commit_active_selection() {
                    PopupUpdate::close_with_owner_redraw().with_result(self.purpose.result(index))
                } else {
                    PopupUpdate::close()
                }
            }
            _ => PopupUpdate::none(),
        }
    }

    pub(crate) fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        material: bool,
        chrome: PopupChrome,
    ) -> GuiResult<()> {
        let style = &self.request.style;
        let backdrop =
            Backdrop::for_content(style.colors.popup_fill, self.appearance.get(), material);
        canvas.clear(Color::TRANSPARENT);

        let panel_rect = Rect::from_xywh(0.0, 0.0, width, height);
        let radius = chrome.radius(style.popup_border_radius);
        let _panel = clip_to_popup_panel(canvas, panel_rect, radius);

        draw_popup_shadow(
            canvas,
            Rect::from_xywh(
                panel_rect.left + style.popup_shadow_offset.x,
                panel_rect.top + style.popup_shadow_offset.y,
                panel_rect.width(),
                panel_rect.height(),
            ),
            radius,
            style.popup_shadow,
            chrome.shadow(true),
            material,
        );

        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_color(style.colors.popup_fill);
        draw_popup_panel_fill(canvas, panel_rect, radius, &fill, backdrop);

        draw_popup_border(
            canvas,
            panel_rect,
            radius,
            style.popup_border_width,
            style.colors.popup_border,
            chrome.border,
            backdrop,
        );

        let save_count = canvas.save();
        canvas.clip_rect(panel_rect, true);
        let row = self.row_layout(width);
        let metrics = self.cache.paint_measurements.get(
            Some(fonts),
            cache::Key {
                label_width: row.label_width,
                item_count: self.request.items.len(),
            },
            || self.metrics_with_width_and_fonts(row.label_width, fonts),
        );

        let visible = metrics.visible_rows(self.scroll_offset, height);
        self.cache
            .visible_paragraphs
            .prepare(fonts, row.label_width, visible.clone());

        for index in visible {
            let item = &self.request.items[index];
            let item_rect = self.item_rect_with_metrics(index, width, &metrics);

            if item_rect.bottom <= panel_rect.top || item_rect.top >= panel_rect.bottom {
                continue;
            }

            let (fill, text_color) = if self.hovered_index == Some(index) {
                (
                    Some(backdrop.hover_row(style.colors.popup_hover_fill)),
                    style.colors.popup_hover_text,
                )
            } else if self.active_index == Some(index) {
                (
                    Some(style.colors.popup_selected_fill),
                    style.colors.popup_selected_text,
                )
            } else if self.request.hints.get(index).is_some() {
                (None, style.colors.disabled_text)
            } else {
                (None, style.colors.text)
            };

            if let Some(fill) = fill {
                let mut row_fill = Paint::default();
                row_fill.set_anti_alias(true);
                row_fill.set_color(fill);
                canvas.draw_rect(item_rect, &row_fill);
            }

            let paragraph = self.cache.visible_paragraphs.get(index, text_color, || {
                #[cfg(test)]
                self.painted_rows.set(self.painted_rows.get() + 1);
                build_paragraph(
                    fonts,
                    item,
                    style.font_size,
                    style.font_families,
                    text_color,
                    row.label_width,
                )
            });
            let text_y = item_rect.top + ((item_rect.height() - paragraph.height()) * 0.5).max(0.0);
            paragraph.paint(canvas, Point::new(row.label_left, text_y));
        }

        canvas.restore_to_count(save_count);
        self.draw_scrollbar(canvas, width);

        Ok(())
    }

    pub(crate) fn cursor_icon(&self) -> CursorIcon {
        if self.scrollbar_drag_thumb_offset_y.is_some()
            || self.cursor_position.is_some_and(|point| {
                self.scrollbar_contains(self.request.anchor.rect.width(), point)
            })
        {
            CursorIcon::Default
        } else {
            CursorIcon::Pointer
        }
    }

    fn item_rect_with_metrics(&self, index: usize, width: f32, metrics: &RowMetrics) -> Rect {
        let item_top = metrics.item_tops.get(index).copied().unwrap_or(0.0);
        let item_height = metrics
            .item_heights
            .get(index)
            .copied()
            .unwrap_or(self.request.style.popup_item_height);
        Rect::from_xywh(0.0, item_top - self.scroll_offset, width, item_height)
    }

    fn hit_test(&self, width: f32, point: Point) -> Option<usize> {
        let metrics = self.metrics();

        if point.x < 0.0
            || point.x > width
            || point.y < 0.0
            || point.y > metrics.viewport_height
            || self.scrollbar_contains(width, point)
        {
            return None;
        }

        let content_y = point.y + self.scroll_offset;
        metrics
            .item_tops
            .iter()
            .zip(&metrics.item_heights)
            .position(|(&top, &height)| content_y >= top && content_y < top + height)
    }

    fn move_active(&mut self, direction: RowDirection) -> bool {
        // No active row means Down starts at the first row and Up at the last,
        // including a pointer-opened suggestion list that has not been hovered.
        // Selection publication stays deferred until acceptance.
        let Some(next) = adjacent_row(
            self.active_index,
            self.request.items.len(),
            direction,
            RowBoundary::Wrap,
        ) else {
            return false;
        };

        let changed = self.active_index != Some(next) || self.hovered_index.is_some();
        self.active_index = Some(next);
        self.scroll_to_item(next);
        self.hovered_index = None;
        changed
    }

    fn commit_active_selection(&self) -> Option<usize> {
        self.active_index
            .filter(|index| *index < self.request.items.len())
    }

    fn row_layout(&self, width: f32) -> RowLayout {
        let padding = self.request.style.popup_item_padding_x.max(0.0);
        let trailing = padding.max(
            self.appearance
                .get()
                .panel_style_with_wheel(self.request.style.wheel_glide)
                .scrollbar_width,
        );
        let scrollbar_left = (width - trailing).max(0.0);
        RowLayout {
            label_left: padding,
            label_width: (scrollbar_left - padding).max(1.0),
            scrollbar_left,
        }
    }

    fn draw_scrollbar(&self, canvas: &Canvas, width: f32) {
        if let Some(bar) = self.scrollbar_layout(width) {
            bar.draw(
                canvas,
                &self
                    .appearance
                    .get()
                    .panel_style_with_wheel(self.request.style.wheel_glide),
                self.bar_highlighted(bar),
            );
        }
    }

    fn bar_highlighted(&self, bar: Scrollbar) -> bool {
        bar.highlighted(
            self.cursor_position,
            self.scrollbar_drag_thumb_offset_y.is_some(),
        )
    }

    fn scrollbar_highlighted(&self) -> bool {
        self.scrollbar_layout(self.request.anchor.rect.width())
            .is_some_and(|bar| self.bar_highlighted(bar))
    }

    fn scrollbar_layout(&self, width: f32) -> Option<Scrollbar> {
        let metrics = self.metrics();
        if metrics.total_height - metrics.viewport_height <= f32::EPSILON {
            return None;
        }
        let panel_style = self
            .appearance
            .get()
            .panel_style_with_wheel(self.request.style.wheel_glide);
        let left = self.row_layout(width).scrollbar_left;
        let right = (width - self.request.style.popup_border_width).max(left);
        Some(Scrollbar::vertical_in_lane(
            Rect::new(left, 0.0, right, metrics.viewport_height),
            metrics.viewport_height,
            metrics.total_height,
            self.scroll_offset,
            &panel_style,
            HitArea::Exact,
        ))
    }

    fn scrollbar_contains(&self, width: f32, point: Point) -> bool {
        self.scrollbar_layout(width)
            .is_some_and(|bar| bar.track_contains(point))
    }

    fn metrics(&self) -> Ref<'_, RowMetrics> {
        let row = self.row_layout(self.request.anchor.rect.width());
        self.cache.measurements.get(
            self.fonts.as_ref(),
            cache::Key {
                label_width: row.label_width,
                item_count: self.request.items.len(),
            },
            || match &self.fonts {
                Some(fonts) => self.metrics_with_width_and_fonts(row.label_width, fonts),
                None => self.metrics_without_fonts(),
            },
        )
    }

    fn metrics_without_fonts(&self) -> RowMetrics {
        let count = self.request.items.len();
        let item_height = self.request.style.popup_item_height;
        let item_tops = (0..count)
            .map(|index| index as f32 * item_height)
            .collect::<Vec<_>>();
        let item_heights = vec![item_height; count];
        let total_height = count as f32 * item_height;
        let viewport_height = total_height
            .min(item_height * Self::MAX_VISIBLE_ITEMS as f32)
            .max(1.0);
        RowMetrics {
            item_tops,
            item_heights,
            total_height,
            viewport_height,
        }
    }

    fn metrics_with_width_and_fonts(&self, text_width: f32, fonts: &FontContext) -> RowMetrics {
        #[cfg(test)]
        self.measured_rows
            .set(self.measured_rows.get() + self.request.items.len());
        let mut item_tops = Vec::with_capacity(self.request.items.len());
        let mut item_heights = Vec::with_capacity(self.request.items.len());
        let mut cursor_y = 0.0;

        for item in &self.request.items {
            item_tops.push(cursor_y);

            let paragraph = build_paragraph(
                fonts,
                item,
                self.request.style.font_size,
                self.request.style.font_families,
                self.request.style.colors.text,
                text_width,
            );

            // Wrapped dropdown text already paints using paragraph height. The
            // popup must therefore measure rows from that same paragraph height
            // as well, otherwise hit testing and clipping still assume the old
            // single-line row size and the text visibly spills out of its slot.
            let item_height = self.request.style.popup_item_height.max(paragraph.height());
            item_heights.push(item_height);
            cursor_y += item_height;
        }

        let total_height = cursor_y.max(0.0);
        let min_viewport_height = self.request.style.popup_item_height.max(1.0);
        let max_viewport_height =
            self.request.style.popup_item_height * Self::MAX_VISIBLE_ITEMS as f32;
        let viewport_height = total_height
            .min(max_viewport_height)
            .max(min_viewport_height);

        RowMetrics {
            item_tops,
            item_heights,
            total_height,
            viewport_height,
        }
    }
}
