//! AccessKit owns native accessibility integration for winit windows. The runner
//! publishes their trees and must drop each adapter before its window.

use crate::{
    GuiResult,
    platform::{
        accessibility::{Handlers, RequestSink, WindowAdapter},
        backend::NativeWindow,
        window::window_known_surface_screen_position,
        windowing::NativeWindowOps,
    },
};
use accesskit::{Rect, TreeUpdate};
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

    fn publish(&mut self, tree: TreeUpdate) {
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
