//! Logical keyboard focus for popups whose native backend leaves the owner active.
//!
//! The popup hierarchy chooses the recipient of keyboard and composition events.
//! Publish that same recipient to accessibility and to the owner's input method.
//! Native activation and popup lifetime remain the backend and hierarchy's jobs.

use crate::{
    WindowId, WindowKey,
    platform::{window::popup::OWNER_HOSTS_POPUP_INPUT, windowing::NativeWindowOps},
    runtime::application::{
        Application, PopupState, Runner, content_dispatch, windows::state::HostedPopup,
    },
    widgets::Event,
};

impl<A: Application> Runner<A> {
    /// Publish the final target after any opens, replacements or dismissals.
    /// Called once per membership change. The temporary keys are bounded by
    /// the ordinary windows whose target changed.
    pub(crate) fn sync_hosted_popup_input(&mut self) {
        if !OWNER_HOSTS_POPUP_INPUT {
            return;
        }

        let changes: Vec<_> = self
            .windows
            .iter()
            .filter_map(|(&key, window)| {
                let next = self.topmost_focusable_popup_descendant(window.id());
                (next != window.hosted_popup.map(|p| p.id)).then_some((
                    key,
                    window.hosted_popup,
                    next,
                ))
            })
            .collect();

        for (key, previous, next) in changes {
            let Some(host) = self.windows.get_mut(&key) else {
                continue;
            };
            let modifiers = host.modifiers;
            let owner_modifiers = previous.map_or(modifiers, |p| p.owner_modifiers);
            host.hosted_popup = next.map(|id| HostedPopup {
                id,
                owner_modifiers,
            });

            let focused = host.window.native().has_focus();
            if let Some(accessibility) = host.accessibility.as_mut() {
                accessibility.adapter.set_focus(next.is_none() && focused);
            }

            for popup in self.popups.iter_mut() {
                let id = Some(popup.id());
                if (id == next || id == previous.map(|p| p.id))
                    && let Some(accessibility) = popup.window_state.accessibility.as_mut()
                {
                    accessibility.adapter.set_focus(id == next && focused);
                }
            }

            // No native focus handoff will announce the held keys. Initialize a
            // new recipient with the owner's snapshot, including a parent menu
            // uncovered after the user released a modifier inside its child.
            if let Some(id) = next {
                let update = self.popup_modifiers_changed(id, modifiers);
                self.apply_popup_update(id, update);
            } else if owner_modifiers != modifiers
                && content_dispatch::dispatch_window_event(
                    &mut self.app,
                    key,
                    Event::ModifiersChanged(modifiers),
                )
            {
                self.request_window_redraw(key);
            }

            self.sync_ime_allowed_for(key);
            self.sync_ime_cursor_area_for(key);
        }
    }

    pub(crate) fn hosted_popup(&self, key: WindowKey) -> Option<&PopupState> {
        if !OWNER_HOSTS_POPUP_INPUT {
            return None;
        }
        let target = self.windows.get(&key)?.hosted_popup?.id;
        self.popups.iter().find(|popup| popup.id() == target)
    }

    pub(crate) fn host_for_popup(&self, popup: WindowId) -> Option<WindowKey> {
        self.windows.iter().find_map(|(&key, window)| {
            (window.hosted_popup.is_some_and(|p| p.id == popup)).then_some(key)
        })
    }
}
