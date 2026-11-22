//! Skia paths behind [`crate::graphics::Path`] and [`crate::graphics::PathBuilder`].

use crate::graphics::{Paint, Point, RRect, Rect, backends::skia};
use skia_safe as sk;

/// Immutable vector geometry: contours of lines and Bézier curves filled
/// with the nonzero winding rule. Cloning is cheap (shared native storage).
#[derive(Clone, Default)]
pub struct Path(sk::Path);

impl Path {
    pub(crate) fn native(&self) -> &sk::Path {
        &self.0
    }

    /// A single open segment.
    pub fn line(a: impl Into<Point>, b: impl Into<Point>) -> Self {
        Self(sk::Path::line(skia::point(a.into()), skia::point(b.into())))
    }

    /// A closed circle, clockwise.
    pub fn circle(center: impl Into<Point>, radius: f32) -> Self {
        Self(sk::Path::circle(skia::point(center.into()), radius, None))
    }

    /// A closed rectangle, clockwise from the top left.
    pub fn rect(rect: impl AsRef<Rect>) -> Self {
        Self(sk::Path::rect(skia::rect(rect.as_ref()), None))
    }

    /// A closed rounded rectangle, clockwise.
    pub fn rrect(rrect: impl AsRef<RRect>) -> Self {
        Self(sk::Path::rrect(skia::rrect(rrect.as_ref()), None))
    }

    /// Whether the path has no verbs at all.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The bounds of all points, including Bézier control points.
    pub fn bounds(&self) -> Rect {
        skia::from_rect(*self.0.bounds())
    }

    /// The bounds of the curves themselves, excluding control points that lie
    /// outside them. Costs a pass over the curves, so cache it.
    pub fn compute_tight_bounds(&self) -> Rect {
        skia::from_rect(self.0.compute_tight_bounds())
    }

    /// The filled outline of stroking this path with `paint`'s stroke width,
    /// caps and joins. Curves are flattened finely enough for drawing at
    /// `device_scale` device pixels per unit. `None` when the stroke has no
    /// outline, as for a hairline.
    pub fn stroke_outline(&self, paint: &Paint, device_scale: f32) -> Option<Self> {
        let mut outline = sk::PathBuilder::new();
        sk::path_utils::fill_path_with_paint(
            &self.0,
            &skia::paint(paint),
            &mut outline,
            None,
            sk::Matrix::scale((device_scale, device_scale)),
        )
        .then(|| Self(outline.detach()))
    }

    /// The union of every path's filled area as one path without overlapping
    /// contours, or `None` when the union cannot be resolved.
    pub fn union<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Option<Self> {
        let mut union = sk::OpBuilder::default();
        for path in paths {
            union.add(&path.0, sk::PathOp::Union);
        }
        union.resolve().map(Self)
    }
}

/// Builds a [`Path`] contour by contour.
pub struct PathBuilder(sk::PathBuilder);

impl Default for PathBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl PathBuilder {
    pub fn new() -> Self {
        Self(sk::PathBuilder::new())
    }

    /// Start a new contour at `point`.
    pub fn move_to(&mut self, point: impl Into<Point>) -> &mut Self {
        self.0.move_to(skia::point(point.into()));
        self
    }

    pub fn line_to(&mut self, point: impl Into<Point>) -> &mut Self {
        self.0.line_to(skia::point(point.into()));
        self
    }

    /// Lines through every point in order.
    pub fn polyline_to(&mut self, points: &[Point]) -> &mut Self {
        for &point in points {
            self.0.line_to(skia::point(point));
        }
        self
    }

    /// A quadratic Bézier curve with control point `p1` ending at `p2`.
    pub fn quad_to(&mut self, p1: impl Into<Point>, p2: impl Into<Point>) -> &mut Self {
        self.0
            .quad_to(skia::point(p1.into()), skia::point(p2.into()));
        self
    }

    /// A cubic Bézier curve with control points `p1` and `p2` ending at `p3`.
    pub fn cubic_to(
        &mut self,
        p1: impl Into<Point>,
        p2: impl Into<Point>,
        p3: impl Into<Point>,
    ) -> &mut Self {
        self.0.cubic_to(
            skia::point(p1.into()),
            skia::point(p2.into()),
            skia::point(p3.into()),
        );
        self
    }

    /// Close the current contour back to its start.
    pub fn close(&mut self) -> &mut Self {
        self.0.close();
        self
    }

    /// The path built so far; the builder starts over empty.
    pub fn detach(&mut self) -> Path {
        Path(self.0.detach())
    }
}
