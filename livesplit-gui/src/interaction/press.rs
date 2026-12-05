//! The pointer and focus state of a control activated by a press and release.
//!
//! Buttons, links and similar controls each tracked the same four flags:
//! whether the pointer is over them, whether a primary press began on them,
//! whether they have logical focus and whether that focus is shown. They
//! changed them in the same combinations in every event handler, so a fix to
//! one control's transitions was easily missed in another. `PressState` owns
//! those combinations; every transition reports whether anything changed, so
//! callers redraw only for visible changes.
//!
//! It does not own hit testing, enabled state or activation policy: callers
//! decide whether the pointer is over them, reset the state while disabled and
//! decide whether a release or a press activates them.

/// Hover, press and focus of one press-activated control. A new state is
/// idle: not hovered, pressed or focused.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PressState {
    hovered: bool,
    pressed: bool,
    focused: bool,
    focus_visible: bool,
}

/// What a primary release did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Release {
    pub(crate) changed: bool,
    /// The press began on the control and was released over it, which is
    /// what activates a control on release.
    pub(crate) activated: bool,
}

impl PressState {
    pub(crate) fn hovered(self) -> bool {
        self.hovered
    }

    pub(crate) fn pressed(self) -> bool {
        self.pressed
    }

    /// Logical focus: keyboard activation and the accessibility focus follow
    /// it, whether or not it is shown.
    pub(crate) fn focused(self) -> bool {
        self.focused
    }

    /// Whether focus is shown, as it is after keyboard or accessibility
    /// focus but not after a click.
    pub(crate) fn focus_visible(self) -> bool {
        self.focus_visible
    }

    /// Return to idle, as a disabled control must be.
    pub(crate) fn reset(&mut self) -> bool {
        let changed = *self != Self::default();
        *self = Self::default();
        changed
    }

    /// Follow the pointer, keeping a press that began here.
    pub(crate) fn set_hover(&mut self, hovered: bool) -> bool {
        let changed = self.hovered != hovered;
        self.hovered = hovered;
        changed
    }

    /// The pointer left the window, so it neither hovers nor presses.
    pub(crate) fn pointer_left(&mut self) -> bool {
        let changed = self.hovered || self.pressed;
        self.hovered = false;
        self.pressed = false;
        changed
    }

    /// A primary press, which only starts a press when it is over the
    /// control.
    pub(crate) fn press(&mut self, hovered: bool) -> bool {
        let changed = self.hovered != hovered || self.pressed != hovered;
        self.hovered = hovered;
        self.pressed = hovered;
        changed
    }

    /// A primary release, which ends any press.
    pub(crate) fn release(&mut self, hovered: bool) -> Release {
        let release = Release {
            changed: self.hovered != hovered || self.pressed,
            activated: self.pressed && hovered,
        };
        self.hovered = hovered;
        self.pressed = false;
        release
    }

    /// Abandon a press without activating on release, as keyboard activation
    /// and opening a popup do.
    pub(crate) fn cancel_press(&mut self) {
        self.pressed = false;
    }

    /// Take or leave logical focus without showing it, as a click focuses a
    /// control. A press is kept either way.
    pub(crate) fn set_hidden_focus(&mut self, focused: bool) -> bool {
        let changed = self.focused != focused || self.focus_visible;
        self.focused = focused;
        self.focus_visible = false;
        changed
    }

    /// Focus moved here by keyboard or assistive technology, which shows
    /// it. Any press is abandoned.
    pub(crate) fn focus_visibly(&mut self) -> bool {
        let changed = !self.focused || !self.focus_visible || self.pressed;
        self.focused = true;
        self.focus_visible = true;
        self.pressed = false;
        changed
    }

    /// Focus left, which also abandons any press; hover stays with the
    /// pointer.
    pub(crate) fn blur(&mut self) -> bool {
        let changed = self.focused || self.focus_visible || self.pressed;
        self.focused = false;
        self.focus_visible = false;
        self.pressed = false;
        changed
    }

    /// Paint the hover and shown focus of a composite owner that tracks
    /// them itself, such as a menu grid, without a press. Logical focus is
    /// left alone; the owner keeps it.
    pub(crate) fn mirror(&mut self, hovered: bool, focus_visible: bool) {
        self.hovered = hovered;
        self.focus_visible = focus_visible;
        self.pressed = false;
    }
}

#[cfg(test)]
mod tests {
    //! Each transition's effect on the four flags and the change it
    //! reports, without a control around it.

    use super::*;

    #[test]
    fn a_press_released_over_the_control_activates_it() {
        let mut state = PressState::default();

        assert!(state.press(true));
        assert!(state.pressed());
        assert_eq!(
            state.release(true),
            Release {
                changed: true,
                activated: true,
            }
        );
        assert!(state.hovered() && !state.pressed());
    }

    #[test]
    fn a_press_released_elsewhere_does_not_activate() {
        let mut state = PressState::default();
        state.press(true);

        assert_eq!(
            state.release(false),
            Release {
                changed: true,
                activated: false,
            }
        );
        assert!(!state.hovered());
    }

    #[test]
    fn a_press_outside_the_control_starts_no_press() {
        let mut state = PressState::default();

        assert!(!state.press(false));
        assert!(!state.pressed());
        assert!(!state.release(true).activated);
    }

    #[test]
    fn a_cancelled_press_does_not_activate_on_release() {
        let mut state = PressState::default();
        state.press(true);
        state.cancel_press();

        assert!(!state.release(true).activated);
    }

    #[test]
    fn hovering_keeps_a_press_and_leaving_ends_it() {
        let mut state = PressState::default();
        state.press(true);

        assert!(state.set_hover(false));
        assert!(state.pressed());
        assert!(!state.set_hover(false));
        assert!(state.pointer_left());
        assert!(!state.pressed());
        assert!(!state.pointer_left());
    }

    #[test]
    fn click_focus_is_hidden_and_keyboard_focus_is_shown() {
        let mut state = PressState::default();

        assert!(state.set_hidden_focus(true));
        assert!(state.focused() && !state.focus_visible());
        assert!(!state.set_hidden_focus(true));
        assert!(state.focus_visibly());
        assert!(state.focused() && state.focus_visible());
        assert!(!state.focus_visibly());
    }

    #[test]
    fn showing_focus_again_reports_the_press_it_abandons() {
        let mut state = PressState::default();
        state.focus_visibly();
        state.press(true);

        assert!(state.focus_visibly());
        assert!(!state.pressed());
    }

    #[test]
    fn blurring_drops_focus_and_any_press_but_keeps_hover() {
        let mut state = PressState::default();
        state.press(true);
        state.focus_visibly();
        state.press(true);

        assert!(state.blur());
        assert!(!state.focused() && !state.focus_visible() && !state.pressed());
        assert!(state.hovered());
        assert!(!state.blur());
    }

    #[test]
    fn resetting_reports_whether_anything_was_set() {
        let mut state = PressState::default();
        assert!(!state.reset());

        state.set_hidden_focus(true);
        assert!(state.reset());
        assert_eq!(state, PressState::default());
    }

    #[test]
    fn mirroring_paints_an_owner_s_hover_and_focus_without_a_press() {
        let mut state = PressState::default();
        state.set_hidden_focus(true);
        state.press(true);

        state.mirror(false, true);

        assert!(!state.hovered() && !state.pressed() && state.focus_visible());
        assert!(state.focused());
    }
}
