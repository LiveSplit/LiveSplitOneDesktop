//! Static vector-icon geometry shared by catalogs and rendering consumers.
//!
//! Owns descriptions and constant constructors, not SVG parsing, compiled paths,
//! widgets, theme or native resources. Callers provide static strings/slices;
//! validation and compiled-geometry allocation remain the renderer's responsibility.

#[derive(Clone, Copy, Debug)]
pub struct IconViewBox {
    pub min_x: f32,
    pub min_y: f32,
    pub width: f32,
    pub height: f32,
}

impl IconViewBox {
    pub const fn new(min_x: f32, min_y: f32, width: f32, height: f32) -> Self {
        Self {
            min_x,
            min_y,
            width,
            height,
        }
    }
}

impl Default for IconViewBox {
    fn default() -> Self {
        Self::new(0.0, 0.0, 24.0, 24.0)
    }
}

pub struct IconDefinition {
    pub view_box: IconViewBox,
    pub elements: &'static [IconElement],
}

impl IconDefinition {
    pub const fn new(elements: &'static [IconElement]) -> Self {
        Self {
            view_box: IconViewBox::new(0.0, 0.0, 24.0, 24.0),
            elements,
        }
    }

    pub const fn with_view_box(view_box: IconViewBox, elements: &'static [IconElement]) -> Self {
        Self { view_box, elements }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum IconPaintStyle {
    Stroke,
    Fill,
}

#[derive(Clone, Copy, Debug)]
pub enum IconElement {
    Path(&'static str, IconPaintStyle),
    Polyline(&'static str, IconPaintStyle),
    Polygon(&'static str, IconPaintStyle),
    Line {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        style: IconPaintStyle,
    },
    Circle {
        cx: f32,
        cy: f32,
        r: f32,
        style: IconPaintStyle,
    },
    Rect {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        rx: f32,
        ry: f32,
        style: IconPaintStyle,
    },
}

impl IconElement {
    pub const fn path(data: &'static str) -> Self {
        Self::Path(data, IconPaintStyle::Stroke)
    }

    pub const fn filled_path(data: &'static str) -> Self {
        Self::Path(data, IconPaintStyle::Fill)
    }

    pub const fn polyline(points: &'static str) -> Self {
        Self::Polyline(points, IconPaintStyle::Stroke)
    }

    pub const fn filled_polyline(points: &'static str) -> Self {
        Self::Polyline(points, IconPaintStyle::Fill)
    }

    pub const fn polygon(points: &'static str) -> Self {
        Self::Polygon(points, IconPaintStyle::Stroke)
    }

    pub const fn filled_polygon(points: &'static str) -> Self {
        Self::Polygon(points, IconPaintStyle::Fill)
    }

    pub const fn line(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self::Line {
            x1,
            y1,
            x2,
            y2,
            style: IconPaintStyle::Stroke,
        }
    }

    pub const fn circle(cx: f32, cy: f32, r: f32) -> Self {
        Self::Circle {
            cx,
            cy,
            r,
            style: IconPaintStyle::Stroke,
        }
    }

    pub const fn filled_circle(cx: f32, cy: f32, r: f32) -> Self {
        Self::Circle {
            cx,
            cy,
            r,
            style: IconPaintStyle::Fill,
        }
    }

    pub const fn rect(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self::Rect {
            x,
            y,
            width,
            height,
            rx: 0.0,
            ry: 0.0,
            style: IconPaintStyle::Stroke,
        }
    }

    pub const fn round_rect(x: f32, y: f32, width: f32, height: f32, radius: f32) -> Self {
        Self::Rect {
            x,
            y,
            width,
            height,
            rx: radius,
            ry: radius,
            style: IconPaintStyle::Stroke,
        }
    }

    pub const fn filled_rect(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self::Rect {
            x,
            y,
            width,
            height,
            rx: 0.0,
            ry: 0.0,
            style: IconPaintStyle::Fill,
        }
    }

    pub const fn filled_round_rect(x: f32, y: f32, width: f32, height: f32, radius: f32) -> Self {
        Self::Rect {
            x,
            y,
            width,
            height,
            rx: radius,
            ry: radius,
            style: IconPaintStyle::Fill,
        }
    }
}
