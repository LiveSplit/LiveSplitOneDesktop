//! Application keyboard activation on Wayland and X11.
//!
//! Both report focus per window, including popup surfaces. Publish a gain
//! before forwarding input. Delay the final loss to the end of the native
//! event batch so transferring focus to a child does not re-grab global keys.
//! Only focus transitions touch the list; unrelated key and frame events do
//! no allocation or OS queries. Window destruction also releases its focus.

use winit::{event::WindowEvent, window::WindowId};

#[derive(Default)]
pub(crate) struct Activation {
    // Normally one entry. Wayland can have different seats focus two surfaces.
    focused: Vec<WindowId>,
    published: bool,
}

impl Activation {
    pub(crate) fn observe(&mut self, window: WindowId, event: &WindowEvent) -> Option<bool> {
        match event {
            WindowEvent::Focused(true) => {
                if !self.focused.contains(&window) {
                    self.focused.push(window);
                }
                self.changed(true)
            }
            WindowEvent::Focused(false) | WindowEvent::Destroyed => {
                self.focused.retain(|id| *id != window);
                None
            }
            _ => None,
        }
    }

    pub(crate) fn finish_batch(&mut self) -> Option<bool> {
        self.changed(!self.focused.is_empty())
    }

    fn changed(&mut self, active: bool) -> Option<bool> {
        (std::mem::replace(&mut self.published, active) != active).then_some(active)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_popup_handoffs_do_not_rearm_global_shortcuts() {
        let mut activation = Activation::default();
        let owner = WindowId::from_raw(1);
        let popup = WindowId::from_raw(2);
        assert_eq!(activation.finish_batch(), None);
        assert_eq!(
            activation.observe(owner, &WindowEvent::Focused(true)),
            Some(true)
        );
        assert_eq!(
            activation.observe(owner, &WindowEvent::Focused(false)),
            None
        );
        assert_eq!(activation.observe(popup, &WindowEvent::Focused(true)), None);
        assert_eq!(activation.finish_batch(), None);

        // The last focused popup can be destroyed without returning focus to
        // its owner. Conversely, a late loss for another seat must be harmless.
        assert_eq!(activation.observe(owner, &WindowEvent::Destroyed), None);
        assert_eq!(activation.finish_batch(), None);
        assert_eq!(activation.observe(popup, &WindowEvent::Destroyed), None);
        assert_eq!(activation.finish_batch(), Some(false));
        assert_eq!(activation.finish_batch(), None);
        assert_eq!(
            activation.observe(owner, &WindowEvent::Focused(true)),
            Some(true)
        );
    }

    #[test]
    fn losing_one_of_two_focused_surfaces_preserves_activation() {
        let mut activation = Activation::default();
        let first = WindowId::from_raw(1);
        let second = WindowId::from_raw(2);
        assert_eq!(
            activation.observe(first, &WindowEvent::Focused(true)),
            Some(true)
        );
        assert_eq!(
            activation.observe(second, &WindowEvent::Focused(true)),
            None
        );
        assert_eq!(
            activation.observe(first, &WindowEvent::Focused(false)),
            None
        );
        assert_eq!(activation.finish_batch(), None);
        assert_eq!(
            activation.observe(second, &WindowEvent::Focused(false)),
            None
        );
        assert_eq!(activation.finish_batch(), Some(false));
    }
}
