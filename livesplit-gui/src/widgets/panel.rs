use skia_safe::{Canvas, Color, Paint, Point, Rect};

#[derive(Clone, Copy, Debug, Default)]
pub struct Insets {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

impl Insets {
    pub const fn all(value: f32) -> Self {
        Self {
            left: value,
            right: value,
            top: value,
            bottom: value,
        }
    }

    pub const fn symmetric(horizontal: f32, vertical: f32) -> Self {
        Self {
            left: horizontal,
            right: horizontal,
            top: vertical,
            bottom: vertical,
        }
    }
}

#[derive(Clone)]
pub struct PanelStyle {
    pub background: Color,
    pub fill: Color,
    pub shadow: Color,
    pub viewport_padding: f32,
    pub content_padding: Insets,
    pub border_radius: f32,
    pub shadow_offset: Point,
    pub scrollbar_track: Color,
    pub scrollbar_thumb: Color,
    pub scrollbar_width: f32,
    pub scrollbar_margin: f32,
    pub scrollbar_radius: f32,
    pub scrollbar_min_thumb_height: f32,
    pub scrollbar_gutter: f32,
}

impl Default for PanelStyle {
    fn default() -> Self {
        Self {
            background: Color::from_rgb(14, 18, 30),
            fill: Color::from_rgb(24, 32, 48),
            shadow: Color::from_argb(40, 0, 0, 0),
            viewport_padding: 54.0,
            content_padding: Insets {
                left: 38.0,
                right: 38.0,
                top: 52.0,
                bottom: 40.0,
            },
            border_radius: 28.0,
            shadow_offset: Point::new(10.0, 12.0),
            scrollbar_track: Color::from_argb(90, 48, 61, 84),
            scrollbar_thumb: Color::from_argb(210, 137, 167, 210),
            scrollbar_width: 9.0,
            scrollbar_margin: 14.0,
            scrollbar_radius: 999.0,
            scrollbar_min_thumb_height: 44.0,
            scrollbar_gutter: 20.0,
        }
    }
}

#[derive(Clone, Copy)]
struct ScrollbarLayout {
    track_rect: Rect,
    thumb_rect: Rect,
}

#[derive(Clone)]
pub struct ScrollablePanelLayout {
    panel_rect: Rect,
    content_rect: Rect,
    total_content_height: f32,
    scrollbar: Option<ScrollbarLayout>,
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

    pub fn scrollbar_thumb_contains(&self, point: Point) -> bool {
        self.scrollbar
            .is_some_and(|scrollbar| rect_contains(scrollbar.thumb_rect, point, 4.0))
    }

    pub fn scrollbar_thumb_drag_offset(&self, point: Point) -> Option<f32> {
        let scrollbar = self.scrollbar?;
        rect_contains(scrollbar.thumb_rect, point, 4.0)
            .then_some(point.y - scrollbar.thumb_rect.top)
    }

    pub fn scrollbar_track_contains(&self, point: Point) -> bool {
        self.scrollbar
            .is_some_and(|scrollbar| rect_contains(scrollbar.track_rect, point, 4.0))
    }

    pub fn scroll_offset_for_track_click(
        &self,
        pointer_y: f32,
        max_scroll_offset: f32,
    ) -> Option<f32> {
        let scrollbar = self.scrollbar?;
        self.scroll_offset_for_thumb_drag(
            pointer_y,
            scrollbar.thumb_rect.height() * 0.5,
            max_scroll_offset,
        )
    }

    pub fn scroll_offset_for_thumb_drag(
        &self,
        pointer_y: f32,
        thumb_offset_y: f32,
        max_scroll_offset: f32,
    ) -> Option<f32> {
        let scrollbar = self.scrollbar?;
        let thumb_travel = (scrollbar.track_rect.height() - scrollbar.thumb_rect.height()).max(0.0);
        if thumb_travel <= f32::EPSILON || max_scroll_offset <= f32::EPSILON {
            return Some(0.0);
        }

        let thumb_top = (pointer_y - thumb_offset_y).clamp(
            scrollbar.track_rect.top,
            scrollbar.track_rect.bottom - scrollbar.thumb_rect.height(),
        );
        let progress = (thumb_top - scrollbar.track_rect.top) / thumb_travel;
        Some(progress * max_scroll_offset)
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
    let panel_rect = Rect::from_xywh(
        rect.left + style.viewport_padding,
        rect.top + style.viewport_padding,
        (rect.width() - style.viewport_padding * 2.0).max(0.0),
        (rect.height() - style.viewport_padding * 2.0).max(0.0),
    );
    let content_rect = Rect::from_xywh(
        panel_rect.left + style.content_padding.left,
        panel_rect.top + style.content_padding.top,
        (panel_rect.width()
            - style.content_padding.left
            - style.content_padding.right
            - style.scrollbar_width
            - style.scrollbar_gutter)
            .max(0.0),
        (panel_rect.height() - style.content_padding.top - style.content_padding.bottom).max(0.0),
    );
    let scrollbar = compute_scrollbar_layout(style, panel_rect, content_rect.height(), content_height, scroll_y);

    ScrollablePanelLayout {
        panel_rect,
        content_rect,
        total_content_height: content_height,
        scrollbar,
    }
}

pub fn draw_panel(canvas: &Canvas, style: &PanelStyle, layout: &ScrollablePanelLayout) {
    canvas.clear(style.background);

    let mut shadow = Paint::default();
    shadow.set_anti_alias(true);
    shadow.set_color(style.shadow);
    canvas.draw_round_rect(
        Rect::from_xywh(
            layout.panel_rect.left + style.shadow_offset.x,
            layout.panel_rect.top + style.shadow_offset.y,
            layout.panel_rect.width(),
            layout.panel_rect.height(),
        ),
        style.border_radius,
        style.border_radius,
        &shadow,
    );

    let mut fill = Paint::default();
    fill.set_anti_alias(true);
    fill.set_color(style.fill);
    canvas.draw_round_rect(
        layout.panel_rect,
        style.border_radius,
        style.border_radius,
        &fill,
    );

    if let Some(scrollbar) = layout.scrollbar {
        let mut track = Paint::default();
        track.set_anti_alias(true);
        track.set_color(style.scrollbar_track);
        canvas.draw_round_rect(
            scrollbar.track_rect,
            style.scrollbar_radius,
            style.scrollbar_radius,
            &track,
        );

        let mut thumb = Paint::default();
        thumb.set_anti_alias(true);
        thumb.set_color(style.scrollbar_thumb);
        canvas.draw_round_rect(
            scrollbar.thumb_rect,
            style.scrollbar_radius,
            style.scrollbar_radius,
            &thumb,
        );
    }
}

fn compute_scrollbar_layout(
    style: &PanelStyle,
    panel_rect: Rect,
    viewport_height: f32,
    total_content_height: f32,
    scroll_y: f32,
) -> Option<ScrollbarLayout> {
    if total_content_height <= viewport_height {
        return None;
    }

    let track_height = (panel_rect.height() - style.scrollbar_margin * 2.0).max(1.0);
    let track_rect = Rect::from_xywh(
        panel_rect.right - style.scrollbar_margin - style.scrollbar_width,
        panel_rect.top + style.scrollbar_margin,
        style.scrollbar_width,
        track_height,
    );

    let visible_fraction = (viewport_height / total_content_height).clamp(0.0, 1.0);
    let thumb_height = (track_height * visible_fraction).max(style.scrollbar_min_thumb_height);
    let thumb_height = thumb_height.min(track_height);
    let max_scroll = (total_content_height - viewport_height).max(0.0);
    let thumb_travel = (track_height - thumb_height).max(0.0);
    let thumb_top = if max_scroll <= f32::EPSILON {
        track_rect.top
    } else {
        track_rect.top + (scroll_y / max_scroll).clamp(0.0, 1.0) * thumb_travel
    };
    let thumb_rect = Rect::from_xywh(track_rect.left, thumb_top, track_rect.width(), thumb_height);

    Some(ScrollbarLayout {
        track_rect,
        thumb_rect,
    })
}

fn rect_contains(rect: Rect, point: Point, hit_slop: f32) -> bool {
    point.x >= rect.left - hit_slop
        && point.x <= rect.right + hit_slop
        && point.y >= rect.top - hit_slop
        && point.y <= rect.bottom + hit_slop
}
