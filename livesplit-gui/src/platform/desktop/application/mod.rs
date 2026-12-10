//! Native application lifecycle delivery, separate from window and app policy.
//!
//! A session is confined to the event-loop thread and installed after winit has
//! created its native application. Native callbacks publish owned requests and
//! wake the originating loop; only the runner invokes application callbacks.
//! Replies must follow window teardown, and shutdown detaches native callbacks.

use crate::{host::menu as menu_bar, input::Navigation};
use std::{collections::VecDeque, path::PathBuf};

pub mod editing;
pub mod window_target;

#[cfg(any(target_os = "macos", test))]
pub(crate) mod activity;
#[cfg(any(target_os = "macos", test))]
pub(crate) mod menu_tracking;
#[cfg(any(target_os = "macos", test))]
pub(crate) mod queue;

#[cfg(target_os = "macos")]
pub use crate::platform::os::macos::application::{Session, WindowObserver};
#[cfg(not(target_os = "macos"))]
pub use crate::platform::os::portable::application::{Session, WindowObserver};

/// Owned work delivered outside the native callback and any content borrow.
#[derive(Debug, PartialEq, Eq)]
// Only AppKit currently produces application-level native events. Keep the
// shared consumer protocol on other platforms without manufacturing events.
#[cfg_attr(not(any(target_os = "macos", test)), expect(dead_code))]
pub enum Request {
    Quit,
    OpenFiles(Vec<PathBuf>),
    Reopen,
    Activation(bool),
    Menu(menu_bar::Command),
    Edit(editing::Request),
    Close(window_target::Request),
    Navigate(window_target::Request, Navigation),
}

impl Request {
    /// Commands can read the value of a native editor. An activation
    /// notification only transfers keyboard ownership and must preserve an
    /// in-progress input-method composition.
    pub(crate) fn needs_committed_text(&self) -> bool {
        match self {
            // Navigation commits only the original window, after checking
            // its lifetime, modal children and current availability.
            Self::Activation(_) | Self::Navigate(..) => false,
            Self::Quit
            | Self::OpenFiles(_)
            | Self::Reopen
            | Self::Menu(_)
            | Self::Edit(_)
            | Self::Close(_) => true,
        }
    }
}

/// An owned delivery batch; draining transfers paths without cloning them.
pub type Requests = VecDeque<Request>;
