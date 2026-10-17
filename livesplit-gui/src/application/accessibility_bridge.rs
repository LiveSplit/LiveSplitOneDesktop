//! Native accessibility adapter state, callback publication and event buffering.
//!
//! Callbacks can publish from service threads; the runner drains on the UI thread
//! after wakeup and owns tree generation/action dispatch. Keep queue borrows short
//! and release its mutex before invoking application callbacks. The adapter must
//! be dropped before its window, as recorded in WindowState's field order.

use accesskit::{NodeId, Rect as AccessKitRect};
use accesskit_xplat::{
    Adapter as AccessKitAdapter, EventHandler as AccessKitEventHandler,
    WindowEvent as AccessKitWindowEvent,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use winit::{
    event::WindowEvent,
    event_loop::EventLoopProxy,
    window::{Window, WindowId},
};

use super::WindowKey;

pub(super) struct AccessibilityWindowState {
    pub(super) adapter: AccessKitAdapter,
    pub(super) node_paths: HashMap<NodeId, Vec<usize>>,
    pub(super) active: bool,
}

pub(super) struct PendingAccessibilityEvent {
    pub(super) key: WindowKey,
    pub(super) window_id: WindowId,
    pub(super) event: AccessKitWindowEvent,
}

#[derive(Default)]
pub(super) struct AccessibilityEventQueue {
    pending: Mutex<Vec<PendingAccessibilityEvent>>,
}

impl AccessibilityEventQueue {
    fn push(&self, event: PendingAccessibilityEvent) {
        self.pending.lock().unwrap().push(event);
    }

    pub(super) fn drain(&self) -> Vec<PendingAccessibilityEvent> {
        // Winit 0.31 coalesces wakes, so a wake must consume every queued
        // payload. Release the lock before dispatch: callbacks can enqueue more
        // work, which must remain available for the next wake without deadlock.
        std::mem::take(&mut *self.pending.lock().unwrap())
    }
}

pub(super) struct AccessibilityHandler {
    pub(super) key: WindowKey,
    pub(super) window_id: WindowId,
    pub(super) proxy: EventLoopProxy,
    pub(super) events: Arc<AccessibilityEventQueue>,
}

impl AccessKitEventHandler for AccessibilityHandler {
    fn handle_accesskit_event(&self, event: AccessKitWindowEvent) {
        // Callbacks may originate on an accessibility service's thread. Publish
        // before waking the UI; the runner owns the queue so events cannot leak
        // into another application instance through process-global state.
        self.events.push(PendingAccessibilityEvent {
            key: self.key,
            window_id: self.window_id,
            event,
        });
        self.proxy.wake_up();
    }
}

impl AccessibilityWindowState {
    pub(super) fn process_window_event(&mut self, window: &dyn Window, event: &WindowEvent) {
        match event {
            WindowEvent::Focused(is_focused) => self.adapter.set_focus(*is_focused),
            WindowEvent::Moved(_)
            | WindowEvent::SurfaceResized(_)
            | WindowEvent::ScaleFactorChanged { .. } => self.sync_window_bounds(window),
            _ => {}
        }
    }

    pub(super) fn sync_window_bounds(&mut self, window: &dyn Window) {
        // Wayland does not expose global window coordinates. Leave the adapter's
        // bounds alone there instead of inventing a desktop position. On other
        // backends surface_position is relative to the outer window in winit
        // 0.31, so translate it before passing screen coordinates to AccessKit.
        let Ok(outer_position) = window.outer_position() else {
            return;
        };

        let outer_size = window.outer_size();
        let inner_size = window.surface_size();
        let inner_position = window.surface_position();

        self.adapter.set_window_bounds(
            AccessKitRect::from_origin_size(
                (f64::from(outer_position.x), f64::from(outer_position.y)),
                (f64::from(outer_size.width), f64::from(outer_size.height)),
            ),
            AccessKitRect::from_origin_size(
                (
                    f64::from(outer_position.x + inner_position.x),
                    f64::from(outer_position.y + inner_position.y),
                ),
                (f64::from(inner_size.width), f64::from(inner_size.height)),
            ),
        );
    }
}
