//! Color-picker control rectangles, hit tests and slider coordinate conversion.
//!
//! Geometry uses popup-local logical units and the captured request style. Input,
//! publication and canvas painting remain elsewhere; callers use the same latest
//! dimensions for rendering and event routing, including the requested preview width.

use crate::{
    color_model::{ColorValue, PREDEFINED_COLORS, hsv_to_rgb, rgb_to_hsv},
    popup_runtime::{
        color_picker::input_model::{ColorPickerMode, HUE_DEGREES},
        geometry::rect_contains,
    },
    widgets::ColorPickerStyle,
};
use skia_safe::{Point, Rect};

#[cfg(test)]
mod tests;

// Logical pixels: slider knobs keep their existing radius and the mode switch its width.
pub(crate) const SLIDER_KNOB_RADIUS: f32 = 7.0;
const MODE_TOGGLE_BUTTON_WIDTH: f32 = 20.0;

#[derive(Clone, Copy)]
pub(crate) enum ColorPickerDragTarget {
    SaturationValue,
    Hue,
    Alpha,
}

/// A borrowed, allocation-free view of one popup's logical geometry.
/// Requested width is retained separately from the paint width, as in preview placement.
pub(crate) struct ColorPickerGeometry<'a> {
    pub(crate) style: &'a ColorPickerStyle,
    requested_width: f32,
    mode: ColorPickerMode,
}

impl<'a> ColorPickerGeometry<'a> {
    pub(crate) fn new(
        style: &'a ColorPickerStyle,
        requested_width: f32,
        mode: ColorPickerMode,
    ) -> Self {
        Self {
            style,
            requested_width,
            mode,
        }
    }

    pub(crate) fn color_at_point(
        &self,
        width: f32,
        height: f32,
        point: Point,
        target: ColorPickerDragTarget,
        color: ColorValue,
    ) -> ColorValue {
        match target {
            ColorPickerDragTarget::SaturationValue => {
                let rect = self.gradient_rect(width, height);
                let x = ((point.x - rect.left) / rect.width()).clamp(0.0, 1.0);
                let y = ((point.y - rect.top) / rect.height()).clamp(0.0, 1.0);
                let (h, _, _) = rgb_to_hsv(color);
                let (r, g, b) = hsv_to_rgb(h, x, 1.0 - y);
                color.with_rgb(r, g, b)
            }
            ColorPickerDragTarget::Hue => {
                let rect = self.hue_rect(width, height);
                let (_, s, v) = rgb_to_hsv(color);
                let (r, g, b) = hsv_to_rgb(slider_x_to_value(rect, point.x) * HUE_DEGREES, s, v);
                color.with_rgb(r, g, b)
            }
            ColorPickerDragTarget::Alpha => {
                color.with_alpha(slider_x_to_value(self.alpha_rect(width, height), point.x))
            }
        }
    }

    pub(crate) fn popup_height(&self) -> f64 {
        let style = self.style;
        let control_top_height = style
            .preview_size
            .max(style.slider_height * 2.0 + style.input_gap);
        let input_section_height = style.input_height + 18.0;
        let swatch_grid_height = style.swatch_size * 3.0 + style.swatch_gap * 2.0;

        (style.popup_padding
            + style.gradient_height
            + style.popup_padding
            + 1.0
            + style.section_gap
            + control_top_height
            + style.section_gap
            + input_section_height
            + style.section_gap
            + 1.0
            + style.section_gap
            + swatch_grid_height
            + style.popup_padding) as f64
    }

    pub(crate) fn control_top_height(&self) -> f32 {
        let style = self.style;
        style
            .preview_size
            .max(style.slider_height * 2.0 + style.input_gap)
    }

    pub(crate) fn gradient_rect(&self, width: f32, _height: f32) -> Rect {
        let style = self.style;
        Rect::from_xywh(
            style.popup_padding,
            style.popup_padding,
            (width - style.popup_padding * 2.0).max(1.0),
            style.gradient_height,
        )
    }

    pub(crate) fn divider1_y(&self, width: f32, height: f32) -> f32 {
        self.gradient_rect(width, height).bottom + self.style.popup_padding
    }

    pub(crate) fn control_top_y(&self, width: f32, height: f32) -> f32 {
        self.divider1_y(width, height) + 1.0 + self.style.section_gap
    }

    pub(crate) fn preview_rect(&self, height: f32) -> Rect {
        let style = self.style;
        let width = self.requested_width;
        let y = self.control_top_y(width, height);
        Rect::from_xywh(
            style.popup_padding,
            y + ((self.control_top_height() - style.preview_size) * 0.5).max(0.0),
            style.preview_size,
            style.preview_size,
        )
    }

    pub(crate) fn hue_rect(&self, width: f32, height: f32) -> Rect {
        let style = self.style;
        let preview_rect = self.preview_rect(height);
        let left = preview_rect.right + style.input_gap;
        Rect::from_xywh(
            left,
            self.control_top_y(width, height),
            (width - style.popup_padding - left).max(1.0),
            style.slider_height,
        )
    }

    pub(crate) fn alpha_rect(&self, width: f32, height: f32) -> Rect {
        let style = self.style;
        let hue_rect = self.hue_rect(width, height);
        Rect::from_xywh(
            hue_rect.left,
            hue_rect.bottom + style.input_gap,
            hue_rect.width(),
            style.slider_height,
        )
    }

    pub(crate) fn input_row_y(&self, width: f32, height: f32) -> f32 {
        let style = self.style;
        self.control_top_y(width, height) + self.control_top_height() + style.section_gap
    }

    pub(crate) fn mode_button_rect(&self, width: f32, height: f32) -> Rect {
        let style = self.style;
        Rect::from_xywh(
            width - style.popup_padding - MODE_TOGGLE_BUTTON_WIDTH,
            self.input_row_y(width, height),
            MODE_TOGGLE_BUTTON_WIDTH,
            style.input_height,
        )
    }

    pub(crate) fn input_rect(&self, index: usize, width: f32, height: f32) -> Rect {
        let style = self.style;
        let count = self.mode.input_count() as f32;
        let gap_total = style.input_gap * count;
        let input_width =
            ((width - style.popup_padding * 2.0 - MODE_TOGGLE_BUTTON_WIDTH - gap_total) / count)
                .max(1.0);
        Rect::from_xywh(
            style.popup_padding + index as f32 * (input_width + style.input_gap),
            self.input_row_y(width, height),
            input_width,
            style.input_height,
        )
    }

    pub(crate) fn divider2_y(&self, width: f32, height: f32) -> f32 {
        self.input_row_y(width, height) + self.style.input_height + 18.0 + self.style.section_gap
    }

    pub(crate) fn swatch_rect(&self, index: usize, width: f32, height: f32) -> Rect {
        let style = self.style;
        let row = index / 7;
        let column = index % 7;
        let row_width = style.swatch_size * 7.0 + style.swatch_gap * 6.0;
        let start_x =
            style.popup_padding + ((width - style.popup_padding * 2.0 - row_width) * 0.5).max(0.0);
        let start_y = self.divider2_y(width, height) + 1.0 + style.section_gap;
        Rect::from_xywh(
            start_x + column as f32 * (style.swatch_size + style.swatch_gap),
            start_y + row as f32 * (style.swatch_size + style.swatch_gap),
            style.swatch_size,
            style.swatch_size,
        )
    }

    pub(crate) fn hit_drag_target(
        &self,
        width: f32,
        height: f32,
        point: Point,
    ) -> Option<ColorPickerDragTarget> {
        if rect_contains(self.gradient_rect(width, height), point) {
            Some(ColorPickerDragTarget::SaturationValue)
        } else if rect_contains(self.hue_rect(width, height), point) {
            Some(ColorPickerDragTarget::Hue)
        } else if rect_contains(self.alpha_rect(width, height), point) {
            Some(ColorPickerDragTarget::Alpha)
        } else {
            None
        }
    }

    pub(crate) fn hit_input(&self, width: f32, height: f32, point: Point) -> Option<usize> {
        (0..self.mode.input_count())
            .find(|&index| rect_contains(self.input_rect(index, width, height), point))
    }

    pub(crate) fn hit_swatch(&self, width: f32, height: f32, point: Point) -> Option<usize> {
        PREDEFINED_COLORS.iter().enumerate().find_map(|(index, _)| {
            rect_contains(self.swatch_rect(index, width, height), point).then_some(index)
        })
    }
}

pub(crate) fn slider_value_to_x(rect: Rect, value: f32) -> f32 {
    let inset = SLIDER_KNOB_RADIUS.min(rect.width() * 0.5);
    let available_width = (rect.width() - inset * 2.0).max(0.0);
    rect.left + inset + value.clamp(0.0, 1.0) * available_width
}

pub(crate) fn slider_x_to_value(rect: Rect, x: f32) -> f32 {
    let inset = SLIDER_KNOB_RADIUS.min(rect.width() * 0.5);
    let min_x = rect.left + inset;
    let max_x = rect.right - inset;
    let available_width = (max_x - min_x).max(0.0);

    if available_width <= f32::EPSILON {
        0.0
    } else {
        ((x - min_x) / available_width).clamp(0.0, 1.0)
    }
}
