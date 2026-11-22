//! Compile static SVG-shaped icon definitions into validated drawing paths.
//!
//! Bounds and stroke coverage are computed once, including zero-area line
//! segments. Controls borrow the compiled paths and choose their own fitting,
//! paint and accessibility behavior.

use crate::graphics::{
    Path, PathBuilder, Point, RRect, Rect,
    icons::model::{IconDefinition, IconElement, IconPaintStyle, IconViewBox},
};
use std::{error::Error, fmt};
use svgtypes::{PointsParser, SimplePathSegment, SimplifyingPathParser};

#[derive(Clone)]
pub(crate) struct CompiledIconElement {
    pub(crate) path: Path,
    pub(crate) style: IconPaintStyle,
}

/// Compiled vector paths shared by icon controls. Construction validates the
/// definition; this geometry owns no widget bounds, focus or accessibility state.
#[derive(Clone)]
pub struct IconGeometry {
    view_box: IconViewBox,
    bounds: Rect,
    has_stroke: bool,
    elements: Vec<CompiledIconElement>,
}

impl IconGeometry {
    pub fn from_definition(definition: &IconDefinition) -> Result<Self, IconParseError> {
        if definition.view_box.width <= 0.0 || definition.view_box.height <= 0.0 {
            return Err(IconParseError::new(
                "icon viewBox must have positive width and height",
            ));
        }

        let elements = definition
            .elements
            .iter()
            .map(compile_icon_element)
            .collect::<Result<Vec<_>, _>>()?;

        // Optical fitting uses immutable path bounds. Compute them once during
        // compilation, never during a frame. Explicit coordinate union retains
        // zero-area bounds belonging to horizontal and vertical strokes.
        let bounds = elements
            .iter()
            .filter(|element| !element.path.is_empty())
            .map(|element| element.path.compute_tight_bounds())
            .reduce(|a, b| {
                Rect::new(
                    a.left.min(b.left),
                    a.top.min(b.top),
                    a.right.max(b.right),
                    a.bottom.max(b.bottom),
                )
            })
            .unwrap_or_default();
        let has_stroke = elements
            .iter()
            .any(|element| matches!(element.style, IconPaintStyle::Stroke));

        Ok(Self {
            view_box: definition.view_box,
            bounds,
            has_stroke,
            elements,
        })
    }

    pub(crate) fn elements(&self) -> &[CompiledIconElement] {
        &self.elements
    }

    pub(crate) fn bounds(&self) -> Rect {
        self.bounds
    }

    pub(crate) fn has_stroke(&self) -> bool {
        self.has_stroke
    }

    pub fn view_box(&self) -> IconViewBox {
        self.view_box
    }
}

#[derive(Debug, Clone)]
pub struct IconParseError(String);

impl IconParseError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for IconParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for IconParseError {}

fn compile_icon_element(element: &IconElement) -> Result<CompiledIconElement, IconParseError> {
    match element {
        IconElement::Path(data, style) => compile_path_data(data).map(|path| CompiledIconElement {
            path,
            style: *style,
        }),
        IconElement::Polyline(points, style) => {
            compile_points_path(points, false).map(|path| CompiledIconElement {
                path,
                style: *style,
            })
        }
        IconElement::Polygon(points, style) => {
            compile_points_path(points, true).map(|path| CompiledIconElement {
                path,
                style: *style,
            })
        }

        IconElement::Line {
            x1,
            y1,
            x2,
            y2,
            style,
        } => Ok(CompiledIconElement {
            path: Path::line((*x1, *y1), (*x2, *y2)),
            style: *style,
        }),
        IconElement::Circle { cx, cy, r, style } => Ok(CompiledIconElement {
            path: Path::circle((*cx, *cy), *r),
            style: *style,
        }),
        IconElement::Rect {
            x,
            y,
            width,
            height,
            rx,
            ry,
            style,
        } => compile_rect(*x, *y, *width, *height, *rx, *ry).map(|path| CompiledIconElement {
            path,
            style: *style,
        }),
    }
}

fn compile_path_data(data: &str) -> Result<Path, IconParseError> {
    let mut builder = PathBuilder::new();

    for segment in SimplifyingPathParser::from(data) {
        match segment
            .map_err(|error| IconParseError::new(format!("invalid SVG path data: {error}")))?
        {
            SimplePathSegment::MoveTo { x, y } => {
                builder.move_to(Point::new(x as f32, y as f32));
            }
            SimplePathSegment::LineTo { x, y } => {
                builder.line_to(Point::new(x as f32, y as f32));
            }
            SimplePathSegment::Quadratic { x1, y1, x, y } => {
                builder.quad_to(
                    Point::new(x1 as f32, y1 as f32),
                    Point::new(x as f32, y as f32),
                );
            }

            SimplePathSegment::CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => {
                builder.cubic_to(
                    Point::new(x1 as f32, y1 as f32),
                    Point::new(x2 as f32, y2 as f32),
                    Point::new(x as f32, y as f32),
                );
            }
            SimplePathSegment::ClosePath => {
                builder.close();
            }
        }
    }

    Ok(builder.detach())
}

fn compile_points_path(points: &str, closed: bool) -> Result<Path, IconParseError> {
    let points = PointsParser::from(points)
        .map(|(x, y)| Point::new(x as f32, y as f32))
        .collect::<Vec<_>>();

    if points.len() < 2 {
        return Err(IconParseError::new(
            "polyline and polygon icon elements require at least two points",
        ));
    }

    let mut builder = PathBuilder::new();
    builder.move_to(points[0]);
    builder.polyline_to(&points[1..]);

    if closed {
        builder.close();
    }

    Ok(builder.detach())
}

fn compile_rect(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    rx: f32,
    ry: f32,
) -> Result<Path, IconParseError> {
    if width <= 0.0 || height <= 0.0 {
        return Err(IconParseError::new(
            "rect icon elements require positive width and height",
        ));
    }

    let rect = Rect::from_xywh(x, y, width, height);

    if rx > 0.0 || ry > 0.0 {
        let x_radius = if rx > 0.0 { rx } else { ry };
        let y_radius = if ry > 0.0 { ry } else { rx };
        Ok(Path::rrect(RRect::new_rect_xy(rect, x_radius, y_radius)))
    } else {
        Ok(Path::rect(rect))
    }
}

#[cfg(test)]
mod tests {
    use super::{IconDefinition, IconElement, IconGeometry};

    #[test]
    fn malformed_svg_fails_before_geometry_can_be_painted() {
        const INVALID: IconDefinition = IconDefinition::new(&[IconElement::path("M0 0 L!")]);
        assert!(IconGeometry::from_definition(&INVALID).is_err());
    }
}
