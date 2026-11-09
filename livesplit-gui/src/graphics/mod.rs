//! The GUI's 2D graphics API: geometry, colors, paints, paths, images, canvases,
//! raster surfaces and text layout.
//!
//! Every widget, popup, window and the application's timer renderer draw only
//! through this module, so the rasterizer underneath can differ per platform.
//! It owns the drawing vocabulary, not presentation: presenters create native
//! surfaces and lend the drawing code a [`Canvas`] for one frame.
//!
//! Two kinds of items live here:
//!
//! - Plain values ([`Point`], [`Rect`], [`RRect`], [`Matrix`], [`Color`],
//!   [`Color4f`], [`Paint`], [`Shader`] and the text enums in [`text`]) are
//!   defined once in this module. They hold no native resources; backends
//!   convert them when drawing.
//! - Resources (canvases, paths, images, surfaces, typefaces and paragraphs)
//!   wrap native objects, so the selected backend defines them and this module
//!   re-exports them. Every backend must provide the same items with the same
//!   inherent methods and semantics; callers compile against whichever backend
//!   the target selects, which makes that shared API the contract. The contract
//!   is documented on the backend items.
//!
//! The names and semantics deliberately follow Skia, which the GUI was first
//! written against: geometry, hit testing and text navigation depend on exact
//! edge cases (half-open containment, UTF-16 paragraph offsets, hairline
//! strokes), and keeping them lets a backend change preserve behavior. Skia is
//! currently the only backend.
//!
//! Callers keep resources on the UI thread that created them; the backends make
//! no thread-safety promises beyond what their native objects provide.

pub mod canvas;
mod color;
mod geometry;
pub mod paint;
mod pixels;
mod skia;
pub mod text;

pub use canvas::{AutoCanvasRestore, Canvas};
pub use color::{Color, Color4f};
pub use geometry::{Containable, IRect, Matrix, Point, RRect, Rect, Size, Vector};
pub use paint::{BlendMode, GradientStop, LinearGradient, Paint, Sampling, Shader};
pub use pixels::{AlphaType, ColorType, ImageInfo};
pub use skia::{Image, Path, PathBuilder, Pixmap, Surface, surfaces};

/// The paint style enum under the name Skia exposes at its crate root.
pub use paint::Style as PaintStyle;

pub(crate) use skia::draw_pixels;
#[cfg(target_os = "windows")]
pub(crate) use skia::from_skia_canvas;
