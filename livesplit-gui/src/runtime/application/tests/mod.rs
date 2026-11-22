//! Native runner scenarios and their shared application fixture. Each harness
//! runs on the backend whose lifetime and focus contracts it exercises.

#[cfg(all(winit_backend, target_os = "linux"))]
mod linux;
pub(crate) mod support;
#[cfg(target_os = "windows")]
pub(crate) mod windows;
