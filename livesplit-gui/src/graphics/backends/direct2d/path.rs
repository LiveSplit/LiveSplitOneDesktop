//! Direct2D path geometries behind [`crate::graphics::Path`] and
//! [`crate::graphics::PathBuilder`].
//!
//! A path is an immutable, shared Direct2D geometry plus the bounds of its
//! points. Geometries are device-independent factory resources, so paths can
//! be built without a canvas and drawn on any canvas of this backend.

use crate::graphics::{
    Paint, PaintStyle, Point, RRect, Rect,
    backends::direct2d::{self, factories},
};
use std::rc::Rc;
use windows::{
    Win32::Graphics::Direct2D::{
        Common::{
            D2D_SIZE_F, D2D1_BEZIER_SEGMENT, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
            D2D1_FIGURE_END_OPEN, D2D1_FILL_MODE_WINDING,
        },
        D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_COMBINE_MODE_UNION,
        D2D1_DEFAULT_FLATTENING_TOLERANCE, D2D1_QUADRATIC_BEZIER_SEGMENT,
        D2D1_SWEEP_DIRECTION_CLOCKWISE, ID2D1Geometry, ID2D1GeometrySink,
    },
    core::{Interface, Result},
};

/// Immutable vector geometry: contours of lines and Bézier curves filled
/// with the nonzero winding rule. Cloning is cheap (shared native storage).
#[derive(Clone, Default)]
pub struct Path(Option<Rc<Geometry>>);

struct Geometry {
    native: ID2D1Geometry,
    /// The bounds of every point including control points, as Skia reports
    /// them; tight bounds come from Direct2D on demand.
    bounds: Rect,
}

impl Path {
    /// The native geometry, or `None` for a path without verbs.
    pub(crate) fn native(&self) -> Option<&ID2D1Geometry> {
        self.0.as_ref().map(|geometry| &geometry.native)
    }

    fn from_native(native: ID2D1Geometry) -> Self {
        // SAFETY: The geometry is a live factory resource; a null transform
        // asks for its own bounds.
        let bounds = unsafe { native.GetBounds(None) }
            .map(direct2d::from_rect)
            .unwrap_or_else(|_| Rect::new_empty());
        Self(Some(Rc::new(Geometry { native, bounds })))
    }

    /// A single open segment.
    pub fn line(a: impl Into<Point>, b: impl Into<Point>) -> Self {
        let mut builder = PathBuilder::new();
        builder.move_to(a).line_to(b);
        builder.detach()
    }

    /// A closed circle, clockwise.
    pub fn circle(center: impl Into<Point>, radius: f32) -> Self {
        let center = center.into();
        let radii = Point::new(radius, radius);
        let mut builder = PathBuilder::new();
        // Quarter arcs: a half-circle arc is ambiguous in Direct2D.
        builder
            .move_to((center.x + radius, center.y))
            .arc_to((center.x, center.y + radius), radii)
            .arc_to((center.x - radius, center.y), radii)
            .arc_to((center.x, center.y - radius), radii)
            .arc_to((center.x + radius, center.y), radii)
            .close();
        builder.detach()
    }

    /// A closed rectangle, clockwise from the top left.
    pub fn rect(rect: impl AsRef<Rect>) -> Self {
        let rect = rect.as_ref();
        let mut builder = PathBuilder::new();
        builder
            .move_to((rect.left, rect.top))
            .line_to((rect.right, rect.top))
            .line_to((rect.right, rect.bottom))
            .line_to((rect.left, rect.bottom))
            .close();
        builder.detach()
    }

    /// A closed rounded rectangle, clockwise.
    pub fn rrect(rrect: impl AsRef<RRect>) -> Self {
        let rrect = rrect.as_ref();
        let rect = rrect.rect();
        // Upper-left, upper-right, lower-right, lower-left.
        let [ul, ur, lr, ll] = *rrect.radii();
        let mut builder = PathBuilder::new();
        builder
            .move_to((rect.left + ul.x, rect.top))
            .line_to((rect.right - ur.x, rect.top))
            .arc_to((rect.right, rect.top + ur.y), ur)
            .line_to((rect.right, rect.bottom - lr.y))
            .arc_to((rect.right - lr.x, rect.bottom), lr)
            .line_to((rect.left + ll.x, rect.bottom))
            .arc_to((rect.left, rect.bottom - ll.y), ll)
            .line_to((rect.left, rect.top + ul.y))
            .arc_to((rect.left + ul.x, rect.top), ul)
            .close();
        builder.detach()
    }

    /// Whether the path has no verbs at all.
    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    /// The bounds of all points, including Bézier control points.
    pub fn bounds(&self) -> Rect {
        self.0
            .as_ref()
            .map_or_else(Rect::new_empty, |geometry| geometry.bounds)
    }

    /// The bounds of the curves themselves, excluding control points that lie
    /// outside them. Costs a pass over the curves, so cache it.
    pub fn compute_tight_bounds(&self) -> Rect {
        let Some(native) = self.native() else {
            return Rect::new_empty();
        };

        // SAFETY: The geometry is a live factory resource.
        unsafe { native.GetBounds(None) }
            .map(direct2d::from_rect)
            .unwrap_or_else(|_| Rect::new_empty())
    }

    /// The filled outline of stroking this path with `paint`'s stroke width,
    /// caps and joins. Curves are flattened finely enough for drawing at
    /// `device_scale` device pixels per unit. `None` when the stroke has no
    /// outline, as for a hairline.
    pub fn stroke_outline(&self, paint: &Paint, device_scale: f32) -> Option<Self> {
        if paint.style() == PaintStyle::Fill {
            return Some(self.clone());
        }

        if paint.stroke_width() == 0.0 {
            return None;
        }

        let native = self.native()?;
        let tolerance = D2D1_DEFAULT_FLATTENING_TOLERANCE / device_scale.max(f32::EPSILON);
        let stroke = factories().stroke_style(paint.stroke_cap(), paint.stroke_join(), false);
        let outline = write_geometry(|sink| {
            // SAFETY: The geometry, stroke style and sink are live; the sink
            // receives the widened outline and is closed by `write_geometry`.
            unsafe { native.Widen(paint.stroke_width(), stroke, None, tolerance, sink) }
        });
        let outline = direct2d::reported(outline, "outline a stroked path")?;

        match paint.style() {
            PaintStyle::StrokeAndFill => Self::union([self, &outline]),
            PaintStyle::Stroke | PaintStyle::Fill => Some(outline),
        }
    }

    /// The union of every path's filled area as one path without overlapping
    /// contours, or `None` when the union cannot be resolved.
    pub fn union<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Option<Self> {
        let mut union: Option<ID2D1Geometry> = None;
        for path in paths {
            let Some(native) = path.native() else {
                continue;
            };

            union = Some(match union {
                // Combining also removes self-overlap within the first path.
                None => combine(native, native)?,
                Some(union) => combine(&union, native)?,
            });
        }

        Some(union.map_or_else(Self::default, Self::from_native))
    }
}

fn combine(a: &ID2D1Geometry, b: &ID2D1Geometry) -> Option<ID2D1Geometry> {
    let union = write_geometry(|sink| {
        // SAFETY: Both geometries and the sink are live factory resources.
        unsafe {
            a.CombineWithGeometry(
                b,
                D2D1_COMBINE_MODE_UNION,
                None,
                D2D1_DEFAULT_FLATTENING_TOLERANCE,
                sink,
            )
        }
    });
    direct2d::reported(union, "unite paths").and_then(|path| path.native().cloned())
}

/// A new path geometry filled by `write`, which receives an open sink.
fn write_geometry(write: impl FnOnce(&ID2D1GeometrySink) -> Result<()>) -> Result<Path> {
    // SAFETY: Creating and opening a path geometry has no preconditions.
    let geometry = unsafe { factories().d2d.CreatePathGeometry()? };
    // SAFETY: A new geometry can be opened exactly once.
    let sink = unsafe { geometry.Open()? };
    write(&sink)?;
    // SAFETY: The sink was opened above and is closed exactly once.
    unsafe { sink.Close()? };
    Ok(Path::from_native(geometry.cast()?))
}

#[derive(Clone, Copy)]
enum Verb {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Cubic(Point, Point, Point),
    /// A clockwise elliptical arc of less than 180° with the given radii.
    Arc(Point, Point),
    Close,
}

/// Builds a [`Path`] contour by contour.
#[derive(Default)]
pub struct PathBuilder {
    verbs: Vec<Verb>,
    bounds: Option<Rect>,
}

impl PathBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    fn include(&mut self, point: Point) {
        // `Rect::join` skips empty rects, and a single point is one, so grow
        // the bounds by hand.
        self.bounds = Some(match self.bounds {
            Some(bounds) => Rect::new(
                bounds.left.min(point.x),
                bounds.top.min(point.y),
                bounds.right.max(point.x),
                bounds.bottom.max(point.y),
            ),
            None => Rect::new(point.x, point.y, point.x, point.y),
        });
    }

    /// Start a new contour at `point`.
    pub fn move_to(&mut self, point: impl Into<Point>) -> &mut Self {
        let point = point.into();
        self.include(point);
        self.verbs.push(Verb::Move(point));
        self
    }

    pub fn line_to(&mut self, point: impl Into<Point>) -> &mut Self {
        let point = point.into();
        self.include(point);
        self.verbs.push(Verb::Line(point));
        self
    }

    /// Lines through every point in order.
    pub fn polyline_to(&mut self, points: &[Point]) -> &mut Self {
        for &point in points {
            self.line_to(point);
        }
        self
    }

    /// A quadratic Bézier curve with control point `p1` ending at `p2`.
    pub fn quad_to(&mut self, p1: impl Into<Point>, p2: impl Into<Point>) -> &mut Self {
        let (p1, p2) = (p1.into(), p2.into());
        self.include(p1);
        self.include(p2);
        self.verbs.push(Verb::Quad(p1, p2));
        self
    }

    /// A cubic Bézier curve with control points `p1` and `p2` ending at `p3`.
    pub fn cubic_to(
        &mut self,
        p1: impl Into<Point>,
        p2: impl Into<Point>,
        p3: impl Into<Point>,
    ) -> &mut Self {
        let (p1, p2, p3) = (p1.into(), p2.into(), p3.into());
        self.include(p1);
        self.include(p2);
        self.include(p3);
        self.verbs.push(Verb::Cubic(p1, p2, p3));
        self
    }

    /// A clockwise quarter (or smaller) elliptical arc to `end`. Zero radii
    /// draw a straight line, as for square corners.
    fn arc_to(&mut self, end: impl Into<Point>, radii: Point) -> &mut Self {
        let end = end.into();
        self.include(end);
        // Skia's bounds include a conic's control point, the corner of the
        // arc's bounding box; quarter arcs here always span that box.
        self.verbs.push(if radii.x > 0.0 && radii.y > 0.0 {
            Verb::Arc(end, radii)
        } else {
            Verb::Line(end)
        });
        self
    }

    /// Close the current contour back to its start.
    pub fn close(&mut self) -> &mut Self {
        self.verbs.push(Verb::Close);
        self
    }

    /// The path built so far; the builder starts over empty.
    pub fn detach(&mut self) -> Path {
        let verbs = std::mem::take(&mut self.verbs);
        let bounds = self.bounds.take();
        if verbs.is_empty() {
            return Path::default();
        }

        let Some(path) = direct2d::reported(
            write_geometry(|sink| write_verbs(sink, &verbs)),
            "build a path",
        ) else {
            return Path::default();
        };

        // Keep Skia's control-point bounds rather than Direct2D's tight ones.
        let native = path.native().cloned();
        match (native, bounds) {
            (Some(native), Some(bounds)) => Path(Some(Rc::new(Geometry { native, bounds }))),
            _ => path,
        }
    }
}

fn write_verbs(sink: &ID2D1GeometrySink, verbs: &[Verb]) -> Result<()> {
    let point = direct2d::vector;
    let mut open = false;
    let mut start = Point::default();
    let mut current = Point::default();

    // SAFETY: The sink is open for the whole call; every segment is added
    // between a BeginFigure and its EndFigure, as Direct2D requires.
    unsafe {
        sink.SetFillMode(D2D1_FILL_MODE_WINDING);
        let begin = |open: &mut bool, at: Point| {
            if !*open {
                sink.BeginFigure(point(at), D2D1_FIGURE_BEGIN_FILLED);
                *open = true;
            }
        };

        for &verb in verbs {
            match verb {
                Verb::Move(at) => {
                    if open {
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        open = false;
                    }
                    start = at;
                    current = at;
                }
                Verb::Line(to) => {
                    // Like Skia, drawing without a move starts at the last
                    // point (the origin for a new path).
                    begin(&mut open, current);
                    sink.AddLine(point(to));
                    current = to;
                }
                Verb::Quad(p1, p2) => {
                    begin(&mut open, current);
                    sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                        point1: point(p1),
                        point2: point(p2),
                    });
                    current = p2;
                }
                Verb::Cubic(p1, p2, p3) => {
                    begin(&mut open, current);
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: point(p1),
                        point2: point(p2),
                        point3: point(p3),
                    });
                    current = p3;
                }
                Verb::Arc(to, radii) => {
                    begin(&mut open, current);
                    sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: point(to),
                        size: D2D_SIZE_F {
                            width: radii.x,
                            height: radii.y,
                        },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: D2D1_ARC_SIZE_SMALL,
                    });
                    current = to;
                }
                Verb::Close => {
                    if open {
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        open = false;
                    }
                    current = start;
                }
            }
        }

        if open {
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
        }
    }

    Ok(())
}
