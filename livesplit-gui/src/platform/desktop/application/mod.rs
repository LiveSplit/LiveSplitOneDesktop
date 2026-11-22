//! Native application lifecycle delivery, separate from window and app policy.
//!
//! A session is confined to the event-loop thread and installed after winit has
//! created its native application. Native callbacks publish owned requests and
//! wake the originating loop; only the runner invokes application callbacks.
//! Replies must follow window teardown, and shutdown detaches native callbacks.

use crate::host::menu as menu_bar;
use std::{collections::VecDeque, path::PathBuf};

pub mod closing;
pub mod editing;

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
    Menu(menu_bar::Command),
    Edit(editing::Request),
    Close(closing::Request),
}

/// An owned delivery batch; draining transfers paths without cloning them.
pub type Requests = VecDeque<Request>;
