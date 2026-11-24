//! Native accessibility adapter state, callback publication and event buffering.
//!
//! Callbacks can publish from service threads; the runner drains on the UI thread
//! after wakeup and owns tree generation/action dispatch. Keep queue borrows short
//! and release its mutex before invoking application callbacks. The adapter must
//! be dropped before its window, as recorded in WindowState's field order.

use crate::{
    WakeHandle, WindowId, WindowKey,
    platform::{
        accessibility::{self, Adapter},
        backend::NativeWindow,
        window::window_known_surface_screen_position,
        windowing::{NativeWindowOps, WindowEvent},
    },
};
use accesskit::{NodeId, Rect as AccessKitRect};
use accesskit_xplat::{EventHandler as AccessKitEventHandler, WindowEvent as AccessKitWindowEvent};
use raw_window_handle::HandleError;
use std::{
    cell::Cell,
    collections::HashMap,
    mem,
    rc::Rc,
    sync::{Arc, Mutex},
};

pub(crate) struct AccessibilityWindowState {
    pub(crate) adapter: Adapter,
    pub(crate) node_paths: HashMap<NodeId, Vec<usize>>,
    pub(crate) active: bool,
    /// An observed button's native popup can close without a widget event.
    /// Its lifetime marks just this owner's tree for publication on the UI thread.
    pub(crate) popup_changed: Rc<Cell<bool>>,
    /// Native window IDs can be reused; this adapter's target also identifies
    /// its opening so queued callbacks cannot reach a replacement popup.
    pub(crate) target: AccessibilityTarget,
}

/// Whose native window an adapter belongs to: an application window, whose
/// content builds trees and performs actions by its logical key, or a popup,
/// which the runner finds by its window ID.
#[derive(Clone)]
pub(crate) enum AccessibilityTarget {
    Window(WindowKey),
    Popup(Arc<()>),
}

impl AccessibilityTarget {
    pub(crate) fn is_popup_opening(&self, opening: &Arc<()>) -> bool {
        matches!(self, Self::Popup(current) if Arc::ptr_eq(current, opening))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reused_native_id_cannot_reuse_an_adapters_opening() {
        let opening = Arc::new(());
        let old_target = AccessibilityTarget::Popup(opening.clone());
        let replacement = AccessibilityTarget::Popup(Arc::new(()));
        assert!(old_target.is_popup_opening(&opening));
        assert!(!replacement.is_popup_opening(&opening));
    }
}

pub(crate) struct PendingAccessibilityEvent {
    pub(crate) target: AccessibilityTarget,
    pub(crate) window_id: WindowId,
    pub(crate) event: AccessKitWindowEvent,
}

#[derive(Default)]
pub(crate) struct AccessibilityEventQueue {
    pending: Mutex<Vec<PendingAccessibilityEvent>>,
}

impl AccessibilityEventQueue {
    fn push(&self, event: PendingAccessibilityEvent) {
        self.pending.lock().unwrap().push(event);
    }

    pub(crate) fn drain(&self) -> Vec<PendingAccessibilityEvent> {
        // Winit 0.31 coalesces wakes, so a wake must consume every queued
        // payload. Release the lock before dispatch: callbacks can enqueue more
        // work, which must remain available for the next wake without deadlock.
        mem::take(&mut *self.pending.lock().unwrap())
    }
}

pub(crate) struct AccessibilityHandler {
    pub(crate) target: AccessibilityTarget,
    pub(crate) window_id: WindowId,
    pub(crate) wake: WakeHandle,
    pub(crate) events: Arc<AccessibilityEventQueue>,
}

impl AccessKitEventHandler for AccessibilityHandler {
    fn handle_accesskit_event(&self, event: AccessKitWindowEvent) {
        // Callbacks may originate on an accessibility service's thread. Publish
        // before waking the UI; the runner owns the queue so events cannot leak
        // into another application instance through process-global state.
        self.events.push(PendingAccessibilityEvent {
            target: self.target.clone(),
            window_id: self.window_id,
            event,
        });
        self.wake.wake();
    }
}

impl AccessibilityWindowState {
    /// The adapter for `window`, publishing its events to `events` for the
    /// runner to handle on the UI thread after waking it.
    pub(crate) fn new(
        window: &NativeWindow,
        target: AccessibilityTarget,
        wake: WakeHandle,
        events: Arc<AccessibilityEventQueue>,
    ) -> Result<Self, HandleError> {
        Ok(Self {
            adapter: accessibility::attach(
                window,
                Arc::new(AccessibilityHandler {
                    target: target.clone(),
                    window_id: window.id(),
                    wake,
                    events,
                }),
            )?,
            node_paths: HashMap::new(),
            active: false,
            popup_changed: Rc::default(),
            target,
        })
    }

    pub(crate) fn process_window_event(&mut self, window: &NativeWindow, event: &WindowEvent) {
        match event {
            WindowEvent::Focused(is_focused) => self.adapter.set_focus(*is_focused),
            WindowEvent::Moved | WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged(_) => {
                self.sync_window_bounds(window)
            }
            _ => {}
        }
    }

    pub(crate) fn sync_window_bounds(&mut self, window: &NativeWindow) {
        // Wayland does not expose global window coordinates. Leave the adapter's
        // bounds alone there instead of inventing a desktop position. Anchored
        // AppKit popups also report parent-relative outer positions, so use the
        // backend's actual surface screen origin before deriving the outer box.
        let Some(inner_position) = window_known_surface_screen_position(window) else {
            return;
        };

        let outer_size = window.outer_size();
        let inner_size = window.surface_size();
        let surface_offset = window.surface_position();

        self.adapter.set_window_bounds(
            AccessKitRect::from_origin_size(
                (
                    f64::from(inner_position.x - surface_offset.x),
                    f64::from(inner_position.y - surface_offset.y),
                ),
                (f64::from(outer_size.width), f64::from(outer_size.height)),
            ),
            AccessKitRect::from_origin_size(
                (f64::from(inner_position.x), f64::from(inner_position.y)),
                (f64::from(inner_size.width), f64::from(inner_size.height)),
            ),
        );
    }
}
