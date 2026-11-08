//! Compiled vector icons, parsing and widget layout/painting/accessibility.
//!
//! Static geometry descriptions live in the lower icon model; this module owns
//! compiled Skia paths and widget state. Callers propagate IconParseError and
//! route widget operations through the usual UI-thread layout/event/draw flow.

use crate::{
    AccessibilityBuilder, FontContext,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    widgets::{Event, Measure, Update, Widget},
};
use accesskit::{Node, NodeId, Role};
use skia_safe::{
    Canvas, Color, Matrix, OpBuilder, Paint, Path, PathBuilder, PathOp, Point, RRect, Rect,
    paint::{Cap, Join, Style},
    path_utils,
};
use std::{error::Error, fmt};
use svgtypes::{PointsParser, SimplePathSegment, SimplifyingPathParser};

pub use crate::icon_model::{IconDefinition, IconElement, IconPaintStyle, IconViewBox};

#[derive(Clone)]
struct CompiledIconElement {
    path: Path,
    style: IconPaintStyle,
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

/// Which immutable geometry determines a glyph's apparent size.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum IconFit {
    /// Preserve authored view-box margins and their intentional alignment.
    #[default]
    ViewBox,
    /// Fit paths and stroke inside the assigned square, so compact actions can
    /// share an apparent size despite different source margins.
    Geometry,
}

#[derive(Clone)]
pub struct IconStyle {
    pub size: f32,
    pub color: Color,
    pub stroke_width: f32,
    pub absolute_stroke_width: bool,
    /// View-box margins are preserved by default. Geometry fitting centers the
    /// cached path bounds and reserves the stroke; empty geometry or a stroke
    /// too large for the assigned square is not painted in that mode.
    pub fit: IconFit,
}

impl Default for IconStyle {
    fn default() -> Self {
        Self {
            size: 24.0,
            color: Color::WHITE,
            stroke_width: 2.0,
            absolute_stroke_width: false,
            fit: IconFit::ViewBox,
        }
    }
}

pub struct Icon {
    icon: IconGeometry,
    style: IconStyle,
    rect: Rect,
    icon_rect: Rect,
    accessible_label: Option<String>,
    // The union of every element's filled outline, in source units, for
    // painting in a translucent color (see `Icon::translucent_outline`). It is
    // built on first use and kept until the stroke width or device scale changes, so
    // unchanged frames reuse it. The inner None records that the union could
    // not be resolved for that key, so the fallback does not retry each frame.
    translucent_outline: Option<(OutlineKey, Option<Path>)>,
}

/// What the cached translucent outline depends on besides the immutable
/// geometry: the stroke width in source units and the source-to-device scale
/// it is painted at (the icon's own scale times the display scale already on
/// the canvas), which decides how finely curves are flattened. Moving to a
/// display with another scale rebuilds the outline. Compared bit for bit.
#[derive(Clone, Copy, PartialEq, Eq)]
struct OutlineKey {
    stroke_width: u32,
    device_scale: u32,
}

struct IconTransform {
    bounds: Rect,
    origin: Point,
    scale: f32,
}

impl Icon {
    pub fn new(icon: IconGeometry) -> Self {
        Self {
            icon,
            style: IconStyle::default(),
            rect: Rect::new_empty(),
            icon_rect: Rect::new_empty(),
            accessible_label: None,
            translucent_outline: None,
        }
    }

    pub fn from_definition(definition: &IconDefinition) -> Result<Self, IconParseError> {
        Ok(Self::new(IconGeometry::from_definition(definition)?))
    }

    pub fn with_style(mut self, style: IconStyle) -> Self {
        self.style = style;
        self
    }

    /// Updating colors for a theme preview must not reparse the SVG paths.
    pub fn set_style(&mut self, style: IconStyle) {
        self.style = style;
    }

    pub fn set_color(&mut self, color: Color) {
        self.style.color = color;
    }

    pub fn with_accessible_label(mut self, label: impl Into<String>) -> Self {
        self.accessible_label = Some(label.into());
        self
    }

    /// The icon as one filled path, for painting in a translucent color.
    ///
    /// Painting each element with a translucent color adds their coverage
    /// where they overlap (an arrow's shaft and head, round caps at shared
    /// ends), so overlaps show brighter or darker than the rest. Strokes are
    /// converted to their filled outlines and every element is unioned into a
    /// single path, which covers each pixel exactly once. A layer composited
    /// with the color's alpha would achieve the same, but it clips to its
    /// bounds and allocates a fresh raster buffer on every frame.
    ///
    /// Returns None when Skia cannot resolve the union; the caller then paints
    /// the elements one by one, with visible overlaps but complete artwork.
    fn translucent_outline(&mut self, stroke_width: f32, device_scale: f32) -> Option<&Path> {
        let key = OutlineKey {
            stroke_width: stroke_width.to_bits(),
            device_scale: device_scale.to_bits(),
        };
        if self
            .translucent_outline
            .as_ref()
            .is_none_or(|(cached, _)| *cached != key)
        {
            let outline = union_outline(&self.icon.elements, stroke_width, device_scale);
            self.translucent_outline = Some((key, outline));
        }

        self.translucent_outline
            .as_ref()
            .and_then(|(_, outline)| outline.as_ref())
    }

    fn scaled_stroke_width(&self, scale: f32) -> f32 {
        if self.style.absolute_stroke_width && scale > 0.0 {
            self.style.stroke_width / scale
        } else {
            self.style.stroke_width
        }
    }

    fn transform(&self) -> Option<IconTransform> {
        let (bounds, scale) = match self.style.fit {
            IconFit::ViewBox => {
                let view_box = self.icon.view_box;
                let bounds = Rect::from_xywh(
                    view_box.min_x,
                    view_box.min_y,
                    view_box.width,
                    view_box.height,
                );
                let scale = (self.icon_rect.width() / view_box.width)
                    .min(self.icon_rect.height() / view_box.height)
                    .max(0.0);
                (bounds, scale)
            }
            IconFit::Geometry => {
                let bounds = self.icon.bounds;
                let extent = bounds.width().max(bounds.height());

                if extent <= 0.0 {
                    return None;
                }

                // Absolute strokes consume logical pixels after scaling;
                // relative strokes consume source units before scaling. Reserve
                // them on both sides so optical fitting cannot clip the glyph.
                let stroke = if self.icon.has_stroke {
                    self.style.stroke_width.max(0.0)
                } else {
                    0.0
                };
                let side = self.icon_rect.width().min(self.icon_rect.height());
                let scale = if self.style.absolute_stroke_width {
                    (side - stroke).max(0.0) / extent
                } else {
                    side / (extent + stroke)
                };
                (bounds, scale)
            }
        };

        (scale > 0.0).then(|| IconTransform {
            bounds,
            origin: Point::new(
                self.icon_rect.left
                    + ((self.icon_rect.width() - bounds.width() * scale) * 0.5).max(0.0),
                self.icon_rect.top
                    + ((self.icon_rect.height() - bounds.height() * scale) * 0.5).max(0.0),
            ),
            scale,
        })
    }
}

impl<Message> Widget<Message> for Icon {
    fn handle_event(&mut self, _event: Event<'_>) -> Update<Message> {
        Update::none()
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        let Some(label) = self.accessible_label.as_deref() else {
            return;
        };

        if !is_accessible_rect(self.icon_rect) {
            return;
        }

        let mut node = Node::new(Role::Image);
        node.set_label(label);
        node.set_bounds(rect_to_accesskit(self.icon_rect));
        nodes.push(builder.push_node(path, node, Vec::new()));
    }

    fn measure(&mut self, _fonts: &FontContext, available_width: f32) -> crate::GuiResult<Measure> {
        let size = self.style.size.min(available_width.max(0.0));
        Ok(Measure {
            width: size,
            height: size,
        })
    }

    fn layout(&mut self, _fonts: &FontContext, rect: Rect) -> crate::GuiResult<()> {
        self.rect = rect;
        let side = rect.width().min(rect.height()).max(0.0);

        self.icon_rect = Rect::from_xywh(
            rect.left + ((rect.width() - side) * 0.5).max(0.0),
            rect.top + ((rect.height() - side) * 0.5).max(0.0),
            side,
            side,
        );

        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        _fonts: &FontContext,
        _caret_visible: bool,
    ) -> crate::GuiResult<()> {
        if self.icon_rect.width() <= 0.0 || self.icon_rect.height() <= 0.0 {
            return Ok(());
        }

        let Some(transform) = self.transform() else {
            return Ok(());
        };
        let scale = transform.scale;

        let color = self.style.color;
        let stroke_width = self.scaled_stroke_width(scale);

        let mut fill_paint = Paint::default();
        fill_paint.set_anti_alias(true);
        fill_paint.set_style(Style::Fill);
        fill_paint.set_color(color);

        let save_count = canvas.save();
        canvas.translate(transform.origin);
        canvas.scale((scale, scale));
        canvas.translate((-transform.bounds.left, -transform.bounds.top));

        // Opaque icons paint their elements directly, exactly as before;
        // overlapping opaque coverage is invisible.
        // Curves are flattened for the final device pixels: the canvas may
        // already carry the display scale (Retina, scaled Windows and Linux
        // displays) on top of the icon's own scale. A perspective matrix has
        // no single scale, so it falls back to the icon's.
        let device_scale = canvas.local_to_device_as_3x3().max_scale();
        let device_scale = if device_scale > 0.0 {
            device_scale
        } else {
            scale
        };
        if color.a() < u8::MAX
            && let Some(outline) = self.translucent_outline(stroke_width, device_scale)
        {
            canvas.draw_path(outline, &fill_paint);
            canvas.restore_to_count(save_count);
            return Ok(());
        }

        let stroke_paint = icon_stroke_paint(color, stroke_width);
        for element in &self.icon.elements {
            let paint = match element.style {
                IconPaintStyle::Stroke => &stroke_paint,
                IconPaintStyle::Fill => &fill_paint,
            };

            canvas.draw_path(&element.path, paint);
        }

        canvas.restore_to_count(save_count);
        Ok(())
    }
}

/// The paint of an icon's stroked elements.
fn icon_stroke_paint(color: Color, stroke_width: f32) -> Paint {
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_style(Style::Stroke);
    paint.set_color(color);
    paint.set_stroke_width(stroke_width);
    paint.set_stroke_cap(Cap::Round);
    paint.set_stroke_join(Join::Round);
    paint
}

/// Every element as one filled path in source units: strokes become their
/// filled outlines (flattened for painting at `device_scale` device pixels per
/// source unit), then all elements are unioned. None when an outline or the
/// union cannot be resolved.
fn union_outline(
    elements: &[CompiledIconElement],
    stroke_width: f32,
    device_scale: f32,
) -> Option<Path> {
    let stroke_paint = icon_stroke_paint(Color::BLACK, stroke_width);
    let precision = Matrix::scale((device_scale, device_scale));
    let mut union = OpBuilder::default();
    for element in elements {
        match element.style {
            IconPaintStyle::Stroke => {
                let mut outline = PathBuilder::new();
                // A hairline (zero width) has no fillable outline.
                if !path_utils::fill_path_with_paint(
                    &element.path,
                    &stroke_paint,
                    &mut outline,
                    None,
                    precision,
                ) {
                    return None;
                }
                union.add(&outline.detach(), PathOp::Union);
            }
            IconPaintStyle::Fill => {
                union.add(&element.path, PathOp::Union);
            }
        }
    }

    union.resolve()
}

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
            path: Path::circle((*cx, *cy), *r, None),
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
        Ok(Path::rrect(
            RRect::new_rect_xy(rect, x_radius, y_radius),
            None,
        ))
    } else {
        Ok(Path::rect(rect, None))
    }
}

#[cfg(test)]
mod tests {
    //! Pure transform checks: source margins and stroke units never require a
    //! window, font manager or GPU. View-box rendering remains the default.
    //! One CPU raster check covers translucent painting.

    use crate::{
        FontContext,
        icons::{EXTERNAL_LINK_ICON, PLUS_ICON},
        widgets::{Icon, IconDefinition, IconElement, IconFit, IconStyle, Widget},
    };
    use skia_safe::{Color, FontMgr, Point, Rect, surfaces};

    const TALL: IconDefinition = IconDefinition::new(&[IconElement::path("M3 2H21V22H3Z")]);
    const HORIZONTAL: IconDefinition = IconDefinition::new(&[IconElement::path("M3 12H21")]);
    const FILLED: IconDefinition =
        IconDefinition::new(&[IconElement::filled_path("M3 3H21V21H3Z")]);
    // Logical-pixel tolerance only for f32 multiply/divide round trips, far below
    // a raster sample. It does not permit a visible fit or centering difference.
    const EPSILON: f32 = 0.00001;

    #[track_caller]
    fn painted_bounds(icon: &Icon) -> Rect {
        let transform = icon.transform().unwrap();
        let stroke = if icon.icon.has_stroke {
            icon.scaled_stroke_width(transform.scale) * transform.scale
        } else {
            0.0
        };
        Rect::from_xywh(
            transform.origin.x - stroke * 0.5,
            transform.origin.y - stroke * 0.5,
            transform.bounds.width() * transform.scale + stroke,
            transform.bounds.height() * transform.scale + stroke,
        )
    }

    #[test]
    fn geometry_fit_equalizes_apparent_size_and_reserves_absolute_or_relative_strokes() {
        for definition in [&TALL, &EXTERNAL_LINK_ICON, &HORIZONTAL, &FILLED] {
            for side in [16.0, 20.0, 24.0] {
                for absolute in [false, true] {
                    let mut icon =
                        Icon::from_definition(definition)
                            .unwrap()
                            .with_style(IconStyle {
                                fit: IconFit::Geometry,
                                absolute_stroke_width: absolute,
                                stroke_width: 2.5,
                                ..IconStyle::default()
                            });
                    icon.icon_rect = Rect::from_xywh(8.0, 8.0, side, side);
                    let painted = painted_bounds(&icon);
                    assert!((painted.width().max(painted.height()) - side).abs() < EPSILON);
                    assert!((painted.center_x() - icon.icon_rect.center_x()).abs() < EPSILON);
                    assert!((painted.center_y() - icon.icon_rect.center_y()).abs() < EPSILON);
                    assert!(painted.left >= icon.icon_rect.left - EPSILON);
                    assert!(painted.right <= icon.icon_rect.right + EPSILON);
                    assert!(painted.top >= icon.icon_rect.top - EPSILON);
                    assert!(painted.bottom <= icon.icon_rect.bottom + EPSILON);
                }
            }
        }
    }

    #[test]
    fn default_fit_preserves_view_box_margins_and_empty_geometry_is_harmless() {
        let mut icon = Icon::from_definition(&TALL).unwrap();
        icon.icon_rect = Rect::from_xywh(8.0, 8.0, 20.0, 20.0);
        let transform = icon.transform().unwrap();
        assert_eq!(transform.bounds, Rect::from_wh(24.0, 24.0));
        assert_eq!(transform.origin, Point::new(8.0, 8.0));
        assert_eq!(transform.scale, 20.0 / 24.0);

        let mut empty = Icon::from_definition(&IconDefinition::new(&[]))
            .unwrap()
            .with_style(IconStyle {
                fit: IconFit::Geometry,
                ..IconStyle::default()
            });
        empty.icon_rect = icon.icon_rect;
        assert!(empty.transform().is_none());

        icon.style.fit = IconFit::Geometry;
        icon.style.absolute_stroke_width = true;
        icon.style.stroke_width = 20.0;
        assert!(icon.transform().is_none());
    }

    #[test]
    fn translucent_icons_keep_one_opacity_where_their_strokes_overlap() {
        // The plus icon's two strokes cross at the center of its 24-unit view
        // box. Painted at unit scale, the crossing and a point on one arm away
        // from it must carry the same alpha.
        const ALPHA: u8 = 77;
        let mut surface = surfaces::raster_n32_premul((24, 24)).unwrap();
        surface.canvas().clear(Color::TRANSPARENT);
        let mut icon = Icon::from_definition(&PLUS_ICON)
            .unwrap()
            .with_style(IconStyle {
                color: Color::from_argb(ALPHA, 255, 255, 255),
                ..IconStyle::default()
            });
        icon.icon_rect = Rect::from_wh(24.0, 24.0);
        let fonts = FontContext::new(FontMgr::new());
        <Icon as Widget<()>>::draw(&mut icon, surface.canvas(), &fonts, false).unwrap();

        let pixels = surface.peek_pixels().unwrap();
        let crossing = pixels.get_color((12, 12)).a();
        let arm = pixels.get_color((12, 7)).a();
        assert!(crossing.abs_diff(ALPHA) <= 1, "{crossing}");
        assert!(arm.abs_diff(ALPHA) <= 1, "{arm}");
    }

    #[test]
    fn translucent_icons_paint_artwork_outside_their_view_box() {
        // Definitions may draw past their view box. A translucent icon must
        // not clip that artwork any more than an opaque one does.
        const WIDE: IconDefinition = IconDefinition::new(&[IconElement::path("M-10 12H34")]);
        const ALPHA: u8 = 77;
        let mut surface = surfaces::raster_n32_premul((48, 24)).unwrap();
        surface.canvas().clear(Color::TRANSPARENT);
        let mut icon = Icon::from_definition(&WIDE).unwrap().with_style(IconStyle {
            color: Color::from_argb(ALPHA, 255, 255, 255),
            ..IconStyle::default()
        });
        icon.icon_rect = Rect::from_xywh(12.0, 0.0, 24.0, 24.0);
        let fonts = FontContext::new(FontMgr::new());
        <Icon as Widget<()>>::draw(&mut icon, surface.canvas(), &fonts, false).unwrap();

        // The line starts 22 units left of the square's left edge at x = 12.
        let outside = surface.peek_pixels().unwrap().get_color((4, 12)).a();
        assert!(outside.abs_diff(ALPHA) <= 1, "{outside}");
    }

    #[test]
    fn the_translucent_outline_is_reused_until_its_stroke_or_scale_changes() {
        let mut icon = Icon::from_definition(&PLUS_ICON).unwrap();
        let first = icon.translucent_outline(2.0, 1.0).cloned().unwrap();
        let key = icon.translucent_outline.as_ref().map(|(key, _)| *key);
        assert!(icon.translucent_outline(2.0, 1.0).is_some());
        assert!(icon.translucent_outline.as_ref().map(|(key, _)| *key) == key);

        let thicker = icon.translucent_outline(4.0, 1.0).cloned().unwrap();
        assert!(thicker.bounds().width() > first.bounds().width());
    }

    #[test]
    fn the_translucent_outline_follows_the_display_scale_on_the_canvas() {
        // The same icon painted at unit scale, then on a 2x display canvas,
        // must flatten its outline for the final device pixels each time.
        let mut icon = Icon::from_definition(&PLUS_ICON)
            .unwrap()
            .with_style(IconStyle {
                color: Color::from_argb(77, 255, 255, 255),
                ..IconStyle::default()
            });
        icon.icon_rect = Rect::from_wh(24.0, 24.0);
        let fonts = FontContext::new(FontMgr::new());
        let mut surface = surfaces::raster_n32_premul((48, 48)).unwrap();

        <Icon as Widget<()>>::draw(&mut icon, surface.canvas(), &fonts, false).unwrap();
        let unit = icon
            .translucent_outline
            .as_ref()
            .map(|(key, _)| key.device_scale);
        assert_eq!(unit, Some(1.0f32.to_bits()));

        surface.canvas().scale((2.0, 2.0));
        <Icon as Widget<()>>::draw(&mut icon, surface.canvas(), &fonts, false).unwrap();
        let doubled = icon
            .translucent_outline
            .as_ref()
            .map(|(key, _)| key.device_scale);
        assert_eq!(doubled, Some(2.0f32.to_bits()));
    }
}
