//! The Direct2D/DirectWrite graphics backend for Windows: canvases, paths,
//! images, raster surfaces and paragraph layout behind the
//! [`crate::graphics`] API.
//!
//! It implements the same inherent API as the Skia backend, including Skia's
//! edge cases where callers depend on them (hairline strokes, half-open
//! clips, UTF-16 paragraph offsets). Presenters own swap chains and lend the
//! drawing code a [`Canvas`] over their Direct2D device context; raster
//! surfaces render into WIC bitmaps on the CPU.
//!
//! # Process-wide factories
//!
//! Paths, typefaces and font collections are created without a canvas in the
//! shared API (`Path::circle`, `FontMgr::new`, …), yet Direct2D geometries and
//! DirectWrite fonts must come from a factory, and resources from different
//! factories cannot be combined. So this module keeps one multithreaded
//! Direct2D factory, the shared DirectWrite factory, a WIC factory and a few
//! immutable stroke styles in a lazily created process-wide [`Factories`]
//! value. It holds no mutable state: every member is an immutable or
//! internally synchronized native service, exactly as Skia keeps its own
//! process-wide font manager and caches internally. Device-dependent resources
//! (brushes, bitmaps) are never stored here; they live with the canvas or
//! image that uses them.

mod canvas;
mod image;
mod path;
mod surface;
pub(crate) mod text;

use crate::{
    diagnostics,
    graphics::{
        Color4f, Matrix, Point, Rect,
        paint::{Cap, Join},
    },
};
use std::{fmt, sync::OnceLock};
use windows::{
    Win32::{
        Graphics::{
            Direct2D::{
                Common::{D2D_RECT_F, D2D1_COLOR_F},
                D2D1_CAP_STYLE, D2D1_CAP_STYLE_FLAT, D2D1_CAP_STYLE_ROUND, D2D1_CAP_STYLE_SQUARE,
                D2D1_DASH_STYLE_SOLID, D2D1_FACTORY_TYPE_MULTI_THREADED, D2D1_LINE_JOIN,
                D2D1_LINE_JOIN_BEVEL, D2D1_LINE_JOIN_MITER_OR_BEVEL, D2D1_LINE_JOIN_ROUND,
                D2D1_STROKE_STYLE_PROPERTIES1, D2D1_STROKE_TRANSFORM_TYPE,
                D2D1_STROKE_TRANSFORM_TYPE_HAIRLINE, D2D1_STROKE_TRANSFORM_TYPE_NORMAL,
                D2D1CreateFactory, ID2D1Factory1, ID2D1StrokeStyle1,
            },
            DirectWrite::{
                DWRITE_FACTORY_TYPE_SHARED, DWRITE_GRID_FIT_MODE_ENABLED,
                DWRITE_PIXEL_GEOMETRY_FLAT, DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC,
                DWriteCreateFactory, IDWriteFactory5, IDWriteInMemoryFontFileLoader,
                IDWriteRenderingParams3,
            },
            Imaging::{CLSID_WICImagingFactory, IWICImagingFactory},
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoIncrementMTAUsage},
    },
    core::Result,
};
use windows_numerics::{Matrix3x2, Vector2};

pub use canvas::Canvas;
pub use image::Image;
pub use path::{Path, PathBuilder};
pub use surface::{Pixmap, Surface, surfaces};
pub(crate) use surface::{draw_opaque_pixels, draw_pixels};

/// Skia's miter limit default, so sharp joins bevel at the same angle.
const MITER_LIMIT: f32 = 4.0;

/// The process-wide native factories; see the module documentation.
pub(crate) struct Factories {
    pub(crate) d2d: ID2D1Factory1,
    pub(crate) dwrite: IDWriteFactory5,
    pub(crate) wic: IWICImagingFactory,
    /// Loads fonts from memory for `FontMgr::new_from_bytes`. A loader must
    /// stay registered with the factory while its fonts are in use, so it
    /// lives as long as the factory.
    pub(crate) font_loader: IDWriteInMemoryFontFileLoader,
    /// How canvases rasterize grayscale text; see [`text_rendering_params`].
    pub(crate) text_rendering: IDWriteRenderingParams3,
    /// How canvases rasterize ClearType text; see
    /// [`cleartype_rendering_params`].
    pub(crate) cleartype_rendering: IDWriteRenderingParams3,
    /// Indexed by [`stroke_style_index`].
    stroke_styles: Vec<ID2D1StrokeStyle1>,
}

// SAFETY: The Direct2D factory is created multithreaded and serializes its own
// use; the shared DirectWrite factory, the WIC imaging factory and Direct2D
// stroke styles are documented as free-threaded. Nothing in `Factories` is
// mutated after construction.
unsafe impl Send for Factories {}
// SAFETY: See the `Send` implementation; all members are safe to use
// concurrently from any thread.
unsafe impl Sync for Factories {}

static FACTORIES: OnceLock<Factories> = OnceLock::new();

/// The process-wide factories, created on first use.
///
/// # Panics
/// Panics if Windows cannot create Direct2D, DirectWrite or WIC factories.
/// Every supported Windows version ships them, so failing here means the
/// system's graphics components are broken and nothing could be drawn.
pub(crate) fn factories() -> &'static Factories {
    FACTORIES.get_or_init(|| {
        Factories::new().expect("Windows provides the Direct2D, DirectWrite and WIC factories")
    })
}

impl Factories {
    fn new() -> Result<Self> {
        // SAFETY: Creating factories has no preconditions; the returned COM
        // references are owned by `Factories` for the rest of the process.
        let d2d: ID2D1Factory1 =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None)? };
        // SAFETY: As above; the shared factory is reference counted by Windows.
        let dwrite: IDWriteFactory5 = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        // SAFETY: The loader is registered once and never unregistered,
        // because the factory and its fonts live for the whole process.
        let font_loader = unsafe {
            let loader = dwrite.CreateInMemoryFontFileLoader()?;
            dwrite.RegisterFontFileLoader(&loader)?;
            loader
        };

        let text_rendering = text_rendering_params(&dwrite)?;
        let cleartype_rendering = cleartype_rendering_params(&dwrite)?;

        // WIC's factory comes from COM, and the threads that draw (the UI
        // thread, test threads, worker threads that rasterize) do not all
        // initialize COM. Keeping the process's multithreaded apartment alive
        // lets every thread that has not chosen an apartment use free-threaded
        // objects such as this factory. The cookie is deliberately never
        // released: the factory lives as long as the process.
        // SAFETY: CoIncrementMTAUsage has no preconditions.
        unsafe { CoIncrementMTAUsage()? };
        // SAFETY: The MTA exists now, so COM can create the in-process factory.
        let wic: IWICImagingFactory =
            unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };

        let mut stroke_styles = Vec::with_capacity(STROKE_STYLE_COUNT);
        for hairline in [false, true] {
            for cap in [Cap::Butt, Cap::Round, Cap::Square] {
                for join in [Join::Miter, Join::Round, Join::Bevel] {
                    debug_assert_eq!(stroke_styles.len(), stroke_style_index(cap, join, hairline));
                    let cap = native_cap(cap);
                    // SAFETY: The properties are a plain value valid for the call.
                    stroke_styles.push(unsafe {
                        d2d.CreateStrokeStyle(
                            &D2D1_STROKE_STYLE_PROPERTIES1 {
                                startCap: cap,
                                endCap: cap,
                                dashCap: cap,
                                lineJoin: native_join(join),
                                miterLimit: MITER_LIMIT,
                                dashStyle: D2D1_DASH_STYLE_SOLID,
                                dashOffset: 0.0,
                                transformType: stroke_transform(hairline),
                            },
                            None,
                        )?
                    });
                }
            }
        }

        Ok(Self {
            d2d,
            dwrite,
            wic,
            font_loader,
            text_rendering,
            cleartype_rendering,
            stroke_styles,
        })
    }

    /// The stroke style for `cap` and `join`. A hairline style always draws
    /// one device pixel wide, whatever the transform, like Skia's zero-width
    /// strokes.
    pub(crate) fn stroke_style(&self, cap: Cap, join: Join, hairline: bool) -> &ID2D1StrokeStyle1 {
        &self.stroke_styles[stroke_style_index(cap, join, hairline)]
    }
}

/// The contrast curve applied to grayscale glyph coverage. DirectWrite's
/// default (1.8) draws stems visibly lighter and thinner than Skia; measured on
/// the bundled fonts, 2.2 matches Skia's ink coverage within 0.3% and halves
/// the remaining per-pixel difference. Direct2D quantizes gamma to a few fixed
/// tables, so larger values change nothing.
const TEXT_GAMMA: f32 = 2.2;

/// DirectWrite's neutral contrast and ClearType settings; grayscale text
/// ignores the ClearType ones.
const TEXT_ENHANCED_CONTRAST: f32 = 1.0;
const TEXT_GRAYSCALE_ENHANCED_CONTRAST: f32 = 1.0;
const TEXT_CLEARTYPE_LEVEL: f32 = 0.0;

/// Text rendering shared by raster and GPU canvases instead of the monitor's
/// defaults: glyphs fitted to the vertical pixel grid (crisp horizontal stems,
/// like Skia's hinted DirectWrite glyphs), positioned freely horizontally, and
/// antialiased with [`TEXT_GAMMA`].
fn text_rendering_params(dwrite: &IDWriteFactory5) -> Result<IDWriteRenderingParams3> {
    // SAFETY: Creating rendering parameters from plain values has no
    // preconditions.
    unsafe {
        dwrite.CreateCustomRenderingParams(
            TEXT_GAMMA,
            TEXT_ENHANCED_CONTRAST,
            TEXT_GRAYSCALE_ENHANCED_CONTRAST,
            TEXT_CLEARTYPE_LEVEL,
            DWRITE_PIXEL_GEOMETRY_FLAT,
            DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC,
            DWRITE_GRID_FIT_MODE_ENABLED,
        )
    }
}

/// ClearType text as the user tuned it (the system's gamma, contrast, level
/// and subpixel order for the primary display), with the same grid-fitted
/// natural rendering as grayscale text. Read once at startup; retuning
/// ClearType takes effect on the next start.
fn cleartype_rendering_params(dwrite: &IDWriteFactory5) -> Result<IDWriteRenderingParams3> {
    // SAFETY: The factory is live; the default parameters reflect the
    // system settings and are only queried.
    unsafe {
        let system = dwrite.CreateRenderingParams()?;
        dwrite.CreateCustomRenderingParams(
            system.GetGamma(),
            system.GetEnhancedContrast(),
            TEXT_GRAYSCALE_ENHANCED_CONTRAST,
            system.GetClearTypeLevel(),
            system.GetPixelGeometry(),
            DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC,
            DWRITE_GRID_FIT_MODE_ENABLED,
        )
    }
}

const STROKE_STYLE_COUNT: usize = 2 * 3 * 3;

/// `result`'s value, or `None` after reporting why `operation` failed.
///
/// The graphics API keeps Skia's signatures, which answer a failed resource
/// with `None`: a skipped draw, a missing surface or missing pixels. A native
/// failure there means a lost device, exhausted memory or undecodable data,
/// never a legitimate absence, so it is reported before the caller degrades.
/// Absences the API defines (an unsupported format, empty dimensions) stay
/// silent `None`s at their call sites.
fn reported<T, E: fmt::Display>(result: std::result::Result<T, E>, operation: &str) -> Option<T> {
    result
        .inspect_err(|error| {
            diagnostics::report(format_args!("[rendering] Cannot {operation}: {error}"));
        })
        .ok()
}

fn stroke_style_index(cap: Cap, join: Join, hairline: bool) -> usize {
    let cap = match cap {
        Cap::Butt => 0,
        Cap::Round => 1,
        Cap::Square => 2,
    };
    let join = match join {
        Join::Miter => 0,
        Join::Round => 1,
        Join::Bevel => 2,
    };
    usize::from(hairline) * 9 + cap * 3 + join
}

fn native_cap(cap: Cap) -> D2D1_CAP_STYLE {
    match cap {
        Cap::Butt => D2D1_CAP_STYLE_FLAT,
        Cap::Round => D2D1_CAP_STYLE_ROUND,
        Cap::Square => D2D1_CAP_STYLE_SQUARE,
    }
}

fn native_join(join: Join) -> D2D1_LINE_JOIN {
    match join {
        // Skia bevels miters beyond the limit; plain MITER would clip them.
        Join::Miter => D2D1_LINE_JOIN_MITER_OR_BEVEL,
        Join::Round => D2D1_LINE_JOIN_ROUND,
        Join::Bevel => D2D1_LINE_JOIN_BEVEL,
    }
}

fn stroke_transform(hairline: bool) -> D2D1_STROKE_TRANSFORM_TYPE {
    if hairline {
        D2D1_STROKE_TRANSFORM_TYPE_HAIRLINE
    } else {
        D2D1_STROKE_TRANSFORM_TYPE_NORMAL
    }
}

fn vector(point: Point) -> Vector2 {
    Vector2 {
        X: point.x,
        Y: point.y,
    }
}

fn rect(rect: &Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    }
}

fn from_rect(rect: D2D_RECT_F) -> Rect {
    Rect::new(rect.left, rect.top, rect.right, rect.bottom)
}

/// Direct2D takes straight (unpremultiplied) colors and premultiplies itself.
fn color(color: Color4f) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: color.r,
        g: color.g,
        b: color.b,
        a: color.a,
    }
}

fn matrix(matrix: &Matrix) -> Matrix3x2 {
    // Direct2D multiplies row vectors (p · M), so its M12/M21 are the
    // transposed skews of the column-vector matrix the graphics API uses.
    Matrix3x2 {
        M11: matrix.scale_x,
        M12: matrix.skew_y,
        M21: matrix.skew_x,
        M22: matrix.scale_y,
        M31: matrix.translate_x,
        M32: matrix.translate_y,
    }
}

#[cfg(test)]
mod tests {
    use crate::graphics::direct2d::reported;

    #[test]
    fn reported_results_keep_values_and_turn_failures_into_none() {
        assert_eq!(reported(Ok::<_, &str>(7), "keep a value"), Some(7));
        assert_eq!(
            reported(Err::<u8, _>("device removed"), "fail on purpose"),
            None
        );
    }
}
