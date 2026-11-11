//! Win32 support shared by every platform build.
//!
//! This module owns the borrowed Win32 window token that popup ownership
//! carries (`handle`). It compiles on every host because popup requests
//! observe handles there too; only the Windows backend interprets them.

mod handle;

pub(crate) use handle::{WindowHandle, borrowed_window_handle};
