//! Shared tooltip measurement and placement below an owner-local target rectangle.
//!
//! Callers provide style, fonts and the owner's physical origin and scale. This
//! leaf owns no hover timing, menus or native windows. Negative local positions
//! are valid: native backends own screen constraints, rather than client bounds.

use crate::{
    FontContext,
    widgets::{TooltipStyle, text::measure_text},
};
use skia_safe::{Point, Rect};
use winit::dpi::PhysicalPosition;

pub(crate) fn measure(fonts: &FontContext, text: &str, style: &TooltipStyle) -> (f32, f32) {
    let text = measure_text(
        fonts,
        text,
        style.font_size,
        style.font_families,
        (style.max_width - style.padding_x * 2.0).max(1.0),
        false,
        false,
    );

    (
        (text.width + style.padding_x * 2.0).min(style.max_width.max(1.0)),
        text.height + style.padding_y * 2.0,
    )
}

pub(crate) struct Geometry {
    pub(crate) logical_position: Point,
    pub(crate) screen_position: PhysicalPosition<i32>,
    pub(crate) size: (f32, f32),
}

impl Geometry {
    pub(crate) fn below(
        target: Rect,
        size: (f32, f32),
        style: &TooltipStyle,
        owner_origin: PhysicalPosition<i32>,
        scale: f64,
    ) -> Self {
        // A wide tooltip may cross the window edge while still fitting comfortably
        // on the desktop. Clamping here would shift it away from the target.
        let position = Point::new(
            target.center_x() - size.0 * 0.5,
            (target.bottom + style.offset_y).max(0.0),
        );

        Self {
            logical_position: position,
            screen_position: PhysicalPosition::new(
                owner_origin.x + (f64::from(position.x) * scale).round() as i32,
                owner_origin.y + (f64::from(position.y) * scale).round() as i32,
            ),
            size,
        }
    }
}

#[cfg(test)]
mod tests {
    //! Logical centering and physical fallback coordinates without native owners.
    use crate::{theme::Appearance, widgets::tooltip::geometry::*};

    #[test]
    fn wide_help_stays_centered_past_owner_edges_and_scales_its_desktop_offset() {
        let style = Appearance::Dark.tooltip_style();
        let origin = PhysicalPosition::new(-800, 150);

        for scale in [1.0, 1.25, 2.0] {
            for left in [0.0, 12.5, 180.0] {
                for width in [20.0, 40.0, 180.0] {
                    let target = Rect::from_xywh(left, 20.0, width, 32.0);
                    let size = (160.0, 30.0);
                    let actual = Geometry::below(target, size, &style, origin, scale);
                    assert_eq!(actual.logical_position.x + size.0 * 0.5, target.center_x());
                    assert_eq!(actual.logical_position.y, target.bottom + style.offset_y);

                    assert_eq!(
                        actual.screen_position.x,
                        origin.x + (f64::from(actual.logical_position.x) * scale).round() as i32
                    );

                    assert_eq!(
                        actual.screen_position.y,
                        origin.y + (f64::from(actual.logical_position.y) * scale).round() as i32
                    );
                }
            }
        }

        assert!(
            Geometry::below(
                Rect::from_xywh(12.5, 20.0, 40.0, 32.0),
                (160.0, 30.0),
                &style,
                origin,
                1.0
            )
            .logical_position
            .x < 0.0
        );
    }
}
