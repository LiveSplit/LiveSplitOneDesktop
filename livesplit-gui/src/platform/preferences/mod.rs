//! OS preference observation and validated caret timing for one runtime.
//!
//! Backends own native queries and change notifications; the runner decides when
//! to refresh windows. No preference is process-global, and callers must retain
//! each window observer until before its UI-thread window is released.

mod caret;

pub(crate) use crate::platform::preferences_backend::WindowObserver;
use crate::{platform::preferences_backend, wake::WakeHandle};
pub(crate) use caret::CaretBlink;
use std::rc::Rc;
use winit::window::Window;

/// Own the last successful observation, independently of paint and frame rate.
pub(crate) struct Monitor {
    changes: preferences_backend::Changes,
    caret_blink: CaretBlink,
}

impl Monitor {
    pub(crate) fn new(wake: WakeHandle) -> Self {
        Self {
            changes: preferences_backend::Changes::new(wake),
            // Until a successful first query, a visible steady caret is safer
            // than guessing whether the user has disabled blinking.
            caret_blink: preferences_backend::caret_blink().unwrap_or(CaretBlink::STEADY),
        }
    }

    pub(crate) fn caret_blink(&self) -> CaretBlink {
        self.caret_blink
    }

    pub(crate) fn observe_window(&self, window: Rc<dyn Window>) -> Option<WindowObserver> {
        self.changes.observe_window(window)
    }

    /// Query only after a native notification, resume or focus acquisition. A
    /// failed query keeps the last observation instead of changing behavior.
    pub(crate) fn refresh(&mut self, force: bool) -> Option<CaretBlink> {
        let changed = self.changes.take_changed();

        if !force && !changed {
            return None;
        }

        let next = preferences_backend::caret_blink()?;

        if next == self.caret_blink {
            return None;
        }

        self.caret_blink = next;
        Some(next)
    }
}
