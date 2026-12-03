//! Native accessibility adapter state, callback publication and event buffering.
//!
//! Callbacks can publish from service threads; the runner drains on the UI thread
//! after wakeup and owns tree generation/action dispatch. Keep queue borrows short
//! and release its mutex before invoking application callbacks. The adapter must
//! be dropped before its window, as recorded in WindowState's field order.

use crate::{
    AccessibilityTreeState, GuiResult, WakeHandle, WindowId, WindowKey,
    platform::{
        accessibility::{Request, WindowAdapter},
        backend::{NativeWindow, accessibility::Adapter},
        windowing::{NativeWindowOps, WindowEvent},
    },
};
use accesskit::NodeId;
use std::{
    cell::Cell,
    collections::HashMap,
    mem,
    rc::Rc,
    sync::{Arc, Mutex},
};

pub(crate) struct AccessibilityWindowState {
    adapter: Adapter,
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
    pub(crate) event: Request,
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

impl AccessibilityWindowState {
    /// The adapter for `window`, publishing its events to `events` for the
    /// runner to handle on the UI thread after waking it.
    pub(crate) fn new(
        window: &NativeWindow,
        target: AccessibilityTarget,
        wake: WakeHandle,
        events: Arc<AccessibilityEventQueue>,
    ) -> GuiResult<Self> {
        let window_id = window.id();
        let recipient = target.clone();
        let adapter = Adapter::attach(
            window,
            Arc::new(move |event| {
                // This closure can run on a service thread. Each runner owns its
                // queue so requests reach the right application. Enqueue before
                // waking to allow coalesced wakes.
                events.push(PendingAccessibilityEvent {
                    target: recipient.clone(),
                    window_id,
                    event,
                });
                wake.wake();
            }),
        )?;
        Ok(Self {
            adapter,
            node_paths: HashMap::new(),
            active: false,
            popup_changed: Rc::default(),
            target,
        })
    }

    pub(crate) fn publish(&mut self, state: AccessibilityTreeState, scale: f64) {
        // Actions reference the IDs of this publication. Install their routes
        // before the provider raises events that can prompt a client to act.
        let (tree, paths, composition) = state.into_physical_parts(scale);
        self.node_paths = paths;
        self.adapter.publish(tree, composition);
    }

    pub(crate) fn set_focus(&mut self, focused: bool) {
        self.adapter.set_focus(focused);
    }

    pub(crate) fn process_window_event(&mut self, window: &NativeWindow, event: &WindowEvent) {
        match event {
            WindowEvent::Focused(is_focused) => self.set_focus(*is_focused),
            WindowEvent::Moved | WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged(_) => {
                self.sync_window_bounds(window)
            }
            _ => {}
        }
    }

    pub(crate) fn sync_window_bounds(&mut self, window: &NativeWindow) {
        self.adapter.sync_window_bounds(window);
    }
}
