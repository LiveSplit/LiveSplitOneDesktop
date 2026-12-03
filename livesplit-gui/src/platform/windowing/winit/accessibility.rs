//! AccessKit owns native accessibility integration for winit windows. The runner
//! publishes their trees and must drop each adapter before its window.

use crate::{
    GuiResult,
    accessibility::Composition,
    platform::{
        accessibility::{Request, RequestSink, WindowAdapter},
        backend::NativeWindow,
        window::window_known_surface_screen_position,
        windowing::NativeWindowOps,
    },
};
use accesskit::{
    ActionHandler, ActionRequest, ActivationHandler, DeactivationHandler, Rect, TreeUpdate,
};
use accesskit_xplat::Adapter as AccessKitAdapter;
use raw_window_handle::HasWindowHandle;

/// Keep AccessKit's native entry points private to the winit backend.
pub(crate) struct Adapter(AccessKitAdapter);

impl WindowAdapter for Adapter {
    fn attach(window: &NativeWindow, requests: RequestSink) -> GuiResult<Self> {
        let handlers = Handlers::new(requests);
        Ok(Self(AccessKitAdapter::with_split_handlers(
            window.window_handle()?.as_raw(),
            handlers.clone(),
            handlers.clone(),
            handlers,
        )))
    }

    fn publish(&mut self, tree: TreeUpdate, _composition: Option<Composition>) {
        self.0.update_if_active(|| tree);
    }

    fn set_focus(&mut self, focused: bool) {
        self.0.set_focus(focused);
    }

    fn sync_window_bounds(&mut self, window: &NativeWindow) {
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

        self.0.set_window_bounds(
            Rect::from_origin_size(
                (
                    f64::from(inner_position.x - surface_offset.x),
                    f64::from(inner_position.y - surface_offset.y),
                ),
                (f64::from(outer_size.width), f64::from(outer_size.height)),
            ),
            Rect::from_origin_size(
                (f64::from(inner_position.x), f64::from(inner_position.y)),
                (f64::from(inner_size.width), f64::from(inner_size.height)),
            ),
        );
    }
}

/// AccessKit can request activation or deliver actions from service threads.
/// Each callback only enqueues work for its window's UI thread.
#[derive(Clone)]
struct Handlers(RequestSink);

impl Handlers {
    fn new(requests: RequestSink) -> Self {
        Self(requests)
    }
}

impl ActivationHandler for Handlers {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        (self.0)(Request::Active(true));
        // Only the UI thread may traverse widgets. Its wake supplies the first
        // full tree after this synchronous native request has returned.
        None
    }
}

impl ActionHandler for Handlers {
    fn do_action(&mut self, request: ActionRequest) {
        (self.0)(Request::Action(request));
    }
}

impl DeactivationHandler for Handlers {
    fn deactivate_accessibility(&mut self) {
        (self.0)(Request::Active(false));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use accesskit::{Action, ActionData, NodeId, TreeId};
    use std::sync::{Arc, mpsc};

    #[test]
    fn native_callbacks_defer_activation_and_preserve_action_payload_and_order() {
        let (send, receive) = mpsc::channel();
        let mut handler = Handlers::new(Arc::new(move |request| send.send(request).unwrap()));
        let action = ActionRequest {
            action: Action::SetValue,
            target_tree: TreeId::ROOT,
            target_node: NodeId(42),
            data: Some(ActionData::Value("日本語".into())),
        };

        assert!(handler.request_initial_tree().is_none());
        // Native adapters keep separate clones for activation and actions.
        handler.clone().do_action(action.clone());
        handler.deactivate_accessibility();
        assert_eq!(
            receive.try_iter().collect::<Vec<_>>(),
            [
                Request::Active(true),
                Request::Action(action),
                Request::Active(false)
            ]
        );
    }
}
