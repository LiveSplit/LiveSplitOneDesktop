//! Selected native operations for catalog and fixed application source links.
//!
//! Callers own URL validation and user-visible error handling. Each backend
//! shares its launch operation between the catalog and trusted source links.
//! This layer owns no UI, child supervision or URL policy.

#[cfg(not(target_os = "windows"))]
mod portable;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(not(target_os = "windows"))]
pub use portable::open as open_catalog_link;
#[cfg(all(not(target_os = "windows"), unix))]
pub use portable::open as open_source_link;
#[cfg(target_os = "windows")]
pub use windows::{open as open_catalog_link, open as open_source_link};
