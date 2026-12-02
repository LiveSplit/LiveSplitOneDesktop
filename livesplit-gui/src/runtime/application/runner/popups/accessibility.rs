//! Assistive technology's view of popup windows: their adapters' events and
//! tree publication.
//!
//! Each popup window has an adapter like an application window, created when
//! the popup opens (see `sync_popup`). Its content describes itself through
//! `PopupWindow::accessibility_tree` and performs actions through
//! `PopupWindow::handle_accessibility_action`; this module only publishes the
//! trees, in physical pixels, and routes actions as popup updates. Trees are
//! built only while a screen reader asked for the popup's tree, as for
//! application windows, so an idle popup allocates nothing for them.

use crate::{
    WindowId,
    popup::PopupAccessibilityInputs,
    runtime::application::{Application, Runner, WindowState},
};
use accesskit_xplat::WindowEvent as AccessKitWindowEvent;
use std::sync::Arc;

impl<A: Application> Runner<A> {
    /// Publish the final input recipient and expanded state together. Dismissing
    /// with Escape or replacing a popup can occur without another frame in the
    /// opener. Idle input takes one flag read.
    pub(crate) fn sync_popup_membership(&mut self) {
        if !self.popups.take_membership_change() {
            return;
        }

        self.sync_hosted_popup_input();
        let changed = |state: &WindowState| {
            state.accessibility.as_ref().is_some_and(|accessibility| {
                accessibility.popup_changed.replace(false) && accessibility.active
            })
        };

        let windows: Vec<_> = self
            .windows
            .iter()
            .filter_map(|(&key, state)| changed(state).then_some(key))
            .collect();

        for key in windows {
            self.sync_accessibility_for(key);
        }

        let popups: Vec<_> = self
            .popups
            .iter()
            .filter_map(|popup| changed(&popup.window_state).then_some(popup.id()))
            .collect();

        for id in popups {
            self.sync_popup_accessibility(id);
        }
    }

    /// Handle an event of the adapter of the popup with `window_id`. Events
    /// queued for a popup that closed meanwhile are dropped, including when
    /// the native backend reused its window ID for a subsequent popup.
    pub(crate) fn handle_popup_accessibility_event(
        &mut self,
        window_id: WindowId,
        opening: &Arc<()>,
        event: AccessKitWindowEvent,
    ) {
        let current = self
            .popups
            .iter()
            .find(|popup| popup.id() == window_id)
            .and_then(|popup| popup.window_state.accessibility.as_ref());
        if !current.is_some_and(|state| state.target.is_popup_opening(opening)) {
            return;
        }

        match event {
            AccessKitWindowEvent::InitialTreeRequested => {
                if let Some(accessibility) = self
                    .popups
                    .iter_mut()
                    .find(|popup| popup.id() == window_id)
                    .and_then(|popup| popup.window_state.accessibility.as_mut())
                {
                    accessibility.active = true;
                }

                self.sync_popup_accessibility(window_id);
            }
            // As for application windows, assistive technology acts for the
            // user, so its actions wait for a native modal like other input.
            AccessKitWindowEvent::ActionRequested(_) if self.native_modal.is_open() => {}
            AccessKitWindowEvent::ActionRequested(request) => {
                let Some(popup) = self.popups.iter_mut().find(|popup| popup.id() == window_id)
                else {
                    return;
                };
                let Some(path) = popup
                    .window_state
                    .accessibility
                    .as_ref()
                    .and_then(|accessibility| accessibility.node_paths.get(&request.target_node))
                    .cloned()
                else {
                    return;
                };

                self.finish_accessibility_composition(window_id, request.action);
                // Delivering the final edit can dismiss its popup.
                let Some(popup) = self.popups.iter_mut().find(|popup| popup.id() == window_id)
                else {
                    return;
                };
                let update = popup.popup.handle_accessibility_action(&path, &request);
                self.apply_popup_update(window_id, update);
                // A popup that stays open publishes the action's effect even
                // when nothing needed painting, such as a focus change.
                self.sync_popup_accessibility(window_id);
            }
            AccessKitWindowEvent::AccessibilityDeactivated => {
                if let Some(accessibility) = self
                    .popups
                    .iter_mut()
                    .find(|popup| popup.id() == window_id)
                    .and_then(|popup| popup.window_state.accessibility.as_mut())
                {
                    accessibility.active = false;
                    accessibility.node_paths.clear();
                }
            }
        }
    }

    /// Publish the tree of the popup with `window_id` if a screen reader
    /// asked for it.
    pub(crate) fn sync_popup_accessibility(&mut self, window_id: WindowId) {
        let Some(popup) = self.popups.iter_mut().find(|popup| popup.id() == window_id) else {
            return;
        };
        let state = &mut popup.window_state;
        let Some(accessibility) = state.accessibility.as_mut() else {
            return;
        };

        if !accessibility.active {
            return;
        }

        let logical_width = state.size.0 as f32 / state.scale_factor as f32;
        let logical_height = state.size.1 as f32 / state.scale_factor as f32;
        let (tree_update, node_paths) = popup
            .popup
            .accessibility_tree(
                logical_width,
                logical_height,
                PopupAccessibilityInputs {
                    text_input_menu_labels: &self.text_input_menu_labels,
                },
            )
            .into_physical_parts(state.scale_factor);
        accessibility.node_paths = node_paths;
        accessibility.adapter.update_if_active(|| tree_update);
    }
}
