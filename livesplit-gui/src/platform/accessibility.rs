//! The accessibility contract between the UI-thread runner and a native window.
//!
//! This module also translates shared AccessKit callbacks into runner requests.
//! Widgets describe controls using the AccessKit tree and action vocabulary.
//! The selected backend owns the native provider, its coordinate system and
//! its service callbacks. Callbacks can arrive on another thread and only
//! enqueue requests. The runner owns widget access and popup action routing.

use crate::{GuiResult, platform::backend::NativeWindow};
use accesskit::{ActionHandler, ActionRequest, ActivationHandler, DeactivationHandler, TreeUpdate};
use std::sync::Arc;

/// Requests from one window's provider, delivered in order to the UI thread.
#[derive(Debug, PartialEq)]
pub(crate) enum Request {
    Activate,
    Action(ActionRequest),
    Deactivate,
}

pub(crate) type RequestSink = Arc<dyn Fn(Request) + Send + Sync>;

/// Attach before the window is shown and drop the adapter before its window.
/// The runner publishes complete trees in physical client coordinates only
/// after activation. Focus is logical and can belong to a nonactivating popup.
/// Each target selects one concrete implementation at compile time.
pub(crate) trait WindowAdapter: Sized {
    /// Register the callbacks before the native window becomes visible.
    fn attach(window: &NativeWindow, requests: RequestSink) -> GuiResult<Self>;

    /// Replace the physical tree, discarding it if the service has deactivated.
    fn publish(&mut self, tree: TreeUpdate);

    /// Report logical keyboard ownership, including focus hosted by a popup.
    fn set_focus(&mut self, focused: bool);

    /// Refresh screen bounds when the platform exposes their origin.
    fn sync_window_bounds(&mut self, window: &NativeWindow);
}

/// Both AccessKit adapters accept split callbacks. Share their translation here
/// so their threading and initial-tree behavior agree on every platform.
#[derive(Clone)]
pub(crate) struct Handlers(RequestSink);

impl Handlers {
    pub(crate) fn new(requests: RequestSink) -> Self {
        Self(requests)
    }
}

impl ActivationHandler for Handlers {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        (self.0)(Request::Activate);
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
        (self.0)(Request::Deactivate);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use accesskit::{Action, ActionData, NodeId, TreeId};
    use std::sync::mpsc;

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
                Request::Activate,
                Request::Action(action),
                Request::Deactivate
            ]
        );
    }
}
