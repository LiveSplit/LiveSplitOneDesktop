//! Selected raster implementations. Each implements the graphics facade for its configured renderer and owns its native resources.

#[cfg(direct2d_backend)]
pub(crate) mod direct2d;
#[cfg(skia_backend)]
pub(crate) mod skia;
