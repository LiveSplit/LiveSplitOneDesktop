//! Owns persisted application data. Callers provide live timer and UI services.

use directories::ProjectDirs;

pub mod cache;
pub mod config;
pub mod documents;
pub mod images;
pub mod replacement;

/// Resolve the same application identity for both durable data and disposable caches.
pub fn project_dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("org", "LiveSplit", "LiveSplit One")
}
