//! Native implementations shared by the window, presentation and desktop facades.
//! Backend selection happens at the facade. Each OS retains its own constraints
//! on native handles, callback threads and window lifetimes.

#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(not(target_os = "windows"))]
pub(crate) mod portable;
#[cfg(target_os = "windows")]
pub(crate) mod windows;
