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
    AccessibilityBuilder, ClickSettings, FontContext, GuiResult, PopupValue, Window,
    accesskit::{ActionRequest, NodeId},
    graphics::{Canvas, Color, Paint, Point, Rect},
    input::{
        CursorIcon, ElementState, KeyEvent, MouseButton, MouseScrollDelta, ScrollSource, TouchPhase,
    },
    list_navigation::{RowBoundary, RowDirection, adjacent_row},
    platform::input::{popup, wheel},
    popup_runtime::{
        PopupUpdate,
        content::{KeyboardReturn, PopupAccessibilityInputs, PopupContent, PopupPaintInputs},
        drawing::{
            build_paragraph, clip_to_popup_panel, draw_popup_border, draw_popup_panel_fill,
            draw_popup_shadow,
        },
        dropdown::cache::RowMetrics,
        geometry::rect_contains,
        material::Backdrop,
    },
    scroll::Glide,
    text_input::{EditCommand, KillBuffer},
    theme::{Appearance, AppearanceHandle},
    widgets::DropdownPopupRequest,
};
use dpi::{LogicalSize, PhysicalPosition};
#[cfg(test)]
use std::cell::Cell;
use std::{cell::Ref, time::Instant};

mod accessibility;
mod cache;

#[cfg(test)]
mod tests;

/// Plain text suggestions use the same bounded, scrollable list as a dropdown.
/// Capture geometry at the caller; resolve popup colors at preparation. The
/// popup manager resolves native ownership from the opener's window.
pub(crate) struct SuggestionRequest {
    pub items: Vec<String>,
    pub selected: Option<usize>,
    pub logical_position: Point,
    pub screen_position: PhysicalPosition<i32>,
    pub logical_width: f64,
}

impl SuggestionRequest {
    pub(crate) fn capture(
        window: &Window,
        items: Vec<String>,
        selected: Option<usize>,
        anchor: Rect,
    ) -> Self {
        let origin = window.surface_screen_position();
        let scale = window.scale_factor();
        Self {
            items,
            selected,
            logical_position: Point::new(anchor.left, anchor.bottom),
            screen_position: PhysicalPosition::new(
                origin.x + (anchor.left as f64 * scale).round() as i32,
                origin.y + (anchor.bottom as f64 * scale).round() as i32,
            ),
            logical_width: anchor.width() as f64,
        }
    }

    pub(crate) fn into_dropdown(self, appearance: &AppearanceHandle) -> DropdownPopupRequest {
        DropdownPopupRequest {
            hints: Default::default(),
            items: self.items,
            selected: self.selected,
            logical_position: self.logical_position,
            screen_position: self.screen_position,
            logical_width: self.logical_width,
            style: appearance.get().dropdown_style(),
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
            Self::Suggestions => PopupValue::Menu(index),
        }
    }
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
    cursor_position: Point,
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
        LogicalSize::new(self.request.logical_width.max(1.0), self.popup_height())
    }

    fn handle_focused(&mut self, focused: bool) -> PopupUpdate {
        Self::handle_focused(self, focused)
    }

    fn handle_cursor_moved(&mut self, position: Point) -> PopupUpdate {
        Self::handle_cursor_moved(self, position)
    }

    fn handle_mouse_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
        _click_settings: ClickSettings,
    ) -> PopupUpdate {
        Self::handle_mouse_input(self, state, button)
    }

    fn handle_mouse_wheel(
        &mut self,
        delta: &MouseScrollDelta,
        phase: TouchPhase,
        source: ScrollSource,
    ) -> PopupUpdate {
        Self::handle_mouse_wheel(self, delta, phase, source)
    }

    fn animating(&self) -> bool {
        self.glide.is_active()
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

    fn advance_frame(&mut self, now: Instant) {
        if let Some(offset) = self
            .glide
            .advance(now, self.scroll_offset, self.max_scroll_offset())
        {
            self.scroll_offset = offset;
            // The rows move under a pointer that may hold still, so the row
            // beneath it changes without a cursor event.
            let width = self.request.logical_width as f32;
            let hovered = self.row_under_pointer(width, self.cursor_position);
            self.apply_hover(hovered);
        }
    }

    fn handle_keyboard_input(&mut self, event: &KeyEvent) -> PopupUpdate {
        Self::handle_keyboard_input(self, event)
    }

    fn return_key_to_owner(&self, event: &KeyEvent) -> Option<KeyboardReturn> {
        self.keyboard_return(popup::key_action(self.purpose.input_kind(), event))
    }

    fn return_edit_to_owner(&self, command: EditCommand, repeat: bool) -> Option<KeyboardReturn> {
        self.keyboard_return(popup::edit_action(
            self.purpose.input_kind(),
            command,
            repeat,
        ))
    }

    fn handle_edit_command(
        &mut self,
        command: EditCommand,
        repeat: bool,
        _: &KillBuffer,
    ) -> PopupUpdate {
        self.handle_key_action(popup::edit_action(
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
        Self::render(self, canvas, fonts, width, height, paint.material)
    }

    fn cursor_icon(&self) -> CursorIcon {
        Self::cursor_icon(self)
    }
}

struct DropdownScrollbarLayout {
    track_rect: Rect,
    thumb_rect: Rect,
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
            cursor_position: Point::new(0.0, 0.0),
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
        if item_top < self.scroll_offset {
            self.scroll_offset = item_top;
        } else if item_bottom > self.scroll_offset + viewport_height {
            self.scroll_offset = item_bottom - viewport_height;
        }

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

    pub(crate) fn handle_focused(&mut self, focused: bool) -> PopupUpdate {
        if focused {
            PopupUpdate::none()
        } else {
            PopupUpdate::close()
        }
    }

    pub(crate) fn handle_cursor_moved(&mut self, position: Point) -> PopupUpdate {
        self.cursor_position = position;
        let width = self.request.logical_width as f32;
        let previous_hovered = self.hovered_index;
        let previous_scroll_offset = self.scroll_offset;

        if let Some(thumb_offset_y) = self.scrollbar_drag_thumb_offset_y
            && let Some(next_scroll_offset) =
                self.scroll_offset_for_thumb_drag(width, position.y, thumb_offset_y)
        {
            // The pointer owns the offset while it drags.
            self.glide.cancel();
            self.scroll_offset = next_scroll_offset;
        }

        let hovered = self.row_under_pointer(width, position);
        let changed = hovered != previous_hovered
            || (self.scroll_offset - previous_scroll_offset).abs() > f32::EPSILON;
        self.apply_hover(hovered);

        PopupUpdate::from(changed)
    }

    /// The row under the pointer at `position`, unless the pointer is on the
    /// scrollbar or dragging it.
    fn row_under_pointer(&self, width: f32, position: Point) -> Option<usize> {
        if self.scrollbar_drag_thumb_offset_y.is_some() || self.scrollbar_contains(width, position)
        {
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
                let width = self.request.logical_width as f32;

                if let Some(thumb_offset_y) = self.scrollbar_thumb_drag_offset(width) {
                    self.pointer.cancel();
                    self.glide.cancel();
                    self.scrollbar_drag_thumb_offset_y = Some(thumb_offset_y);
                    self.hovered_index = None;
                    return PopupUpdate::redraw_popup();
                }

                if let Some(next_scroll_offset) =
                    self.scroll_offset_for_track_click(width, self.cursor_position.y)
                {
                    self.pointer.cancel();
                    self.glide.cancel();
                    let changed = (next_scroll_offset - self.scroll_offset).abs() > f32::EPSILON;
                    self.scroll_offset = next_scroll_offset;
                    self.hovered_index = None;
                    return PopupUpdate::from(changed);
                }

                if let Some(index) = self.hit_test(width, self.cursor_position) {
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

                self.hit_test(self.request.logical_width as f32, self.cursor_position)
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
    ) -> GuiResult<()> {
        let style = &self.request.style;
        let backdrop =
            Backdrop::for_content(style.colors.popup_fill, self.appearance.get(), material);
        canvas.clear(Color::TRANSPARENT);

        let panel_rect = Rect::from_xywh(0.0, 0.0, width, height);
        let _panel = clip_to_popup_panel(canvas, panel_rect, style.popup_border_radius);

        draw_popup_shadow(
            canvas,
            Rect::from_xywh(
                panel_rect.left + style.popup_shadow_offset.x,
                panel_rect.top + style.popup_shadow_offset.y,
                panel_rect.width(),
                panel_rect.height(),
            ),
            style.popup_border_radius,
            style.popup_shadow,
            true,
            material,
        );

        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_color(style.colors.popup_fill);
        draw_popup_panel_fill(
            canvas,
            panel_rect,
            style.popup_border_radius,
            &fill,
            backdrop,
        );

        draw_popup_border(
            canvas,
            panel_rect,
            style.popup_border_radius,
            style.popup_border_width,
            style.colors.popup_border,
            true,
            backdrop,
        );

        let save_count = canvas.save();
        canvas.clip_rect(panel_rect, true);
        let content_width = self.content_width(width);

        let metrics = self.cache.paint_measurements.get(
            Some(fonts),
            cache::Key {
                width: content_width,
                scrollbar_margin: 0.0,
                scrollbar_width: 0.0,
                item_count: self.request.items.len(),
            },
            || self.metrics_with_width_and_fonts(content_width, fonts),
        );

        let visible = metrics.visible_rows(self.scroll_offset, height);
        let text_width = (content_width - style.popup_item_padding_x * 2.0).max(1.0);
        self.cache
            .visible_paragraphs
            .prepare(fonts, text_width, visible.clone());

        for index in visible {
            let item = &self.request.items[index];
            let item_rect = self.item_rect_with_metrics(index, content_width, &metrics);

            if item_rect.bottom <= panel_rect.top || item_rect.top >= panel_rect.bottom {
                continue;
            }

            if self.hovered_index == Some(index) || self.active_index == Some(index) {
                let mut row_fill = Paint::default();
                row_fill.set_anti_alias(true);
                row_fill.set_color(if self.hovered_index == Some(index) {
                    backdrop.hover_row(style.colors.popup_hover_fill)
                } else {
                    style.colors.popup_selected_fill
                });
                canvas.draw_rect(item_rect, &row_fill);
            }

            let text_color = if self.hovered_index == Some(index) {
                style.colors.popup_hover_text
            } else if self.active_index == Some(index) {
                style.colors.popup_selected_text
            } else if self.request.hints.get(index).is_some() {
                style.colors.disabled_text
            } else {
                style.colors.text
            };
            let paragraph = self.cache.visible_paragraphs.get(index, text_color, || {
                #[cfg(test)]
                self.painted_rows.set(self.painted_rows.get() + 1);
                build_paragraph(
                    fonts,
                    item,
                    style.font_size,
                    style.font_families,
                    text_color,
                    text_width,
                )
            });
            let text_y = item_rect.top + ((item_rect.height() - paragraph.height()) * 0.5).max(0.0);
            paragraph.paint(canvas, Point::new(style.popup_item_padding_x, text_y));

            if self.active_index == Some(index) {
                let mut accent = Paint::default();
                accent.set_anti_alias(true);
                accent.set_color(style.colors.indicator);

                canvas.draw_circle(
                    Point::new(
                        content_width - style.popup_item_padding_x,
                        item_rect.center_y(),
                    ),
                    4.0,
                    &accent,
                );
            }
        }

        canvas.restore_to_count(save_count);
        self.draw_scrollbar(canvas, width);

        Ok(())
    }

    pub(crate) fn cursor_icon(&self) -> CursorIcon {
        if self.scrollbar_drag_thumb_offset_y.is_some()
            || self.scrollbar_contains(self.request.logical_width as f32, self.cursor_position)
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

    fn content_width(&self, width: f32) -> f32 {
        self.scrollbar_layout(width)
            .map_or(width, |scrollbar| scrollbar.track_rect.left.max(1.0))
    }

    fn draw_scrollbar(&self, canvas: &Canvas, width: f32) {
        let Some(scrollbar) = self.scrollbar_layout(width) else {
            return;
        };

        let panel_style = self.appearance.get().panel_style();

        let mut track = Paint::default();
        track.set_anti_alias(true);
        track.set_color(panel_style.scrollbar_track);

        canvas.draw_round_rect(
            scrollbar.track_rect,
            panel_style.scrollbar_radius,
            panel_style.scrollbar_radius,
            &track,
        );

        let mut thumb = Paint::default();
        thumb.set_anti_alias(true);
        thumb.set_color(panel_style.scrollbar_thumb);

        canvas.draw_round_rect(
            scrollbar.thumb_rect,
            panel_style.scrollbar_radius,
            panel_style.scrollbar_radius,
            &thumb,
        );
    }

    fn scrollbar_layout(&self, width: f32) -> Option<DropdownScrollbarLayout> {
        if self.max_scroll_offset() <= f32::EPSILON {
            return None;
        }

        let metrics = self.metrics();
        let panel_style = self.appearance.get().panel_style();
        let panel_rect = Rect::from_xywh(0.0, 0.0, width, metrics.viewport_height);
        let track_height = (panel_rect.height() - panel_style.scrollbar_margin * 2.0).max(1.0);

        let track_rect = Rect::from_xywh(
            panel_rect.right - panel_style.scrollbar_margin - panel_style.scrollbar_width,
            panel_rect.top + panel_style.scrollbar_margin,
            panel_style.scrollbar_width,
            track_height,
        );

        let visible_fraction = (metrics.viewport_height / metrics.total_height).clamp(0.0, 1.0);
        let thumb_height = (track_height * visible_fraction)
            .max(panel_style.scrollbar_min_thumb_height)
            .min(track_height);
        let thumb_travel = (track_height - thumb_height).max(0.0);
        let thumb_top = if self.max_scroll_offset() <= f32::EPSILON {
            track_rect.top
        } else {
            track_rect.top
                + (self.scroll_offset / self.max_scroll_offset()).clamp(0.0, 1.0) * thumb_travel
        };

        let thumb_rect =
            Rect::from_xywh(track_rect.left, thumb_top, track_rect.width(), thumb_height);

        Some(DropdownScrollbarLayout {
            track_rect,
            thumb_rect,
        })
    }

    fn scrollbar_contains(&self, width: f32, point: Point) -> bool {
        self.scrollbar_layout(width)
            .is_some_and(|scrollbar| rect_contains(scrollbar.track_rect, point))
    }

    fn scrollbar_thumb_drag_offset(&self, width: f32) -> Option<f32> {
        let scrollbar = self.scrollbar_layout(width)?;
        rect_contains(scrollbar.thumb_rect, self.cursor_position)
            .then_some(self.cursor_position.y - scrollbar.thumb_rect.top)
    }

    fn scroll_offset_for_track_click(&self, width: f32, pointer_y: f32) -> Option<f32> {
        let scrollbar = self.scrollbar_layout(width)?;

        if !rect_contains(scrollbar.track_rect, self.cursor_position)
            || rect_contains(scrollbar.thumb_rect, self.cursor_position)
        {
            return None;
        }

        let thumb_top = (pointer_y - scrollbar.thumb_rect.height() * 0.5).clamp(
            scrollbar.track_rect.top,
            scrollbar.track_rect.bottom - scrollbar.thumb_rect.height(),
        );

        let thumb_travel = (scrollbar.track_rect.height() - scrollbar.thumb_rect.height()).max(0.0);

        if thumb_travel <= f32::EPSILON {
            return Some(0.0);
        }

        let progress = (thumb_top - scrollbar.track_rect.top) / thumb_travel;
        Some(progress * self.max_scroll_offset())
    }

    fn scroll_offset_for_thumb_drag(
        &self,
        width: f32,
        pointer_y: f32,
        thumb_offset_y: f32,
    ) -> Option<f32> {
        let scrollbar = self.scrollbar_layout(width)?;
        let thumb_travel = (scrollbar.track_rect.height() - scrollbar.thumb_rect.height()).max(0.0);

        if thumb_travel <= f32::EPSILON {
            return Some(0.0);
        }

        let thumb_top = (pointer_y - thumb_offset_y).clamp(
            scrollbar.track_rect.top,
            scrollbar.track_rect.bottom - scrollbar.thumb_rect.height(),
        );

        let progress = (thumb_top - scrollbar.track_rect.top) / thumb_travel;
        Some(progress * self.max_scroll_offset())
    }

    fn metrics(&self) -> Ref<'_, RowMetrics> {
        let panel_style = self.appearance.get().panel_style();

        self.cache.measurements.get(
            self.fonts.as_ref(),
            cache::Key {
                width: self.request.logical_width as f32,
                scrollbar_margin: panel_style.scrollbar_margin,
                scrollbar_width: panel_style.scrollbar_width,
                item_count: self.request.items.len(),
            },
            || self.compute_metrics(panel_style.scrollbar_margin, panel_style.scrollbar_width),
        )
    }

    fn compute_metrics(&self, scrollbar_margin: f32, scrollbar_width: f32) -> RowMetrics {
        if let Some(fonts) = &self.fonts {
            let popup_width = self.request.logical_width as f32;
            let full_width_metrics = self.metrics_with_width_and_fonts(popup_width, fonts);
            let max_viewport_height =
                self.request.style.popup_item_height * Self::MAX_VISIBLE_ITEMS as f32;

            if full_width_metrics.total_height <= max_viewport_height {
                full_width_metrics
            } else {
                let content_width = (popup_width - scrollbar_margin - scrollbar_width).max(1.0);
                self.metrics_with_width_and_fonts(content_width, fonts)
            }
        } else {
            self.metrics_without_fonts()
        }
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

    fn metrics_with_width_and_fonts(&self, content_width: f32, fonts: &FontContext) -> RowMetrics {
        #[cfg(test)]
        self.measured_rows
            .set(self.measured_rows.get() + self.request.items.len());
        let text_width = (content_width - self.request.style.popup_item_padding_x * 2.0).max(1.0);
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
