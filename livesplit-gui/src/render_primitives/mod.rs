//! Borrowed-buffer drawing, render dimensions and selected pixel conversion.
//!
//! Backends own buffers, native capabilities and presentation. Callers validate
//! dimensions before allocation, lend exclusive pixels while drawing, and choose
//! conversion from the actual native format. No helper owns a window or runtime.

// Portable production consumes conversion policy; Windows includes it only for
// the host-runnable regressions, without changing either native presenter path.
#[cfg(any(not(target_os = "windows"), test))]
pub(crate) mod pixels;
pub(crate) mod raster;
pub(crate) mod size;
