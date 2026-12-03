//! The Direct2D canvas behind [`crate::graphics::Canvas`].
//!
//! # Clips and layers
//!
//! Skia lets callers save, clip and restore freely; Direct2D instead pushes
//! clips and layers on a native stack that must be popped in reverse order,
//! and completely, before a drawing session ends. The canvas therefore keeps
//! the transform, saves and clips as a logical stack and only reconciles the
//! native stack right before something is drawn: entries that were restored
//! away are popped, new ones are pushed with the transform they were created
//! under. A clip that nothing is drawn under never reaches Direct2D.
//!
//! Axis-aligned rectangle clips use Direct2D's cheap axis-aligned clip;
//! rounded and transformed clips use a layer with a geometric mask, and
//! `save_layer_alpha` a layer with opacity. A layer is popped (composited)
//! only when it is restored or the drawing session ends; ending a session
//! inside an open alpha layer, which only a mid-frame pixel read does,
//! composites the layer's content so far.
//!
//! # Drawing sessions
//!
//! Direct2D draws between `BeginDraw` and `EndDraw`. The canvas begins a
//! session lazily on the first draw; its owner ends it with
//! [`Canvas::end_draw`] before presenting or reading the target, and raster
//! canvases end it themselves to read pixels. The logical transform and clips
//! survive across sessions, as a raster surface's canvas state persists
//! between calls in Skia.

use crate::{
    diagnostics,
    graphics::{
        AlphaType, BlendMode, Color4f, Image, ImageInfo, LinearGradient, Matrix, Paint, PaintStyle,
        Path, Point, RRect, Rect, Sampling, Shader,
        backends::direct2d::{self, factories},
    },
};
use std::cell::RefCell;
use windows::{
    Win32::Graphics::{
        Direct2D::{
            CLSID_D2D1Flood,
            Common::{
                D2D_RECT_F, D2D1_ALPHA_MODE_IGNORE, D2D1_COMPOSITE_MODE_SOURCE_ATOP,
                D2D1_GRADIENT_STOP,
            },
            D2D1_ANTIALIAS_MODE, D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            D2D1_BUFFER_PRECISION_8BPC_UNORM, D2D1_COLOR_INTERPOLATION_MODE_STRAIGHT,
            D2D1_COLOR_SPACE_SRGB, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_FLOOD_PROP_COLOR,
            D2D1_INTERPOLATION_MODE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
            D2D1_INTERPOLATION_MODE_LINEAR, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
            D2D1_LAYER_OPTIONS1_INITIALIZE_FROM_BACKGROUND, D2D1_LAYER_OPTIONS1_NONE,
            D2D1_LAYER_PARAMETERS1, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
            D2D1_PROPERTY_TYPE_VECTOR4, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE,
            D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, ID2D1Brush,
            ID2D1DeviceContext, ID2D1Effect, ID2D1Geometry, ID2D1LinearGradientBrush,
            ID2D1SolidColorBrush,
        },
        Imaging::IWICBitmap,
    },
    core::{Interface, Result},
};
use windows_numerics::{Matrix3x2, Vector4};

/// How many distinct gradients a canvas keeps native brushes for. A frame
/// typically repaints the same few (timer and background gradients); more
/// than this evicts the oldest.
const GRADIENT_CACHE_SIZE: usize = 16;

/// Device pixels of slop Skia adds around local clip bounds for antialiasing.
const CLIP_BOUNDS_OUTSET: f32 = 1.0;

/// A drawing target with a transform and clip stack, borrowed for one frame.
///
/// Drawing calls take `&self`: the canvas is a native object with interior
/// state, borrowed (never owned) by the drawing code, and the transform and
/// clip are a stack that every caller restores with [`Canvas::save`] /
/// [`Canvas::restore_to_count`] before returning. Coordinates are logical
/// units mapped through the current transform.
pub struct Canvas {
    context: ID2D1DeviceContext,
    /// The WIC bitmap behind a raster canvas, for reading pixels back. GPU
    /// canvases have none and cannot be read.
    raster: Option<IWICBitmap>,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    transform: Matrix,
    saves: Vec<Save>,
    clips: Vec<Clip>,
    /// The clips currently pushed on the native stack: always a prefix of
    /// some earlier `clips`, identified by ID.
    pushed: Vec<(u64, NativePush)>,
    next_clip_id: u64,
    drawing: bool,
    /// Whether the target supports ClearType. Transparent groups suspend it.
    subpixel_text: bool,
    native_transform: Option<Matrix>,
    native_antialias: Option<bool>,
    solid: Option<ID2D1SolidColorBrush>,
    gradients: Vec<(LinearGradient, ID2D1LinearGradientBrush)>,
    flood: Option<ID2D1Effect>,
}

struct Save {
    transform: Matrix,
    clip_count: usize,
}

struct Clip {
    // Propagate isolation through nested masks. Both layer setup and glyph
    // rendering can then query the current background in constant time.
    isolated: bool,
    id: u64,
    kind: ClipKind,
    transform: Matrix,
    anti_alias: bool,
}

enum ClipKind {
    Rect(Rect),
    RRect(RRect),
    Layer { opacity: f32 },
}

#[derive(Clone, Copy)]
enum NativePush {
    AxisAligned,
    Layer,
}

/// The brush for one draw call.
enum Brush {
    Solid(ID2D1SolidColorBrush),
    Gradient(ID2D1LinearGradientBrush),
}

impl Brush {
    fn native(&self) -> ID2D1Brush {
        match self {
            Self::Solid(brush) => brush.clone().into(),
            Self::Gradient(brush) => brush.clone().into(),
        }
    }
}

/// Select the native glyph coverage and DirectWrite tuning together when
/// creating a canvas or retargeting the shared GPU canvas to another window.
fn configure_text_antialiasing(context: &ID2D1DeviceContext, subpixel: bool) {
    let fonts = factories();
    let (params, mode) = if subpixel {
        (
            &fonts.cleartype_rendering,
            D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE,
        )
    } else {
        (&fonts.text_rendering, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE)
    };
    // SAFETY: The context is live; this only sets drawing state.
    unsafe {
        context.SetTextRenderingParams(params);
        context.SetTextAntialiasMode(mode);
    }
}

impl Canvas {
    /// Whether the current drawing target sends its work to the GPU. This can
    /// change when a presenter switches to software after losing its device.
    pub fn is_gpu_backed(&self) -> bool {
        self.raster.is_none()
    }

    /// A canvas over a device context; `raster` is the WIC bitmap behind a
    /// raster target, which makes the canvas readable. The context's units
    /// must be device pixels (96 DPI). Subpixel text requires an opaque target.
    pub(crate) fn new(
        context: ID2D1DeviceContext,
        raster: Option<IWICBitmap>,
        subpixel_text: bool,
    ) -> Self {
        configure_text_antialiasing(&context, subpixel_text);
        Self {
            context,
            raster,
            state: RefCell::new(State {
                subpixel_text,
                ..State::default()
            }),
        }
    }

    pub(crate) fn context(&self) -> &ID2D1DeviceContext {
        &self.context
    }

    pub(crate) fn raster_bitmap(&self) -> Option<&IWICBitmap> {
        self.raster.as_ref()
    }

    /// Apply the current transform and clips before a native pixel-copy draw.
    pub(crate) fn prepare_copy(&self) {
        self.prepare(&mut self.state.borrow_mut(), false);
    }

    /// Antialias text with ClearType or grayscale. ClearType needs an opaque
    /// target whose alpha Direct2D may ignore; only presenters of opaque
    /// windows enable it. Standalone premultiplied surfaces use grayscale.
    pub(crate) fn set_subpixel_text(&self, subpixel: bool) {
        let mut state = self.state.borrow_mut();
        if state.subpixel_text == subpixel {
            return;
        }

        state.subpixel_text = subpixel;
        configure_text_antialiasing(&self.context, subpixel);
    }

    /// The local point whose device position is `point`'s, rounded to whole
    /// device pixels; `point` itself under a rotating or skewing transform.
    ///
    /// Glyph runs start here. Skia places horizontal text on whole device
    /// rows, so hinted stems stay crisp; Direct2D would render a fractional
    /// baseline (a fractional widget offset, or a 125% display scale) smeared
    /// across two rows. The run's start is snapped horizontally too, so every
    /// run's first glyph starts on the same subpixel phase; glyphs after it
    /// keep their fractional advances.
    pub(crate) fn snap_to_device_pixels(&self, point: Point) -> Point {
        let transform = self.state.borrow().transform;
        if !is_axis_aligned(&transform) || transform.scale_x == 0.0 || transform.scale_y == 0.0 {
            return point;
        }

        let device = transform.map_point(point);
        Point::new(
            point.x + (device.x.round() - device.x) / transform.scale_x,
            point.y + (device.y.round() - device.y) / transform.scale_y,
        )
    }

    /// The text antialiasing currently selected for glyph runs.
    pub(crate) fn text_antialias_mode(&self) -> D2D1_TEXT_ANTIALIAS_MODE {
        let state = self.state.borrow();
        if state.subpixel_text && !state.clips.last().is_some_and(|clip| clip.isolated) {
            D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE
        } else {
            D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE
        }
    }

    /// Return to the initial state (identity transform, no clips or saves)
    /// for the next frame. Native brushes stay cached.
    pub(crate) fn reset(&self) {
        let mut state = self.state.borrow_mut();
        debug_assert!(!state.drawing, "end the drawing session before a reset");
        state.transform = Matrix::new_identity();
        state.saves.clear();
        state.clips.clear();
    }

    /// End the drawing session, popping every native clip and layer, so the
    /// target can be presented or read. Drawing again begins a new session
    /// that restores the clips. Errors are Direct2D's, for example a lost
    /// device that requires recreating the target.
    pub(crate) fn end_draw(&self) -> Result<()> {
        let mut state = self.state.borrow_mut();
        if !state.drawing {
            return Ok(());
        }

        self.pop_native_to(&mut state, 0);
        state.drawing = false;
        state.native_transform = None;
        state.native_antialias = None;
        // SAFETY: A session is open (BeginDraw was called) and every push was
        // popped above, as EndDraw requires.
        unsafe { self.context.EndDraw(None, None) }
    }

    /// Begin a session if needed and make the native clips, transform and
    /// antialiasing match the logical state. Every draw starts here.
    fn prepare(&self, state: &mut State, anti_alias: bool) {
        if !state.drawing {
            // SAFETY: No session is open on this context.
            unsafe { self.context.BeginDraw() };
            state.drawing = true;
        }

        let common = state
            .pushed
            .iter()
            .zip(&state.clips)
            .take_while(|((id, _), clip)| *id == clip.id)
            .count();
        self.pop_native_to(state, common);

        for index in common..state.clips.len() {
            let clip = &state.clips[index];
            let (id, transform, anti_alias) = (clip.id, clip.transform, clip.anti_alias);
            let copy_background = state.subpixel_text && !clip.isolated;
            let push = match &clip.kind {
                ClipKind::Rect(rect) if is_axis_aligned(&transform) => {
                    // Push in device space with Skia's edge snapping applied.
                    let device = snap_clip(map_rect(&transform, rect), anti_alias);
                    let rect = direct2d::rect(&device);
                    self.set_transform(state, Matrix::new_identity());
                    // SAFETY: A session is open; the clip is popped by
                    // `pop_native_to` before the session ends.
                    unsafe {
                        self.context
                            .PushAxisAlignedClip(&rect, antialias_mode(anti_alias))
                    };
                    NativePush::AxisAligned
                }
                ClipKind::Rect(rect) => {
                    let mask = Path::rect(rect).native().cloned();
                    self.push_layer(state, transform, mask, anti_alias, 1.0, copy_background);
                    NativePush::Layer
                }
                ClipKind::RRect(rrect) => {
                    let mask = rrect_geometry(rrect);
                    self.push_layer(state, transform, mask, anti_alias, 1.0, copy_background);
                    NativePush::Layer
                }
                ClipKind::Layer { opacity } => {
                    let opacity = *opacity;
                    self.push_layer(state, transform, None, true, opacity, false);
                    NativePush::Layer
                }
            };
            state.pushed.push((id, push));
        }

        let transform = state.transform;
        self.set_transform(state, transform);
        if state.native_antialias != Some(anti_alias) {
            // SAFETY: The context is live; this only sets drawing state.
            unsafe { self.context.SetAntialiasMode(antialias_mode(anti_alias)) };
            state.native_antialias = Some(anti_alias);
        }
    }

    fn push_layer(
        &self,
        state: &mut State,
        transform: Matrix,
        mask: Option<ID2D1Geometry>,
        anti_alias: bool,
        opacity: f32,
        copy_background: bool,
    ) {
        // The mask is in the coordinates the clip was made in: Direct2D maps
        // it through the world transform current at the push.
        self.set_transform(state, transform);
        let parameters = D2D1_LAYER_PARAMETERS1 {
            contentBounds: INFINITE_RECT,
            geometricMask: std::mem::ManuallyDrop::new(mask),
            maskAntialiasMode: antialias_mode(anti_alias),
            maskTransform: Matrix3x2::identity(),
            opacity,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            // A mask over an opaque target can copy its backdrop for ClearType.
            // Explicit groups must start transparent: destination-dependent
            // blends, such as background-image brightness, may only affect
            // pixels drawn into the group.
            layerOptions: if copy_background {
                D2D1_LAYER_OPTIONS1_INITIALIZE_FROM_BACKGROUND
            } else {
                D2D1_LAYER_OPTIONS1_NONE
            },
        };
        // SAFETY: A session is open and the parameters outlive the call; a
        // null layer lets Direct2D manage the layer's storage (Windows 8+).
        unsafe { self.context.PushLayer(&parameters, None) };
        // Release the mask reference the parameters hold.
        drop(std::mem::ManuallyDrop::into_inner(parameters.geometricMask));
    }

    fn pop_native_to(&self, state: &mut State, len: usize) {
        while state.pushed.len() > len {
            let (_, push) = state.pushed.pop().expect("the loop checks the length");
            // SAFETY: The popped entry is the innermost native push.
            unsafe {
                match push {
                    NativePush::AxisAligned => self.context.PopAxisAlignedClip(),
                    NativePush::Layer => self.context.PopLayer(),
                }
            }
        }
    }

    fn set_transform(&self, state: &mut State, transform: Matrix) {
        if state.native_transform != Some(transform) {
            // SAFETY: The context is live; this only sets drawing state.
            unsafe { self.context.SetTransform(&direct2d::matrix(&transform)) };
            state.native_transform = Some(transform);
        }
    }

    fn solid_brush(&self, state: &mut State, color: Color4f) -> Option<ID2D1SolidColorBrush> {
        let color = direct2d::color(color);
        if let Some(brush) = &state.solid {
            // SAFETY: The brush belongs to this context's device.
            unsafe { brush.SetColor(&color) };
            return Some(brush.clone());
        }

        // SAFETY: The context is live; the brush is a resource of its device.
        let brush = direct2d::reported(
            unsafe { self.context.CreateSolidColorBrush(&color, None) },
            "create a solid brush",
        )?;
        state.solid = Some(brush.clone());
        Some(brush)
    }

    fn gradient_brush(
        &self,
        state: &mut State,
        gradient: &LinearGradient,
    ) -> Option<ID2D1LinearGradientBrush> {
        if let Some((_, brush)) = state
            .gradients
            .iter()
            .find(|(cached, _)| cached == gradient)
        {
            return Some(brush.clone());
        }

        let stops: Vec<_> = gradient
            .stops()
            .iter()
            .map(|stop| D2D1_GRADIENT_STOP {
                position: stop.position,
                color: direct2d::color(stop.color),
            })
            .collect();
        // Skia interpolates unpremultiplied sRGB values by default.
        // SAFETY: The stops outlive the call, which copies them.
        let collection = direct2d::reported(
            unsafe {
                self.context.CreateGradientStopCollection(
                    &stops,
                    D2D1_COLOR_SPACE_SRGB,
                    D2D1_COLOR_SPACE_SRGB,
                    D2D1_BUFFER_PRECISION_8BPC_UNORM,
                    D2D1_EXTEND_MODE_CLAMP,
                    D2D1_COLOR_INTERPOLATION_MODE_STRAIGHT,
                )
            },
            "create gradient stops",
        )?;
        // SAFETY: The collection belongs to this context's device.
        let brush = direct2d::reported(
            unsafe {
                self.context.CreateLinearGradientBrush(
                    &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                        startPoint: direct2d::vector(gradient.start()),
                        endPoint: direct2d::vector(gradient.end()),
                    },
                    None,
                    &collection,
                )
            },
            "create a gradient brush",
        )?;

        if state.gradients.len() == GRADIENT_CACHE_SIZE {
            state.gradients.remove(0);
        }
        state.gradients.push((*gradient, brush.clone()));
        Some(brush)
    }

    /// The brush for `paint`, after preparing the native state. `None` when
    /// the device refuses to create one, which only happens once the device
    /// is lost; the session's `EndDraw` then reports the loss.
    fn begin(&self, paint: &Paint) -> Option<Brush> {
        let mut state = self.state.borrow_mut();
        self.prepare(&mut state, paint.is_anti_alias());
        self.paint_brush(&mut state, paint)
    }

    pub(crate) fn begin_text(&self, paint: &Paint) -> Option<ID2D1Brush> {
        self.begin(paint).map(|brush| brush.native())
    }

    fn paint_brush(&self, state: &mut State, paint: &Paint) -> Option<Brush> {
        let alpha = paint.color4f().a;
        if let Some(Shader::LinearGradient(gradient)) = paint.shader() {
            // A gradient uses the paint's alpha, not its color.
            if let Some(brush) = self.gradient_brush(state, gradient) {
                // SAFETY: The brush belongs to this context's device.
                unsafe { brush.SetOpacity(alpha) };
                return Some(Brush::Gradient(brush));
            }
        }

        self.solid_brush(state, paint.color4f()).map(Brush::Solid)
    }

    /// Fill and/or stroke a shape according to the paint's style.
    fn draw_shape(
        &self,
        paint: &Paint,
        fill: impl FnOnce(&ID2D1Brush),
        stroke: impl FnOnce(&ID2D1Brush, f32, &windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle1),
    ) {
        let Some(brush) = self.begin(paint) else {
            return;
        };

        let brush = brush.native();
        if paint.style() != PaintStyle::Stroke {
            fill(&brush);
        }

        if paint.style() != PaintStyle::Fill {
            // Skia draws zero-width strokes as one-pixel hairlines.
            let hairline = paint.stroke_width() == 0.0;
            let style = factories().stroke_style(paint.stroke_cap(), paint.stroke_join(), hairline);
            let width = if hairline { 1.0 } else { paint.stroke_width() };
            stroke(&brush, width, style);
        }
    }

    /// Replace every pixel inside the clip with `color`, ignoring blending.
    pub fn clear(&self, color: impl Into<Color4f>) {
        let color = direct2d::color(color.into());
        let mut state = self.state.borrow_mut();
        self.prepare(&mut state, false);
        // SAFETY: A session is open; Clear honors the clips pushed above.
        unsafe { self.context.Clear(Some(&color)) };
    }

    pub fn draw_rect(&self, rect: impl AsRef<Rect>, paint: &Paint) {
        let rect = rect.as_ref();
        if paint.blend_mode() == BlendMode::Modulate {
            self.modulate_rect(rect, paint);
            return;
        }

        // Skia strokes a rectangle collapsed to a point as nothing, while
        // Direct2D would draw a square of the stroke width around it.
        let point = rect.width() == 0.0 && rect.height() == 0.0;
        if point && paint.style() == PaintStyle::Stroke {
            return;
        }

        let native = direct2d::rect(rect);
        self.draw_shape(
            paint,
            // SAFETY (both): a session is open and the brush and stroke style
            // belong to this context's device and factory.
            |brush| unsafe { self.context.FillRectangle(&native, brush) },
            |brush, width, style| unsafe {
                self.context.DrawRectangle(&native, brush, width, style)
            },
        );
    }

    /// A rectangle with the same elliptical radii at every corner.
    pub fn draw_round_rect(&self, rect: impl AsRef<Rect>, rx: f32, ry: f32, paint: &Paint) {
        self.draw_rrect(RRect::new_rect_xy(rect, rx, ry), paint);
    }

    pub fn draw_rrect(&self, rrect: impl AsRef<RRect>, paint: &Paint) {
        let rrect = rrect.as_ref();
        let [first, ..] = *rrect.radii();
        if rrect.radii().iter().all(|radius| *radius == first) {
            let native = D2D1_ROUNDED_RECT {
                rect: direct2d::rect(rrect.rect()),
                radiusX: first.x,
                radiusY: first.y,
            };
            self.draw_shape(
                paint,
                // SAFETY (both): as in `draw_rect`.
                |brush| unsafe { self.context.FillRoundedRectangle(&native, brush) },
                |brush, width, style| unsafe {
                    self.context
                        .DrawRoundedRectangle(&native, brush, width, style)
                },
            );
        } else {
            self.draw_path(&Path::rrect(rrect), paint);
        }
    }

    /// The ellipse inscribed in `rect`.
    pub fn draw_oval(&self, rect: impl AsRef<Rect>, paint: &Paint) {
        let rect = rect.as_ref();
        self.draw_ellipse(
            rect.center(),
            rect.width() / 2.0,
            rect.height() / 2.0,
            paint,
        );
    }

    pub fn draw_circle(&self, center: impl Into<Point>, radius: f32, paint: &Paint) {
        self.draw_ellipse(center.into(), radius, radius, paint);
    }

    fn draw_ellipse(&self, center: Point, rx: f32, ry: f32, paint: &Paint) {
        let native = D2D1_ELLIPSE {
            point: direct2d::vector(center),
            radiusX: rx,
            radiusY: ry,
        };
        self.draw_shape(
            paint,
            // SAFETY (both): as in `draw_rect`.
            |brush| unsafe { self.context.FillEllipse(&native, brush) },
            |brush, width, style| unsafe { self.context.DrawEllipse(&native, brush, width, style) },
        );
    }

    /// A line segment; the paint's fill style is ignored, lines are stroked.
    pub fn draw_line(&self, p1: impl Into<Point>, p2: impl Into<Point>, paint: &Paint) {
        let (p1, p2) = (direct2d::vector(p1.into()), direct2d::vector(p2.into()));
        let mut stroke = *paint;
        stroke.set_style(PaintStyle::Stroke);
        self.draw_shape(
            &stroke,
            |_| {},
            // SAFETY: as in `draw_rect`.
            |brush, width, style| unsafe { self.context.DrawLine(p1, p2, brush, width, style) },
        );
    }

    pub fn draw_path(&self, path: &Path, paint: &Paint) {
        let Some(geometry) = path.native() else {
            return;
        };

        self.draw_shape(
            paint,
            // SAFETY (both): as in `draw_rect`; the geometry comes from the
            // shared factory, like this context.
            |brush| unsafe { self.context.FillGeometry(geometry, brush, None) },
            |brush, width, style| unsafe {
                self.context.DrawGeometry(geometry, brush, width, style)
            },
        );
    }

    /// Fill the whole clip with the paint.
    pub fn draw_paint(&self, paint: &Paint) {
        let Some(local) = self.local_target_bounds() else {
            return;
        };

        let mut fill = *paint;
        fill.set_style(PaintStyle::Fill);
        self.draw_rect(local, &fill);
    }

    /// The target's full area in local coordinates, or `None` when the
    /// transform cannot be inverted.
    fn local_target_bounds(&self) -> Option<Rect> {
        let transform = self.state.borrow().transform;
        let inverse = invert(&transform)?;
        Some(map_rect(&inverse, &self.device_bounds()))
    }

    /// Full device-pixel extent of the target, independent of the current clip.
    pub fn device_bounds(&self) -> Rect {
        // SAFETY: The context is live and has a target.
        let size = unsafe { self.context.GetPixelSize() };
        Rect::from_wh(size.width as f32, size.height as f32)
    }

    /// Multiply the destination inside `rect` by an opaque gray paint color,
    /// keeping its alpha, as Skia's Modulate blend does.
    ///
    /// Direct2D's primitive blending has no multiply mode. Compositing black
    /// with alpha `1 - gray` in source-atop mode gives exactly
    /// `dst.rgb * gray` and leaves `dst.a` unchanged, which is Modulate for a
    /// gray, opaque source. The only caller (layout background brightness)
    /// uses such colors; others are approximated by their average channel.
    fn modulate_rect(&self, rect: &Rect, paint: &Paint) {
        let color = paint.color4f();
        let gray = (color.r + color.g + color.b) / 3.0;
        let mut state = self.state.borrow_mut();
        self.prepare(&mut state, paint.is_anti_alias());

        let flood = match &state.flood {
            Some(flood) => flood.clone(),
            None => {
                // SAFETY: The context is live; the effect belongs to it.
                let Some(flood) = direct2d::reported(
                    unsafe { self.context.CreateEffect(&CLSID_D2D1Flood) },
                    "create a flood effect",
                ) else {
                    return;
                };
                state.flood = Some(flood.clone());
                flood
            }
        };

        let black = Vector4 {
            X: 0.0,
            Y: 0.0,
            Z: 0.0,
            W: (1.0 - gray).clamp(0.0, 1.0),
        };
        // SAFETY: The value is a Vector4, the flood color property's type,
        // and lives for the call.
        let set = unsafe {
            flood.SetValue(
                D2D1_FLOOD_PROP_COLOR.0 as u32,
                D2D1_PROPERTY_TYPE_VECTOR4,
                std::slice::from_raw_parts(
                    (&black as *const Vector4).cast::<u8>(),
                    size_of::<Vector4>(),
                ),
            )
        };
        // SAFETY: The effect is live.
        let Some(output) = direct2d::reported(unsafe { flood.GetOutput() }, "read a flood image")
        else {
            return;
        };

        if direct2d::reported(set, "set a flood color").is_none() {
            return;
        }

        let area = direct2d::rect(rect);
        // SAFETY: A session is open; the flood image belongs to this context
        // and is clipped to `area`.
        unsafe {
            self.context.DrawImage(
                &output,
                None,
                Some(&area),
                D2D1_INTERPOLATION_MODE_LINEAR,
                D2D1_COMPOSITE_MODE_SOURCE_ATOP,
            );
        }
    }

    /// Draw `src` (the whole image without one) scaled into `dst`. Only the
    /// paint's alpha and blend mode apply.
    pub fn draw_image_rect(
        &self,
        image: &Image,
        src: Option<&Rect>,
        dst: impl AsRef<Rect>,
        sampling: Sampling,
        paint: &Paint,
    ) {
        let mut state = self.state.borrow_mut();
        self.prepare(&mut state, paint.is_anti_alias());
        let Some(bitmap) = image.bitmap(&self.context) else {
            return;
        };

        let source = src
            .copied()
            .unwrap_or_else(|| Rect::from_wh(image.width() as f32, image.height() as f32));
        let mode = interpolation(sampling, &state.transform, source, *dst.as_ref());
        let dst = direct2d::rect(dst.as_ref());
        let src = src.map(direct2d::rect);
        // SAFETY: A session is open and the bitmap belongs to this context's
        // device (`Image::bitmap` checks).
        unsafe {
            self.context.DrawBitmap(
                &bitmap,
                Some(&dst),
                paint.color4f().a,
                mode,
                src.as_ref().map(|src| src as *const D2D_RECT_F),
                None,
            );
        }
    }

    /// Push the transform and clip; returns the depth before the push, for
    /// [`Canvas::restore_to_count`].
    pub fn save(&self) -> usize {
        let mut state = self.state.borrow_mut();
        let count = state.saves.len() + 1;
        let save = Save {
            transform: state.transform,
            clip_count: state.clips.len(),
        };
        state.saves.push(save);
        count
    }

    /// Push the transform and clip and draw into an offscreen layer that is
    /// composited with `alpha` (0–255) when restored. `bounds` limits the
    /// layer's size as a hint; drawing outside it may be dropped.
    pub fn save_layer_alpha(&self, bounds: impl Into<Option<Rect>>, alpha: u8) -> usize {
        let count = self.save();
        // Direct2D sizes a layer from the clip it is pushed under, so the
        // bounds hint is not needed.
        let _ = bounds.into();
        self.push_clip(
            ClipKind::Layer {
                opacity: f32::from(alpha) / f32::from(u8::MAX),
            },
            true,
        );
        count
    }

    /// The number of saved states, including the initial one.
    pub fn save_count(&self) -> usize {
        self.state.borrow().saves.len() + 1
    }

    pub fn restore(&self) {
        let mut state = self.state.borrow_mut();
        if let Some(save) = state.saves.pop() {
            state.transform = save.transform;
            state.clips.truncate(save.clip_count);
        }
    }

    /// Pop saved states until `count` remain.
    pub fn restore_to_count(&self, count: usize) {
        while self.save_count() > count.max(1) {
            self.restore();
        }
    }

    fn push_clip(&self, kind: ClipKind, anti_alias: bool) {
        let mut state = self.state.borrow_mut();
        let id = state.next_clip_id;
        state.next_clip_id += 1;
        let transform = state.transform;
        let isolated = matches!(kind, ClipKind::Layer { .. })
            || state.clips.last().is_some_and(|clip| clip.isolated);
        state.clips.push(Clip {
            isolated,
            id,
            kind,
            transform,
            anti_alias,
        });
    }

    /// Intersect the clip with `rect` in local coordinates.
    pub fn clip_rect(&self, rect: impl AsRef<Rect>, anti_alias: bool) {
        self.push_clip(ClipKind::Rect(*rect.as_ref()), anti_alias);
    }

    /// Intersect the clip with a rounded rectangle in local coordinates.
    pub fn clip_rrect(&self, rrect: impl AsRef<RRect>, anti_alias: bool) {
        self.push_clip(ClipKind::RRect(*rrect.as_ref()), anti_alias);
    }

    pub fn translate(&self, delta: impl Into<Point>) {
        let delta = delta.into();
        self.concat(&Matrix::translate((delta.x, delta.y)));
    }

    pub fn scale(&self, (sx, sy): (f32, f32)) {
        self.concat(&Matrix::scale((sx, sy)));
    }

    /// Prepend `matrix` to the transform, so it applies to local coordinates first.
    pub fn concat(&self, matrix: &Matrix) {
        let mut state = self.state.borrow_mut();
        state.transform = multiply(&state.transform, matrix);
    }

    /// The current mapping from local units to device pixels.
    pub fn local_to_device(&self) -> Matrix {
        self.state.borrow().transform
    }

    /// Return the transform to the identity.
    pub fn reset_matrix(&self) {
        self.state.borrow_mut().transform = Matrix::new_identity();
    }

    /// The clip's bounds in local coordinates, or `None` when it is empty.
    pub fn local_clip_bounds(&self) -> Option<Rect> {
        let state = self.state.borrow();
        let mut device = self.device_bounds();
        for clip in &state.clips {
            let local = match &clip.kind {
                ClipKind::Rect(rect) => *rect,
                ClipKind::RRect(rrect) => *rrect.rect(),
                ClipKind::Layer { .. } => continue,
            };
            if !device.intersect(map_rect(&clip.transform, &local)) {
                return None;
            }
        }

        // Like Skia, pad by a pixel for antialiased edges before mapping back.
        let device = device.with_outset((CLIP_BOUNDS_OUTSET, CLIP_BOUNDS_OUTSET));
        let inverse = invert(&state.transform)?;
        Some(map_rect(&inverse, &device))
    }

    /// How many device pixels one local unit spans at most under the current
    /// transform, or `None` when the transform has perspective or collapses
    /// an axis.
    pub fn device_scale(&self) -> Option<f32> {
        let scale = self.state.borrow().transform.max_scale();
        (scale > 0.0).then_some(scale)
    }

    /// Copy pixels starting at `origin` into `pixels` in the format `info`
    /// describes. Returns false when the canvas has no readable pixels or the
    /// arguments do not fit. GPU canvases copy their target through a staging
    /// bitmap, which stalls the GPU; only tests read them.
    pub fn read_pixels(
        &self,
        info: &ImageInfo,
        pixels: &mut [u8],
        row_bytes: usize,
        origin: (i32, i32),
    ) -> bool {
        // Finish pending drawing; the next draw resumes with the same clips.
        // The session is closed even when this fails, so nothing later would
        // see the error.
        if direct2d::reported(self.end_draw(), "finish drawing before a readback").is_none() {
            return false;
        }

        // The fourth byte in a BGRX target is padding. For any requested
        // representation the RGB values are already straight and alpha is 255.
        // SAFETY: The live context reports the format of its current target.
        let info = if unsafe { self.context.GetPixelFormat() }.alphaMode == D2D1_ALPHA_MODE_IGNORE {
            &ImageInfo::new(info.dimensions(), info.color_type(), AlphaType::Opaque)
        } else {
            info
        };

        match &self.raster {
            Some(raster) => {
                super::surface::read_wic_pixels(raster, info, pixels, row_bytes, origin)
            }
            None => {
                super::surface::read_target_pixels(&self.context, info, pixels, row_bytes, origin)
            }
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // A canvas dropped mid-session (an owner that never presented) must
        // still pop its native clips and end the session.
        if let Err(error) = self.end_draw() {
            diagnostics::report(format_args!(
                "[rendering] Cannot end a Direct2D session: {error}"
            ));
        }
    }
}

/// The geometry of a rounded rectangle, using Direct2D's cheaper rounded
/// rectangle shape when all corners match.
fn rrect_geometry(rrect: &RRect) -> Option<ID2D1Geometry> {
    let [first, ..] = *rrect.radii();
    if rrect.radii().iter().all(|radius| *radius == first) {
        let native = D2D1_ROUNDED_RECT {
            rect: direct2d::rect(rrect.rect()),
            radiusX: first.x,
            radiusY: first.y,
        };
        // SAFETY: Creating a geometry from a plain value has no preconditions.
        let geometry = direct2d::reported(
            unsafe { factories().d2d.CreateRoundedRectangleGeometry(&native) },
            "create a rounded rectangle",
        )?;
        return Some(
            geometry
                .cast()
                .expect("every rounded rectangle geometry is a geometry"),
        );
    }

    Path::rrect(rrect).native().cloned()
}

const INFINITE_RECT: D2D_RECT_F = D2D_RECT_F {
    left: -f32::MAX,
    top: -f32::MAX,
    right: f32::MAX,
    bottom: f32::MAX,
};

fn antialias_mode(anti_alias: bool) -> D2D1_ANTIALIAS_MODE {
    if anti_alias {
        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE
    } else {
        D2D1_ANTIALIAS_MODE_ALIASED
    }
}

/// How Direct2D samples an image drawn from `src` (in image pixels) into
/// `dst` under `transform`, matching Skia's result for `sampling`.
fn interpolation(
    sampling: Sampling,
    transform: &Matrix,
    src: Rect,
    dst: Rect,
) -> D2D1_INTERPOLATION_MODE {
    match sampling {
        Sampling::Nearest => D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
        Sampling::Linear => D2D1_INTERPOLATION_MODE_LINEAR,
        // High-quality cubic prefilters reductions, the role Skia's mip
        // levels play. Skia builds those levels on demand for images without
        // precomputed ones, so every reduction gets it, not only mipmapped
        // images. Skia uses no mip level when it enlarges, only bilinear
        // filtering; the cubic would draw enlarged edges differently, with
        // slight ringing.
        Sampling::LinearMipmapLinear if reduces(transform, src, dst) => {
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC
        }
        Sampling::LinearMipmapLinear => D2D1_INTERPOLATION_MODE_LINEAR,
    }
}

/// Whether drawing `src` (in image pixels) into `dst` under `transform`
/// shrinks the image along either axis, which is when Skia samples a smaller
/// mip level.
///
/// Skia decides from the inverse of the mapping from image pixels to device
/// pixels: a device pixel that covers more than one image pixel along either
/// of its axes needs a reduced level. Measuring the forward mapping's axes
/// instead misses reductions under shear: `x' = x + 4y` keeps both forward
/// axes at least one pixel long, yet a device pixel spans about four image
/// rows.
fn reduces(transform: &Matrix, src: Rect, dst: Rect) -> bool {
    // The linear part of image pixels to device pixels: the destination's
    // scale of the source, then the canvas transform. Translation does not
    // change sizes.
    let scale_x = dst.width() / src.width();
    let scale_y = dst.height() / src.height();
    let a = transform.scale_x * scale_x;
    let b = transform.skew_x * scale_y;
    let c = transform.skew_y * scale_x;
    let d = transform.scale_y * scale_y;
    let determinant = a * d - b * c;

    // Empty or degenerate draws show nothing; treat them as enlarging.
    if determinant == 0.0 || !determinant.is_finite() {
        return false;
    }

    // The inverse's columns: image pixels per device pixel along each device
    // axis.
    let per_device_x = d.hypot(c) / determinant.abs();
    let per_device_y = b.hypot(a) / determinant.abs();
    per_device_x > 1.0 || per_device_y > 1.0
}

/// Subdivisions per device pixel at which Skia resolves antialiased clip
/// edges: its supersampling rasterizer rounds them to quarter pixels.
const AA_CLIP_SUBDIVISIONS: f32 = 4.0;

/// Round a device-space rectangle clip's edges as Skia's raster clip does:
/// aliased clips to whole pixels (halves round up, so an edge through pixel
/// centers keeps the pixel), antialiased clips to quarter pixels. Direct2D
/// would otherwise keep fractional edges, clipping slivers Skia keeps or drops.
fn snap_clip(rect: Rect, anti_alias: bool) -> Rect {
    let steps = if anti_alias {
        AA_CLIP_SUBDIVISIONS
    } else {
        1.0
    };
    let snap = |value: f32| (value * steps + 0.5).floor() / steps;
    Rect::new(
        snap(rect.left),
        snap(rect.top),
        snap(rect.right),
        snap(rect.bottom),
    )
}

fn is_axis_aligned(matrix: &Matrix) -> bool {
    matrix.skew_x == 0.0 && matrix.skew_y == 0.0
}

/// `a ∘ b`: apply `b` first, then `a`.
fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    Matrix {
        scale_x: a.scale_x * b.scale_x + a.skew_x * b.skew_y,
        skew_x: a.scale_x * b.skew_x + a.skew_x * b.scale_y,
        translate_x: a.scale_x * b.translate_x + a.skew_x * b.translate_y + a.translate_x,
        skew_y: a.skew_y * b.scale_x + a.scale_y * b.skew_y,
        scale_y: a.skew_y * b.skew_x + a.scale_y * b.scale_y,
        translate_y: a.skew_y * b.translate_x + a.scale_y * b.translate_y + a.translate_y,
    }
}

fn invert(matrix: &Matrix) -> Option<Matrix> {
    let determinant = matrix.scale_x * matrix.scale_y - matrix.skew_x * matrix.skew_y;
    if determinant == 0.0 || !determinant.is_finite() {
        return None;
    }

    let scale_x = matrix.scale_y / determinant;
    let skew_x = -matrix.skew_x / determinant;
    let skew_y = -matrix.skew_y / determinant;
    let scale_y = matrix.scale_x / determinant;
    Some(Matrix {
        scale_x,
        skew_x,
        translate_x: -(scale_x * matrix.translate_x + skew_x * matrix.translate_y),
        skew_y,
        scale_y,
        translate_y: -(skew_y * matrix.translate_x + scale_y * matrix.translate_y),
    })
}

/// The bounds of `rect`'s corners under `matrix`.
fn map_rect(matrix: &Matrix, rect: &Rect) -> Rect {
    let corners = [
        matrix.map_point((rect.left, rect.top)),
        matrix.map_point((rect.right, rect.top)),
        matrix.map_point((rect.right, rect.bottom)),
        matrix.map_point((rect.left, rect.bottom)),
    ];
    Rect::from_bounds(&corners).unwrap_or_else(Rect::new_empty)
}

#[cfg(test)]
mod tests {
    use crate::graphics::{
        AlphaType, BlendMode, Color, ColorType, ImageInfo, Matrix, Paint, Point, Rect, Sampling,
        backends::direct2d::canvas::{
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_INTERPOLATION_MODE_LINEAR,
            interpolation,
        },
        surfaces,
    };

    #[test]
    fn isolated_groups_on_a_cleartype_canvas_leave_the_backdrop_out_of_blends() {
        let mut surface = surfaces::raster_n32_premul((8, 8)).unwrap();
        let canvas = surface.canvas();
        canvas.set_subpixel_text(true);
        canvas.clear(Color::WHITE);
        let rect = Rect::from_wh(8.0, 8.0);
        let depth = canvas.save_layer_alpha(rect, u8::MAX);
        let mut paint = Paint::default();
        paint.set_color(Color::RED);
        canvas.draw_rect(Rect::from_wh(4.0, 8.0), &paint);
        paint.set_color(Color::BLACK);
        paint.set_blend_mode(BlendMode::Modulate);
        canvas.draw_rect(rect, &paint);
        canvas.restore_to_count(depth);
        let info = ImageInfo::new((1, 1), ColorType::RGBA8888, AlphaType::Premul);
        let mut pixel = [0; 4];
        assert!(canvas.read_pixels(&info, &mut pixel, 4, (1, 4)));
        assert_eq!(pixel, [0, 0, 0, 255]);
        assert!(canvas.read_pixels(&info, &mut pixel, 4, (6, 4)));
        assert_eq!(pixel, [255; 4]);
    }

    #[test]
    fn mipmap_sampling_prefilters_only_reductions() {
        let image = Rect::from_wh(64.0, 64.0);
        let mode = |transform: &Matrix, dst: Rect| {
            interpolation(Sampling::LinearMipmapLinear, transform, image, dst)
        };
        let identity = Matrix::default();

        assert_eq!(
            mode(&identity, Rect::from_wh(16.0, 16.0)),
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC
        );
        assert_eq!(
            mode(&identity, Rect::from_wh(256.0, 256.0)),
            D2D1_INTERPOLATION_MODE_LINEAR
        );
        // Reduced along one axis only.
        assert_eq!(
            mode(&identity, Rect::from_wh(256.0, 32.0)),
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC
        );

        // The canvas transform counts: a half-size rectangle drawn at twice
        // the scale keeps the image's size.
        let doubled = Matrix {
            scale_x: 2.0,
            scale_y: 2.0,
            ..Matrix::default()
        };
        assert_eq!(
            mode(&doubled, Rect::from_wh(32.0, 32.0)),
            D2D1_INTERPOLATION_MODE_LINEAR
        );

        // A shear keeps both forward axes at full length, but each device
        // pixel spans about four image rows, as Skia's inverse-based mip
        // level selection sees.
        let sheared = Matrix {
            skew_x: 4.0,
            ..Matrix::default()
        };
        assert_eq!(
            mode(&sheared, image),
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC
        );
        // Rotating keeps sizes.
        let quarter_turn = Matrix {
            scale_x: 0.0,
            skew_x: -1.0,
            skew_y: 1.0,
            scale_y: 0.0,
            ..Matrix::default()
        };
        assert_eq!(mode(&quarter_turn, image), D2D1_INTERPOLATION_MODE_LINEAR);
    }

    #[test]
    fn device_scale_follows_the_transform() {
        let mut surface = surfaces::raster_n32_premul((4, 4)).unwrap();
        let canvas = surface.canvas();
        assert_eq!(canvas.device_scale(), Some(1.0));
        canvas.scale((2.0, 3.0));
        assert_eq!(canvas.device_scale(), Some(3.0));
        canvas.clear(Color::WHITE);
    }

    #[test]
    fn rect_clips_snap_their_edges_like_skia() {
        let rect = Rect::new(2.25, 1.875, 6.75, 6.5);
        assert_eq!(super::snap_clip(rect, false), Rect::new(2.0, 2.0, 7.0, 7.0));
        assert_eq!(
            super::snap_clip(rect, true),
            Rect::new(2.25, 2.0, 6.75, 6.5)
        );
    }

    #[test]
    fn snapping_moves_points_to_whole_device_pixels_unless_rotated() {
        let mut surface = surfaces::raster_n32_premul((4, 4)).unwrap();
        let canvas = surface.canvas();
        canvas.translate((0.25, 0.4));
        canvas.scale((2.0, 2.0));
        // (1.1, 2.2) lies at device (2.45, 4.8), which rounds to (2, 5).
        let snapped = canvas.snap_to_device_pixels(Point::new(1.1, 2.2));
        assert!((snapped.x - 0.875).abs() < 1e-5 && (snapped.y - 2.3).abs() < 1e-5);

        // A skewing transform has no pixel grid aligned with local axes.
        canvas.concat(&Matrix {
            skew_x: 0.5,
            ..Matrix::new_identity()
        });
        let point = Point::new(1.1, 2.2);
        assert_eq!(canvas.snap_to_device_pixels(point), point);
    }

    #[test]
    fn inverting_undoes_a_transform() {
        let matrix = super::multiply(&Matrix::translate((3.0, -2.0)), &Matrix::scale((2.0, 4.0)));
        let inverse = super::invert(&matrix).unwrap();
        let point = inverse.map_point(matrix.map_point((5.0, 7.0)));
        assert!((point.x - 5.0).abs() < 1e-5 && (point.y - 7.0).abs() < 1e-5);
    }
}
