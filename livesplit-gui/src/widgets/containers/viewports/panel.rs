//! Scrollable-panel geometry, chrome painting and scrollbar hit testing.
//!
//! Callers supply content and style data. Palette policy and the shared style
//! vocabulary live elsewhere; callers keep mutable control state on the UI thread.

pub use crate::appearance::styles::{Insets, PanelStyle};

use crate::{
    graphics::{Canvas, Paint, Point, Rect},
    widgets::containers::viewports::scrollbar::{HitArea, Scrollbar},
};

/// Ordinary viewports use their trailing padding. An explicit lane is already
/// accounted for by the child (overlay) or the parent (external scrollbar).
#[derive(Clone, Copy)]
pub(crate) enum Lane {
    Padding,
    Explicit(Rect),
}

#[derive(Clone, Copy)]
pub struct ScrollablePanelLayout {
    panel_rect: Rect,
    content_rect: Rect,
    total_content_height: f32,
    pub(crate) scrollbar: Option<Scrollbar>,
}

impl ScrollablePanelLayout {
    pub fn panel_rect(&self) -> Rect {
        self.panel_rect
    }

    pub fn content_rect(&self) -> Rect {
        self.content_rect
    }

    pub fn max_scroll_offset(&self) -> f32 {
        (self.total_content_height - self.content_rect.height()).max(0.0)
    }

    pub(crate) fn total_content_height(&self) -> f32 {
        self.total_content_height
    }

    pub fn scrollbar_thumb_contains(&self, point: Point) -> bool {
        self.scrollbar_thumb_drag_offset(point).is_some()
    }

    pub fn scrollbar_thumb_drag_offset(&self, point: Point) -> Option<f32> {
        self.scrollbar?.grab_offset(point)
    }

    pub fn scrollbar_track_contains(&self, point: Point) -> bool {
        self.scrollbar.is_some_and(|bar| bar.track_contains(point))
    }

    pub fn scroll_offset_for_track_click(
        &self,
        pointer_y: f32,
        max_scroll_offset: f32,
    ) -> Option<f32> {
        let bar = self.scrollbar?;
        Some(if max_scroll_offset <= f32::EPSILON {
            0.0
        } else {
            bar.click_progress(pointer_y) * max_scroll_offset
        })
    }

    pub fn scroll_offset_for_thumb_drag(
        &self,
        pointer_y: f32,
        thumb_offset_y: f32,
        max_scroll_offset: f32,
    ) -> Option<f32> {
        let bar = self.scrollbar?;
        Some(if max_scroll_offset <= f32::EPSILON {
            0.0
        } else {
            bar.progress_for_drag(pointer_y, thumb_offset_y) * max_scroll_offset
        })
    }
}

pub fn compute_scrollable_panel_layout(
    size: (f32, f32),
    scroll_y: f32,
    content_height: f32,
    style: &PanelStyle,
) -> ScrollablePanelLayout {
    compute_scrollable_panel_layout_in_rect(
        Rect::from_xywh(0.0, 0.0, size.0, size.1),
        scroll_y,
        content_height,
        style,
    )
}

pub fn compute_scrollable_panel_layout_in_rect(
    rect: Rect,
    scroll_y: f32,
    content_height: f32,
    style: &PanelStyle,
) -> ScrollablePanelLayout {
    let panel = panel_rect(rect, style);
    ScrollablePanelLayout::new(panel, style, scroll_y, content_height, Lane::Padding)
}

pub(crate) fn panel_rect(rect: Rect, style: &PanelStyle) -> Rect {
    Rect::from_xywh(
        rect.left + style.viewport_padding,
        rect.top + style.viewport_padding,
        (rect.width() - style.viewport_padding * 2.0).max(0.0),
        (rect.height() - style.viewport_padding * 2.0).max(0.0),
    )
}

pub(crate) fn content_rect(panel: Rect, style: &PanelStyle, lane: Lane) -> Rect {
    let padding = style.content_padding;
    // Keep the width independent of overflow. Only a genuinely unpadded
    // host needs additional clearance to keep the track off its controls.
    let trailing = match lane {
        Lane::Padding => padding.right.max(style.scrollbar_width),
        Lane::Explicit(_) => padding.right,
    };
    Rect::from_xywh(
        panel.left + padding.left,
        panel.top + padding.top,
        (panel.width() - padding.left - trailing).max(0.0),
        (panel.height() - padding.top - padding.bottom).max(0.0),
    )
}

impl ScrollablePanelLayout {
    /// AppKit paints and tracks the scrollbar. Omitting the retained track
    /// here also removes its hover, click and drag targets.
    pub(crate) fn with_native_scrollbar(panel_rect: Rect, content_rect: Rect, height: f32) -> Self {
        Self {
            panel_rect,
            content_rect,
            total_content_height: height,
            scrollbar: None,
        }
    }

    pub(crate) fn new(
        panel: Rect,
        style: &PanelStyle,
        offset: f32,
        height: f32,
        lane: Lane,
    ) -> Self {
        let content = content_rect(panel, style, lane);
        let scrollbar = (height > content.height()).then(|| {
            let bounds = match lane {
                Lane::Padding => Rect::new(
                    content.right.min(panel.right),
                    panel.top,
                    panel.right,
                    panel.bottom,
                ),
                Lane::Explicit(gap) => gap,
            };
            // The grab margin belongs to the same strip as the paint. Controls
            // abutting a narrow gutter must still receive their edge pixels.
            Scrollbar::vertical_in_lane(
                bounds,
                content.height(),
                height,
                offset,
                style,
                HitArea::Clipped(bounds),
            )
        });
        Self {
            panel_rect: panel,
            content_rect: content,
            total_content_height: height,
            scrollbar,
        }
    }
}

pub fn draw_panel(canvas: &Canvas, style: &PanelStyle, layout: &ScrollablePanelLayout) {
    draw_background(canvas, style, layout.panel_rect);
    if let Some(bar) = layout.scrollbar {
        bar.draw(canvas, style, false);
    }
}

pub(crate) fn draw_background(canvas: &Canvas, style: &PanelStyle, panel: Rect) {
    canvas.clear(style.background);

    let mut shadow = Paint::default();
    shadow.set_anti_alias(true);
    shadow.set_color(style.shadow);

    canvas.draw_round_rect(
        Rect::from_xywh(
            panel.left + style.shadow_offset.x,
            panel.top + style.shadow_offset.y,
            panel.width(),
            panel.height(),
        ),
        style.border_radius,
        style.border_radius,
        &shadow,
    );

    let mut fill = Paint::default();
    fill.set_anti_alias(true);
    fill.set_color(style.fill);

    canvas.draw_round_rect(panel, style.border_radius, style.border_radius, &fill);
}
