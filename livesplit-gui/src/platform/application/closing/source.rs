//! Guard-owned identity for producing requests from native close responders.
//!
//! This owns no window or routing policy. Callers retain the source exactly as
//! long as its responder is installed; requests keep only weak lifetime identity.

use crate::platform::application::closing::Request;
use std::rc::Rc;
use winit::window::WindowId;

/// A guard-local identity, released when its responder insertion is removed.
/// Retained native callbacks must not own this lease themselves.
pub struct Source {
    window: WindowId,
    lifetime: Rc<()>,
}

impl Source {
    /// Allocate once when attaching the native window's responder guard.
    pub fn new(window: WindowId) -> Self {
        Self {
            window,
            lifetime: Rc::new(()),
        }
    }

    /// Copy only weak identity; no native window or application is retained.
    pub fn request(&self) -> Request {
        Request {
            window: self.window,
            lifetime: Rc::downgrade(&self.lifetime),
        }
    }
}
