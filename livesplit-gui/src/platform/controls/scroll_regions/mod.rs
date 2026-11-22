//! Backend selection for native scroll regions. A retained window supplies the
//! host and widgets publish geometry. The backend never borrows a widget tree.

#[cfg(target_os = "macos")]
pub(crate) use crate::platform::os::macos::scroll_regions::{Host, Input};

// Pure gesture routing for the AppKit host, tested on every platform.
#[cfg(any(target_os = "macos", test))]
pub(crate) mod routing;
#[cfg(not(target_os = "macos"))]
pub(crate) use crate::platform::os::portable::scroll_regions::{Host, Input};
