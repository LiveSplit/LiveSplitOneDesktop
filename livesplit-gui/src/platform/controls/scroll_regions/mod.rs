//! Backend selection for native scroll regions. A retained window supplies the
//! host and widgets publish geometry. The backend never borrows a widget tree.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::{Host, Input, Region, SUPPORTED};

#[cfg(not(target_os = "macos"))]
mod portable;
// Pure gesture routing for the AppKit host, tested on every platform.
#[cfg(any(target_os = "macos", test))]
mod routing;
#[cfg(not(target_os = "macos"))]
pub(crate) use portable::{Host, Input, Region, SUPPORTED};
