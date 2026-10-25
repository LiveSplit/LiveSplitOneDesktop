//! Non-owning close requests bound to one native responder's lifetime.
//!
//! The platform guard owns admission; the runner owns window lookup and close
//! policy. A queued request must be checked before dismissing its popup source.
//! Native IDs can be reused, so an ID alone cannot authorize a delayed close.

use std::rc::Weak;
use winit::window::WindowId;

#[cfg(any(target_os = "macos", test))]
mod source;

#[cfg(any(target_os = "macos", test))]
pub use source::Source;

/// A close selection for its original window, never the window focused later.
#[derive(Clone, Debug)]
pub struct Request {
    pub window: WindowId,
    lifetime: Weak<()>,
}

impl Request {
    /// False immediately after removal, even if the native ID has been reused.
    pub fn is_live(&self) -> bool {
        self.lifetime.strong_count() != 0
    }
}

impl PartialEq for Request {
    fn eq(&self, other: &Self) -> bool {
        self.window == other.window && Weak::ptr_eq(&self.lifetime, &other.lifetime)
    }
}

impl Eq for Request {}

#[cfg(test)]
mod tests {
    use crate::platform::application::closing::Source;
    use winit::window::WindowId;

    #[test]
    fn removing_the_guard_invalidates_queued_and_retained_native_selections() {
        let id = WindowId::from_raw(1);
        let source = Source::new(id);
        let queued = source.request();
        let retained_callback = queued.clone();
        assert!(queued.is_live());
        assert_eq!(queued, source.request());

        drop(source);
        let replacement = Source::new(id);
        assert!(!queued.is_live());
        assert!(!retained_callback.is_live());
        assert!(replacement.request().is_live());
        assert_ne!(queued, replacement.request());
    }
}
