//! macOS facilities selected independently of Linux and Windows policy.
//!
//! Native preferences own their subscription independently of windows. Software
//! presentation and winit deadline scheduling retain their fallbacks. Native
//! window chrome, resizing and tabbing stay here, as do the view building
//! blocks the native hosts beneath retained windows share; callers retain
//! UI-thread windows and native lifetimes.

mod backdrop;
pub(crate) mod document;
pub(crate) mod file_chooser;
mod font;
pub(crate) mod popup;
pub(crate) mod preferences;
pub(crate) mod view;
pub(crate) mod window;

pub(crate) use crate::platform::{
    os::portable::frame_scheduler, presentation::softbuffer as present,
};
pub(crate) mod application;
pub(crate) mod scroll_regions;
mod scrollers;
pub(crate) mod switch;
pub(crate) mod text_editor;
