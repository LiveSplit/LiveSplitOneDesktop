//! Logical keyboard focus for popups whose native backend leaves the owner active.
//!
//! The popup hierarchy chooses the recipient of keyboard and composition events.
//! Publish that same recipient to accessibility and to the owner's input method.
//! Native activation and popup lifetime remain the backend and hierarchy's jobs.

use crate::{
    ImeCursorArea, WindowId, WindowKey,
    graphics::Point,
    interaction::events::ImeHint,
    platform::{window::popup::OWNER_HOSTS_POPUP_INPUT, windowing::NativeWindowOps},
    runtime::application::{
        Application, PopupState, Runner, WindowState, content_dispatch, windows::state::HostedPopup,
    },
    widgets::Event,
};
use dpi::PhysicalPosition;

impl<A: Application> Runner<A> {
    /// Publish the final target after any opens, replacements or dismissals.
    /// The empty check costs one flag read on unchanged Windows frames. The
    /// temporary keys are bounded by the ordinary windows whose target changed.
    pub(crate) fn sync_hosted_popup_input(&mut self) {
        if !OWNER_HOSTS_POPUP_INPUT || !self.popups.take_membership_change() {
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

            // Two text editors may both allow IME. End the old session before
            // publishing the new caret, even when permission alone is identical.
            host.sync_ime_allowed(false, ImeHint::NONE);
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

/// IMM positions candidates relative to the HWND that receives composition.
/// Translate through physical screen coordinates because the popup can flip to
/// another monitor with a different DPI, or above/left of the owner's client.
pub(crate) fn caret_in_host(
    area: ImeCursorArea,
    popup: &WindowState,
    host: &WindowState,
) -> ImeCursorArea {
    translate_caret(
        area,
        popup.window.surface_screen_position(),
        popup.scale_factor,
        host.window.surface_screen_position(),
        host.scale_factor,
    )
}

fn translate_caret(
    mut area: ImeCursorArea,
    popup: PhysicalPosition<i32>,
    popup_scale: f64,
    host: PhysicalPosition<i32>,
    host_scale: f64,
) -> ImeCursorArea {
    let translate = |p: f32, origin: i32, host_origin: i32| {
        ((f64::from(origin) - f64::from(host_origin) + f64::from(p) * popup_scale) / host_scale)
            as f32
    };
    area.position = Point::new(
        translate(area.position.x, popup.x, host.x),
        translate(area.position.y, popup.y, host.y),
    );
    let ratio = (popup_scale / host_scale) as f32;
    area.size = (area.size.0 * ratio, area.size.1 * ratio);
    area
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_popup_caret_uses_the_focused_hosts_origin_and_dpi() {
        let area = ImeCursorArea {
            position: Point::new(12.0, 30.0),
            size: (2.0, 16.0),
            hint: ImeHint::NONE,
            surrounding: None,
        };
        let area = translate_caret(
            area,
            PhysicalPosition::new(-200, 50),
            1.5,
            PhysicalPosition::new(100, 175),
            2.0,
        );
        assert_eq!(area.position, Point::new(-141.0, -40.0));
        assert_eq!(area.size, (1.5, 12.0));
    }
}
