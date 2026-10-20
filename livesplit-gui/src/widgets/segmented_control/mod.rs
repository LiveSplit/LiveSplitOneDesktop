//! Segmented-control state, event routing, layout and painting.
//!
//! Callers supply content and style data. Palette policy and the shared style
//! vocabulary live elsewhere; callers keep mutable control state on the UI thread.
//! Construction captures caller-supplied styles and does not own preference policy.

pub use crate::style_model::{SegmentedControlColors, SegmentedControlStyle};
use skia_safe::paint as skia_safe_paint;

use std::{cell::RefCell, rc::Rc};

use crate::FontContext;
use skia_safe::{Canvas, Color, Paint, Point, RRect, Rect};
use winit::{
    cursor::CursorIcon,
    event::{ElementState, MouseButton},
    keyboard::{Key, NamedKey},
};

use crate::{
    GuiResult,
    drawing::{draw_round_rect_stroke, draw_vertical_gradient_rect, inset_rect},
};

use crate::widgets::{
    Widget, WidgetEvent, WidgetMeasure, WidgetUpdate,
    text::{build_paragraph, measure_text},
};

#[derive(Clone)]
struct SegmentedControlState {
    items: Vec<String>,
    selected: usize,
}

pub struct SegmentedControlHandle(Rc<RefCell<SegmentedControlState>>);

impl Clone for SegmentedControlHandle {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl SegmentedControlHandle {
    pub fn new<I, S>(items: I, selected: usize) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let items = items.into_iter().map(Into::into).collect::<Vec<_>>();
        let selected = if items.is_empty() {
            0
        } else {
            selected.min(items.len() - 1)
        };

        Self(Rc::new(RefCell::new(SegmentedControlState {
            items,
            selected,
        })))
    }

    pub fn items(&self) -> Vec<String> {
        self.0.borrow().items.clone()
    }

    pub fn set_items<I, S>(&self, items: I)
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        // Update the shared handle so existing widget trees see translated
        // labels without replacing the control or losing its active tab.
        let mut state = self.0.borrow_mut();
        state.items = items.into_iter().map(Into::into).collect();
        state.selected = state.selected.min(state.items.len().saturating_sub(1));
    }

    pub fn selected(&self) -> usize {
        self.0.borrow().selected
    }

    pub fn set_selected(&self, selected: usize) -> bool {
        let mut state = self.0.borrow_mut();

        if state.items.is_empty() {
            return false;
        }

        let selected = selected.min(state.items.len() - 1);

        if state.selected == selected {
            return false;
        }

        state.selected = selected;
        true
    }
}

pub struct SegmentedControlWidget {
    handle: SegmentedControlHandle,
    style: SegmentedControlStyle,
    rect: Rect,
    cursor_position: Point,
    hovered_index: Option<usize>,
    focused: bool,
    focus_visible: bool,
}

impl SegmentedControlWidget {
    /// Captures the supplied style; the caller chooses its appearance.
    /// The shared model retains its selection and labels; construction neither
    /// reads nor modifies them and requests no frames.
    pub fn new_with_style(handle: SegmentedControlHandle, style: SegmentedControlStyle) -> Self {
        Self {
            handle,
            style,
            rect: Rect::new_empty(),
            cursor_position: Point::new(0.0, 0.0),
            hovered_index: None,
            focused: false,
            focus_visible: false,
        }
    }

    pub fn with_style(mut self, style: SegmentedControlStyle) -> Self {
        self.style = style;
        self
    }

    fn segment_rect(&self, index: usize, count: usize) -> Rect {
        let count = count.max(1);
        let width = self.rect.width() / count as f32;
        let left = self.rect.left + width * index as f32;
        let right = if index + 1 == count {
            self.rect.right
        } else {
            self.rect.left + width * (index as f32 + 1.0)
        };

        Rect::from_xywh(
            left,
            self.rect.top,
            (right - left).max(0.0),
            self.rect.height(),
        )
    }

    fn hit_index(&self, point: Point) -> Option<usize> {
        let items = self.handle.items();
        items.iter().enumerate().find_map(|(index, _)| {
            let rect = self.segment_rect(index, items.len());
            (point.x >= rect.left
                && point.x <= rect.right
                && point.y >= rect.top
                && point.y <= rect.bottom)
                .then_some(index)
        })
    }
}

impl<Message> Widget<Message> for SegmentedControlWidget {
    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<Message> {
        match event {
            WidgetEvent::Focused(focused) => {
                let changed = self.focused != focused || (!focused && self.focus_visible);
                self.focused = focused;

                if !focused {
                    self.focus_visible = false;
                }

                WidgetUpdate::redraw_if(changed)
            }

            WidgetEvent::CursorMoved { position, .. }
            | WidgetEvent::PointerPosition { position } => {
                self.cursor_position = position;
                let hovered_index = self.hit_index(position);
                let changed = self.hovered_index != hovered_index;
                self.hovered_index = hovered_index;
                WidgetUpdate::redraw_if(changed)
            }
            WidgetEvent::CursorLeft => {
                self.cursor_position = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
                let changed = self.hovered_index.take().is_some();
                WidgetUpdate::redraw_if(changed)
            }

            WidgetEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let focused = self.hovered_index.is_some();
                let changed_focus = self.focused != focused || self.focus_visible;
                self.focused = focused;
                self.focus_visible = false;
                let changed = self
                    .hovered_index
                    .is_some_and(|index| self.handle.set_selected(index));
                WidgetUpdate::redraw_if(changed || changed_focus)
            }

            WidgetEvent::KeyboardInput(event)
                if self.focused && event.state == ElementState::Pressed =>
            {
                let items = self.handle.items();

                if items.is_empty() {
                    return WidgetUpdate::none();
                }

                let selected = self.handle.selected();
                let changed = match event.logical_key.as_ref() {
                    Key::Named(NamedKey::ArrowLeft) => {
                        self.handle.set_selected(selected.saturating_sub(1))
                    }
                    Key::Named(NamedKey::ArrowRight) => self
                        .handle
                        .set_selected((selected + 1).min(items.len() - 1)),
                    _ => false,
                };

                WidgetUpdate::redraw_if(changed)
            }
            _ => WidgetUpdate::none(),
        }
    }

    fn has_focus(&self) -> bool {
        self.focused
    }

    fn clear_focus(&mut self) -> bool {
        let changed = self.focused || self.focus_visible;
        self.focused = false;
        self.focus_visible = false;
        changed
    }

    fn focus_first(&mut self) -> bool {
        let changed = !self.focused || !self.focus_visible;
        self.focused = true;
        self.focus_visible = true;
        changed
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<WidgetMeasure> {
        let items = self.handle.items();
        let width = if items.is_empty() {
            0.0
        } else {
            items
                .iter()
                .map(|item| {
                    measure_text(
                        fonts,
                        item,
                        self.style.font_size,
                        self.style.font_families,
                        100_000.0,
                        false,
                        false,
                    )
                    .width
                        + self.style.padding_x * 2.0
                })
                .sum()
        };

        Ok(WidgetMeasure {
            width: width.min(available_width.max(0.0)),
            height: self.style.min_height,
        })
    }

    fn layout(&mut self, _fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        _caret_visible: bool,
    ) -> GuiResult<()> {
        let items = self.handle.items();

        if items.is_empty() {
            return Ok(());
        }

        draw_vertical_gradient_rounded(
            canvas,
            self.rect,
            self.style.border_radius,
            self.style.bottom_border_radius,
            self.style.colors.fill_top,
            self.style.colors.fill_bottom,
        );

        let clip_rrect = segmented_control_rrect(
            self.rect,
            self.style.border_radius,
            self.style.bottom_border_radius,
        );
        let save_count = canvas.save();
        canvas.clip_rrect(clip_rrect, None, true);

        let selected = self.handle.selected();

        for (index, item) in items.iter().enumerate() {
            let segment_rect = self.segment_rect(index, items.len());
            let is_selected = index == selected;
            let (top_color, bottom_color) = if is_selected {
                (
                    self.style.colors.selected_fill_top,
                    self.style.colors.selected_fill_bottom,
                )
            } else if self.hovered_index == Some(index) {
                (
                    self.style.colors.hover_fill_top,
                    self.style.colors.hover_fill_bottom,
                )
            } else {
                (self.style.colors.fill_top, self.style.colors.fill_bottom)
            };

            draw_vertical_gradient_rect(canvas, segment_rect, top_color, bottom_color);

            if index > 0 {
                let mut divider = Paint::default();
                divider.set_anti_alias(true);
                divider.set_stroke_width(self.style.border_width);
                divider.set_color(self.style.colors.border);
                canvas.draw_line(
                    (segment_rect.left, segment_rect.top + 1.0),
                    (segment_rect.left, segment_rect.bottom - 1.0),
                    &divider,
                );
            }

            let paragraph = build_paragraph(
                fonts,
                item,
                self.style.font_size,
                self.style.font_families,
                if is_selected {
                    self.style.colors.selected_text
                } else {
                    self.style.colors.text
                },
                segment_rect.width(),
                false,
                false,
            );
            paragraph.paint(
                canvas,
                Point::new(
                    segment_rect.left
                        + ((segment_rect.width() - paragraph.longest_line()) * 0.5).max(0.0),
                    segment_rect.top
                        + ((segment_rect.height() - paragraph.height()) * 0.5).max(0.0),
                ),
            );
        }

        canvas.restore_to_count(save_count);

        let mut border = Paint::default();
        border.set_anti_alias(true);
        border.set_style(skia_safe_paint::Style::Stroke);
        border.set_stroke_width(if self.focus_visible {
            self.style.focused_border_width
        } else {
            self.style.border_width
        });
        border.set_color(if self.focus_visible {
            self.style.colors.focused_border
        } else {
            self.style.colors.border
        });

        draw_segmented_control_stroke(
            canvas,
            self.rect,
            self.style.border_radius,
            self.style.bottom_border_radius,
            self.style.draw_bottom_border,
            if self.focus_visible {
                self.style.focused_border_width
            } else {
                self.style.border_width
            },
            &border,
        );

        Ok(())
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.focused.then_some(self.rect)
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.hovered_index.is_some() {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }
}

fn draw_vertical_gradient_rounded(
    canvas: &Canvas,
    rect: Rect,
    top_radius: f32,
    bottom_radius: f32,
    top: Color,
    bottom: Color,
) {
    let save_count = canvas.save();
    canvas.clip_rrect(
        segmented_control_rrect(rect, top_radius, bottom_radius),
        None,
        true,
    );
    draw_vertical_gradient_rect(canvas, rect, top, bottom);
    canvas.restore_to_count(save_count);
}

fn segmented_control_rrect(rect: Rect, top_radius: f32, bottom_radius: f32) -> RRect {
    RRect::new_rect_radii(
        rect,
        &[
            Point::new(top_radius, top_radius),
            Point::new(top_radius, top_radius),
            Point::new(bottom_radius, bottom_radius),
            Point::new(bottom_radius, bottom_radius),
        ],
    )
}

fn draw_segmented_control_stroke(
    canvas: &Canvas,
    rect: Rect,
    top_radius: f32,
    bottom_radius: f32,
    draw_bottom_border: bool,
    stroke_width: f32,
    paint: &Paint,
) {
    let draw = |canvas: &Canvas| {
        if top_radius == bottom_radius {
            draw_round_rect_stroke(canvas, rect, top_radius, stroke_width, paint);
            return;
        }

        let inset = stroke_width * 0.5;
        canvas.draw_rrect(
            segmented_control_rrect(
                inset_rect(rect, inset),
                (top_radius - inset).max(0.0),
                (bottom_radius - inset).max(0.0),
            ),
            paint,
        );
    };

    if draw_bottom_border {
        draw(canvas);
        return;
    }

    let save_count = canvas.save();
    canvas.clip_rect(
        Rect::from_xywh(
            rect.left,
            rect.top,
            rect.width(),
            (rect.height() - stroke_width * 0.5).max(0.0),
        ),
        None,
        true,
    );
    draw(canvas);
    canvas.restore_to_count(save_count);
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod drawing_tests {
    //! Golden-pixel check for this control's gradient painting.
    use crate::drawing::tests;
    use std::io;

    #[test]
    fn vertical_gradient_matches_raster_baseline() -> io::Result<()> {
        tests::assert_gradient_pixels(
            |canvas, rect, top, bottom, _| {
                super::draw_vertical_gradient_rect(canvas, rect, top, bottom);
            },
            true,
        )
    }
}
