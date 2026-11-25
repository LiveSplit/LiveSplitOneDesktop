//! Color-picker control rectangles, hit tests and slider coordinate conversion.
//!
//! Geometry uses window-local logical units and the captured request style. Input,
//! publication and canvas painting remain elsewhere; callers use the same latest
//! dimensions for rendering and event routing, including the requested preview width.

use crate::{
    graphics::{Point, Rect, color::editing::PickedColor, drawing::slider::slider_x_to_value},
    popup::content::color_picker::{
        channel::Channel, fields::model::ColorPickerMode, palette::Palette,
    },
    widgets::ColorPickerStyle,
};

#[cfg(test)]
mod tests;

// Logical width reserved for the input-format switch.
const MODE_TOGGLE_BUTTON_WIDTH: f32 = 20.0;

// Logical space below the edit box: a gap followed by one caption line.
const CAPTION_GAP: f32 = 4.0;
const CAPTION_HEIGHT: f32 = 14.0;

/// A borrowed, allocation-free view of one popup's logical geometry.
/// Requested width is retained separately from the paint width, as in preview placement.
pub(crate) struct ColorPickerGeometry<'a> {
    pub(crate) style: &'a ColorPickerStyle,
    requested_width: f32,
    mode: ColorPickerMode,
    pub(crate) palette: Palette,
    origin: Point,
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
            origin: Point::default(),
            palette: Palette::fitting(style, requested_width),
        }
    }

    // Layout, canvas, accessibility and the native text host all use window
    // coordinates. A standalone picker starts at zero; a gradient header
    // places the same controls farther down the panel.
    pub(crate) fn at(mut self, origin: Point) -> Self {
        self.origin = origin;
        self
    }

    pub(crate) fn color_at_point(
        &self,
        width: f32,
        height: f32,
        point: Point,
        target: Channel,
        draft: PickedColor,
    ) -> PickedColor {
        match target {
            Channel::Saturation | Channel::Brightness => {
                let rect = self.gradient_rect(width, height);
                let x = ((point.x - rect.left) / rect.width()).clamp(0.0, 1.0);
                let y = ((point.y - rect.top) / rect.height()).clamp(0.0, 1.0);
                let (h, _, _) = draft.hsv();
                draft.with_hsv(h, x, 1.0 - y)
            }
            Channel::Hue => {
                let rect = self.hue_rect(width, height);
                let (_, s, v) = draft.hsv();
                draft.with_hsv(slider_x_to_value(rect, point.x) * Channel::Hue.max(), s, v)
            }
            Channel::Opacity => draft.with_color(
                draft
                    .color()
                    .with_alpha(slider_x_to_value(self.alpha_rect(width, height), point.x)),
            ),
        }
    }

    pub(crate) fn popup_height(&self) -> f64 {
        let style = self.style;
        let control_top_height = style
            .preview_size
            .max(style.slider_height * 2.0 + style.input_gap);
        let input_section_height = style.input_height + CAPTION_GAP + CAPTION_HEIGHT;
        let rows = self.palette.count().div_ceil(self.palette.columns());
        let swatch_grid_height =
            style.swatch_size * rows as f32 + style.swatch_gap * (rows - 1) as f32;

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
            self.origin.x + style.popup_padding,
            self.origin.y + style.popup_padding,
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

    pub(crate) fn eyedropper_rect(&self, height: f32) -> Rect {
        let style = self.style;
        let width = self.requested_width;
        let y = self.control_top_y(width, height);
        Rect::from_xywh(
            self.origin.x + style.popup_padding,
            y + ((self.control_top_height() - style.preview_size) * 0.5).max(0.0),
            style.preview_size,
            style.preview_size,
        )
    }

    pub(crate) fn preview_rect(&self, height: f32) -> Rect {
        let preview = self.eyedropper_rect(height);
        Rect::from_xywh(
            preview.right + self.style.input_gap,
            preview.top,
            preview.width(),
            preview.height(),
        )
    }

    pub(crate) fn hits_preview(&self, height: f32, point: Point) -> bool {
        let rect = self.preview_rect(height);
        let delta = point - rect.center();
        let radius = rect.width() * 0.5;
        delta.x * delta.x + delta.y * delta.y <= radius * radius
    }

    pub(crate) fn hue_rect(&self, width: f32, height: f32) -> Rect {
        let style = self.style;
        let left = self.preview_rect(height).right + style.input_gap;
        Rect::from_xywh(
            left,
            self.control_top_y(width, height),
            (self.origin.x + width - style.popup_padding - left).max(1.0),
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
            self.origin.x + width - style.popup_padding - MODE_TOGGLE_BUTTON_WIDTH,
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
            self.origin.x + style.popup_padding + index as f32 * (input_width + style.input_gap),
            self.input_row_y(width, height),
            input_width,
            style.input_height,
        )
    }

    pub(crate) fn caption_rect(&self, index: usize, width: f32, height: f32) -> Rect {
        let field = self.input_rect(index, width, height);
        Rect::from_xywh(
            field.left,
            field.bottom + CAPTION_GAP,
            field.width(),
            CAPTION_HEIGHT,
        )
    }

    pub(crate) fn hit_caption(&self, width: f32, height: f32, point: Point) -> Option<usize> {
        let first = self.caption_rect(0, width, height);
        if !(first.top..=first.bottom).contains(&point.y) {
            return None;
        }
        (0..self.mode.input_count()).find(|&index| {
            self.caption_rect(index, width, height)
                .contains_point_inclusive(point)
        })
    }

    pub(crate) fn divider2_y(&self, width: f32, height: f32) -> f32 {
        self.input_row_y(width, height)
            + self.style.input_height
            + CAPTION_GAP
            + CAPTION_HEIGHT
            + self.style.section_gap
    }

    pub(crate) fn swatch_rect(&self, index: usize, width: f32, height: f32) -> Rect {
        let style = self.style;
        let columns = self.palette.columns();
        let row = index / columns;
        let column = index % columns;
        let row_width = self.palette.width(style);
        let start_x =
            style.popup_padding + ((width - style.popup_padding * 2.0 - row_width) * 0.5).max(0.0);
        let start_y = self.divider2_y(width, height) + 1.0 + style.section_gap;
        Rect::from_xywh(
            self.origin.x + start_x + column as f32 * (style.swatch_size + style.swatch_gap),
            start_y + row as f32 * (style.swatch_size + style.swatch_gap),
            style.swatch_size,
            style.swatch_size,
        )
    }

    pub(crate) fn hit_drag_target(&self, width: f32, height: f32, point: Point) -> Option<Channel> {
        if self
            .gradient_rect(width, height)
            .contains_point_inclusive(point)
        {
            Some(Channel::Saturation)
        } else if self.hue_rect(width, height).contains_point_inclusive(point) {
            Some(Channel::Hue)
        } else if self
            .alpha_rect(width, height)
            .contains_point_inclusive(point)
        {
            Some(Channel::Opacity)
        } else {
            None
        }
    }

    pub(crate) fn hit_input(&self, width: f32, height: f32, point: Point) -> Option<usize> {
        (0..self.mode.input_count()).find(|&index| {
            self.input_rect(index, width, height)
                .contains_point_inclusive(point)
        })
    }

    pub(crate) fn hit_swatch(&self, width: f32, height: f32, point: Point) -> Option<usize> {
        (0..self.palette.count()).find(|&index| {
            self.swatch_rect(index, width, height)
                .contains_point_inclusive(point)
        })
    }
}
