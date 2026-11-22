//! Backend-independent 2D geometry: points, sizes, rectangles, rounded
//! rectangles and affine matrices in logical (pre-transform) units.
//!
//! These are plain values. They own no native resources and every graphics
//! backend converts them at its drawing boundary, so widgets, layout and tests
//! never depend on a particular rasterizer. The method names and edge-case
//! semantics deliberately match the Skia geometry the GUI was written against
//! (half-open containment, NaN-aware emptiness, `intersect` returning whether a
//! non-empty overlap exists): layout and hit testing depend on those exact
//! answers, so a backend change must not silently change them.

use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

/// A position or displacement in logical units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// A displacement; geometry does not distinguish it from a position.
pub type Vector = Point;

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// The Euclidean distance from the origin.
    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }

    /// The Euclidean distance between two points.
    pub fn distance(a: Self, b: Self) -> f32 {
        (a - b).length()
    }

    pub fn is_zero(self) -> bool {
        self.x == 0.0 && self.y == 0.0
    }

    pub fn offset(&mut self, delta: impl Into<Vector>) {
        *self += delta.into();
    }
}

impl From<(f32, f32)> for Point {
    fn from((x, y): (f32, f32)) -> Self {
        Self::new(x, y)
    }
}

impl From<(i32, i32)> for Point {
    fn from((x, y): (i32, i32)) -> Self {
        Self::new(x as f32, y as f32)
    }
}

impl Add for Point {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl AddAssign for Point {
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}

impl Sub for Point {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl SubAssign for Point {
    fn sub_assign(&mut self, rhs: Self) {
        *self = *self - rhs;
    }
}

impl Neg for Point {
    type Output = Self;

    fn neg(self) -> Self {
        Self::new(-self.x, -self.y)
    }
}

impl Mul<f32> for Point {
    type Output = Self;

    fn mul(self, rhs: f32) -> Self {
        Self::new(self.x * rhs, self.y * rhs)
    }
}

impl Div<f32> for Point {
    type Output = Self;

    fn div(self, rhs: f32) -> Self {
        Self::new(self.x / rhs, self.y / rhs)
    }
}

/// A width and height in logical units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }

    /// Whether either extent is zero or negative (or NaN).
    pub fn is_empty(self) -> bool {
        !(self.width > 0.0 && self.height > 0.0)
    }
}

impl From<(f32, f32)> for Size {
    fn from((width, height): (f32, f32)) -> Self {
        Self::new(width, height)
    }
}

/// An integer rectangle, produced by rounding a [`Rect`] to whole pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct IRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl IRect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub const fn width(&self) -> i32 {
        self.right - self.left
    }

    pub const fn height(&self) -> i32 {
        self.bottom - self.top
    }

    pub const fn is_empty(&self) -> bool {
        !(self.left < self.right && self.top < self.bottom)
    }

    /// The overlap of two half-open pixel rectangles, or `None` for disjoint
    /// or empty rectangles (including a shared edge).
    pub fn intersection(self, other: Self) -> Option<Self> {
        let rect = Self::new(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        );
        (!rect.is_empty()).then_some(rect)
    }

    /// The smallest enclosing pixel rectangle. Empty inputs contribute no pixels.
    pub fn union(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        Self::new(
            self.left.min(other.left),
            self.top.min(other.top),
            self.right.max(other.right),
            self.bottom.max(other.bottom),
        )
    }
}

/// An axis-aligned rectangle given by its edges.
///
/// The edges are public, as callers adjust single edges constantly. A rectangle
/// is empty unless `left < right` and `top < bottom`; NaN edges make it empty.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl AsRef<Rect> for Rect {
    fn as_ref(&self) -> &Rect {
        self
    }
}

impl Rect {
    pub const fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub const fn new_empty() -> Self {
        Self::new(0.0, 0.0, 0.0, 0.0)
    }

    pub const fn from_ltrb(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self::new(left, top, right, bottom)
    }

    pub const fn from_wh(width: f32, height: f32) -> Self {
        Self::new(0.0, 0.0, width, height)
    }

    pub fn from_xywh(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self::new(x, y, x + width, y + height)
    }

    pub fn from_size(size: impl Into<Size>) -> Self {
        let size = size.into();
        Self::from_wh(size.width, size.height)
    }

    pub fn from_point_and_size(origin: impl Into<Point>, size: impl Into<Size>) -> Self {
        let (origin, size) = (origin.into(), size.into());
        Self::from_xywh(origin.x, origin.y, size.width, size.height)
    }

    pub fn from_irect(rect: IRect) -> Self {
        Self::new(
            rect.left as f32,
            rect.top as f32,
            rect.right as f32,
            rect.bottom as f32,
        )
    }

    /// Written as the negation of "non-empty" so NaN edges count as empty.
    pub fn is_empty(&self) -> bool {
        !(self.left < self.right && self.top < self.bottom)
    }

    pub fn is_finite(&self) -> bool {
        self.left.is_finite()
            && self.top.is_finite()
            && self.right.is_finite()
            && self.bottom.is_finite()
    }

    pub const fn x(&self) -> f32 {
        self.left
    }

    pub const fn y(&self) -> f32 {
        self.top
    }

    pub const fn left(&self) -> f32 {
        self.left
    }

    pub const fn top(&self) -> f32 {
        self.top
    }

    pub const fn right(&self) -> f32 {
        self.right
    }

    pub const fn bottom(&self) -> f32 {
        self.bottom
    }

    pub fn width(&self) -> f32 {
        self.right - self.left
    }

    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }

    pub fn size(&self) -> Size {
        Size::new(self.width(), self.height())
    }

    /// Halves each edge before adding, so huge edges cannot overflow.
    pub fn center_x(&self) -> f32 {
        self.left * 0.5 + self.right * 0.5
    }

    pub fn center_y(&self) -> f32 {
        self.top * 0.5 + self.bottom * 0.5
    }

    pub fn center(&self) -> Point {
        Point::new(self.center_x(), self.center_y())
    }

    pub fn tl(&self) -> Point {
        Point::new(self.left, self.top)
    }

    pub fn br(&self) -> Point {
        Point::new(self.right, self.bottom)
    }

    pub fn set_empty(&mut self) {
        *self = Self::new_empty();
    }

    pub fn set_xywh(&mut self, x: f32, y: f32, width: f32, height: f32) {
        *self = Self::from_xywh(x, y, width, height);
    }

    /// The smallest rectangle containing every point, or `None` without
    /// points or with a non-finite coordinate.
    pub fn from_bounds(points: &[Point]) -> Option<Self> {
        let (first, rest) = points.split_first()?;
        let mut bounds = Self::new(first.x, first.y, first.x, first.y);
        for point in rest {
            bounds.left = bounds.left.min(point.x);
            bounds.top = bounds.top.min(point.y);
            bounds.right = bounds.right.max(point.x);
            bounds.bottom = bounds.bottom.max(point.y);
        }
        let finite = points.iter().all(|p| p.x.is_finite() && p.y.is_finite());
        finite.then_some(bounds)
    }

    #[must_use]
    pub fn with_offset(&self, delta: impl Into<Vector>) -> Self {
        let delta = delta.into();
        Self::new(
            self.left + delta.x,
            self.top + delta.y,
            self.right + delta.x,
            self.bottom + delta.y,
        )
    }

    #[must_use]
    pub fn with_inset(&self, delta: impl Into<Vector>) -> Self {
        let delta = delta.into();
        Self::new(
            self.left + delta.x,
            self.top + delta.y,
            self.right - delta.x,
            self.bottom - delta.y,
        )
    }

    #[must_use]
    pub fn with_outset(&self, delta: impl Into<Vector>) -> Self {
        let delta = delta.into();
        Self::new(
            self.left - delta.x,
            self.top - delta.y,
            self.right + delta.x,
            self.bottom + delta.y,
        )
    }

    pub fn offset(&mut self, delta: impl Into<Vector>) {
        *self = self.with_offset(delta);
    }

    pub fn inset(&mut self, delta: impl Into<Vector>) {
        *self = self.with_inset(delta);
    }

    pub fn outset(&mut self, delta: impl Into<Vector>) {
        *self = self.with_outset(delta);
    }

    /// Shrink to the overlap with `other` and return true, or leave this
    /// rectangle unchanged and return false when the overlap is empty.
    pub fn intersect(&mut self, other: impl AsRef<Rect>) -> bool {
        let other = other.as_ref();
        let left = self.left.max(other.left);
        let top = self.top.max(other.top);
        let right = self.right.min(other.right);
        let bottom = self.bottom.min(other.bottom);
        if !(left < right && top < bottom) {
            return false;
        }

        *self = Self::new(left, top, right, bottom);
        true
    }

    /// Whether the overlap with `other` is non-empty.
    pub fn intersects(&self, other: impl AsRef<Rect>) -> bool {
        let other = other.as_ref();
        self.left.max(other.left) < self.right.min(other.right)
            && self.top.max(other.top) < self.bottom.min(other.bottom)
    }

    /// Grow to include `other`. Empty rectangles contribute nothing: joining an
    /// empty rectangle is a no-op, and joining into an empty one replaces it.
    pub fn join(&mut self, other: impl AsRef<Rect>) {
        let other = *other.as_ref();
        if other.is_empty() {
            return;
        }

        if self.is_empty() {
            *self = other;
        } else {
            self.left = self.left.min(other.left);
            self.top = self.top.min(other.top);
            self.right = self.right.max(other.right);
            self.bottom = self.bottom.max(other.bottom);
        }
    }

    /// Swap reversed edges so `left <= right` and `top <= bottom`.
    pub fn sort(&mut self) {
        *self = self.sorted();
    }

    pub fn sorted(&self) -> Self {
        Self::new(
            self.left.min(self.right),
            self.top.min(self.bottom),
            self.left.max(self.right),
            self.top.max(self.bottom),
        )
    }

    /// Each edge rounded to the nearest whole pixel (halves round up).
    pub fn round(&self) -> IRect {
        IRect::new(
            round_to_int(self.left),
            round_to_int(self.top),
            round_to_int(self.right),
            round_to_int(self.bottom),
        )
    }

    /// The smallest whole-pixel rectangle that covers this one.
    pub fn round_out(&self) -> IRect {
        IRect::new(
            saturate_to_int(self.left.floor()),
            saturate_to_int(self.top.floor()),
            saturate_to_int(self.right.ceil()),
            saturate_to_int(self.bottom.ceil()),
        )
    }

    /// Hit-test a point against all four closed edges in the same coordinate space.
    /// Adjacent controls can both include a shared edge; their owner decides hit order.
    pub fn contains_point_inclusive(&self, point: Point) -> bool {
        point.x >= self.left
            && point.x <= self.right
            && point.y >= self.top
            && point.y <= self.bottom
    }

    /// Whether `item` lies inside. Points use half-open edges (the right and
    /// bottom edges are outside); a rectangle must be non-empty and lie within a
    /// non-empty rectangle, touching edges included.
    pub fn contains(&self, item: impl Containable) -> bool {
        item.is_inside(self)
    }
}

/// Values a [`Rect`] can contain: points and other rectangles.
pub trait Containable {
    fn is_inside(&self, rect: &Rect) -> bool;
}

impl Containable for Point {
    fn is_inside(&self, rect: &Rect) -> bool {
        self.x >= rect.left && self.x < rect.right && self.y >= rect.top && self.y < rect.bottom
    }
}

impl Containable for &Point {
    fn is_inside(&self, rect: &Rect) -> bool {
        (*self).is_inside(rect)
    }
}

impl Containable for Rect {
    fn is_inside(&self, rect: &Rect) -> bool {
        !self.is_empty()
            && !rect.is_empty()
            && rect.left <= self.left
            && rect.top <= self.top
            && rect.right >= self.right
            && rect.bottom >= self.bottom
    }
}

impl Containable for &Rect {
    fn is_inside(&self, rect: &Rect) -> bool {
        (*self).is_inside(rect)
    }
}

/// Round half up, saturating like a float-to-int cast.
fn round_to_int(value: f32) -> i32 {
    saturate_to_int((value + 0.5).floor())
}

fn saturate_to_int(value: f32) -> i32 {
    value as i32
}

/// A rectangle with elliptical corners.
///
/// Radii are stored per corner as (x, y) in the order upper-left, upper-right,
/// lower-right, lower-left. Constructors scale radii down proportionally when
/// neighbouring corners would overlap, so a stored value is always drawable as
/// given and backends need no further normalization.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RRect {
    rect: Rect,
    radii: [Point; 4],
}

impl AsRef<RRect> for RRect {
    fn as_ref(&self) -> &RRect {
        self
    }
}

impl RRect {
    /// A plain rectangle with square corners.
    pub fn new_rect(rect: impl AsRef<Rect>) -> Self {
        Self {
            rect: rect.as_ref().sorted(),
            radii: [Point::default(); 4],
        }
    }

    /// The same elliptical radius at every corner.
    pub fn new_rect_xy(rect: impl AsRef<Rect>, x_radius: f32, y_radius: f32) -> Self {
        Self::new_rect_radii(rect, &[Point::new(x_radius, y_radius); 4])
    }

    /// Per-corner radii in upper-left, upper-right, lower-right, lower-left
    /// order. Negative or non-finite radii count as square corners.
    pub fn new_rect_radii(rect: impl AsRef<Rect>, radii: &[Point; 4]) -> Self {
        let rect = rect.as_ref().sorted();
        let mut radii = radii.map(|radius| {
            if radius.x.is_finite() && radius.y.is_finite() && radius.x > 0.0 && radius.y > 0.0 {
                radius
            } else {
                Point::default()
            }
        });

        // Like CSS border radii: when the radii along an edge exceed the edge's
        // length, scale every radius by the smallest such ratio.
        let width = rect.width();
        let height = rect.height();
        let scale = [
            width / (radii[0].x + radii[1].x),
            height / (radii[1].y + radii[2].y),
            width / (radii[2].x + radii[3].x),
            height / (radii[3].y + radii[0].y),
        ]
        .into_iter()
        .filter(|ratio| ratio.is_finite())
        .fold(1.0_f32, f32::min);
        if scale < 1.0 {
            for radius in &mut radii {
                *radius = *radius * scale;
            }
        }

        Self { rect, radii }
    }

    pub fn rect(&self) -> &Rect {
        &self.rect
    }

    /// Radii in upper-left, upper-right, lower-right, lower-left order.
    pub fn radii(&self) -> &[Point; 4] {
        &self.radii
    }

    pub fn width(&self) -> f32 {
        self.rect.width()
    }

    pub fn height(&self) -> f32 {
        self.rect.height()
    }

    pub fn is_empty(&self) -> bool {
        self.rect.is_empty()
    }

    /// The same corners on a rectangle moved by `delta`.
    #[must_use]
    pub fn with_offset(&self, delta: impl Into<Vector>) -> Self {
        Self {
            rect: self.rect.with_offset(delta),
            radii: self.radii,
        }
    }
}

/// A 2D affine transform, as `x' = scale_x·x + skew_x·y + translate_x` and
/// `y' = skew_y·x + scale_y·y + translate_y`.
///
/// The GUI only ever scales and translates, so perspective is not modelled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix {
    pub scale_x: f32,
    pub skew_x: f32,
    pub translate_x: f32,
    pub skew_y: f32,
    pub scale_y: f32,
    pub translate_y: f32,
}

impl Default for Matrix {
    fn default() -> Self {
        Self::new_identity()
    }
}

impl Matrix {
    pub const fn new_identity() -> Self {
        Self {
            scale_x: 1.0,
            skew_x: 0.0,
            translate_x: 0.0,
            skew_y: 0.0,
            scale_y: 1.0,
            translate_y: 0.0,
        }
    }

    pub fn scale((scale_x, scale_y): (f32, f32)) -> Self {
        Self {
            scale_x,
            scale_y,
            ..Self::new_identity()
        }
    }

    pub fn translate(delta: impl Into<Vector>) -> Self {
        let delta = delta.into();
        Self {
            translate_x: delta.x,
            translate_y: delta.y,
            ..Self::new_identity()
        }
    }

    /// Scale about the origin, then translate.
    pub fn scale_translate(scale: (f32, f32), translate: impl Into<Vector>) -> Self {
        let translate = translate.into();
        Self {
            scale_x: scale.0,
            scale_y: scale.1,
            translate_x: translate.x,
            translate_y: translate.y,
            ..Self::new_identity()
        }
    }

    /// Map a point through this transform.
    pub fn map_point(&self, point: impl Into<Point>) -> Point {
        let point = point.into();
        Point::new(
            self.scale_x * point.x + self.skew_x * point.y + self.translate_x,
            self.skew_y * point.x + self.scale_y * point.y + self.translate_y,
        )
    }

    /// The largest factor by which this transform stretches any vector (the
    /// largest singular value of its linear part).
    pub fn max_scale(&self) -> f32 {
        let (a, b, c, d) = (self.scale_x, self.skew_x, self.skew_y, self.scale_y);
        // For the 2x2 linear part M, the singular values are the square roots
        // of the eigenvalues of MᵀM.
        let p = a * a + c * c;
        let q = b * b + d * d;
        let r = a * b + c * d;
        let mean = (p + q) * 0.5;
        let spread = (((p - q) * 0.5).powi(2) + r * r).sqrt();
        (mean + spread).max(0.0).sqrt()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_keep_half_open_containment_and_nan_emptiness() {
        let rect = Rect::from_xywh(0.0, 0.0, 10.0, 10.0);
        assert!(rect.contains(Point::new(0.0, 0.0)));
        assert!(!rect.contains(Point::new(10.0, 5.0)));
        assert!(rect.contains_point_inclusive(Point::new(10.0, 10.0)));
        assert!(!rect.contains_point_inclusive(Point::new(10.0, 10.5)));
        assert!(rect.contains(Rect::from_xywh(0.0, 0.0, 10.0, 10.0)));
        assert!(!rect.contains(Rect::new_empty()));
        assert!(Rect::new(0.0, 0.0, f32::NAN, 1.0).is_empty());
    }

    #[test]
    fn intersect_and_join_ignore_empty_results_and_inputs() {
        let mut rect = Rect::from_xywh(0.0, 0.0, 10.0, 10.0);
        assert!(!rect.intersect(Rect::from_xywh(10.0, 0.0, 5.0, 5.0)));
        assert_eq!(rect, Rect::from_xywh(0.0, 0.0, 10.0, 10.0));
        assert!(rect.intersect(Rect::from_xywh(5.0, 5.0, 10.0, 10.0)));
        assert_eq!(rect, Rect::new(5.0, 5.0, 10.0, 10.0));

        let mut joined = Rect::new_empty();
        joined.join(Rect::new(1.0, 1.0, 2.0, 2.0));
        joined.join(Rect::new_empty());
        assert_eq!(joined, Rect::new(1.0, 1.0, 2.0, 2.0));
    }

    #[test]
    fn rounded_rectangle_radii_shrink_to_fit_their_edges() {
        let rrect = RRect::new_rect_xy(Rect::from_wh(10.0, 4.0), 4.0, 4.0);
        assert_eq!(rrect.radii()[0], Point::new(2.0, 2.0));
    }

    #[test]
    fn max_scale_of_a_uniform_scale_is_that_scale() {
        let matrix = Matrix::scale_translate((2.0, 2.0), (5.0, 7.0));
        assert!((matrix.max_scale() - 2.0).abs() < 1e-6);
        assert_eq!(matrix.map_point((1.0, 1.0)), Point::new(7.0, 9.0));
    }
}
