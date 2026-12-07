//! Shared click recognition and the focus and hover state of clickable controls.
//!
//! Widgets provide the hit under each button event and handle keyboard and
//! accessibility actions separately. Only this module creates pointer click
//! activations. It does not perform hit testing or interpret drag gestures.

use crate::interaction::events::ElementState;

/// One pending click. A single target can use `()`; a control with multiple
/// targets supplies their identities so a release cannot activate a sibling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Click<T = ()>(Option<T>);

impl<T> Default for Click<T> {
    fn default() -> Self {
        Self(None)
    }
}

/// A completed pointer click. The private payload ensures that callers can
/// only get one by delivering a release that matches an earlier press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Activation<T>(T);

impl<T> Activation<T> {
    pub(crate) fn target(self) -> T {
        self.0
    }
}

pub(crate) struct ClickUpdate<T> {
    pub(crate) changed: bool,
    /// Composite controls also need to consume a release that ends an armed
    /// gesture outside its original target, even though no action ran.
    pub(crate) was_pressed: bool,
    pub(crate) activation: Option<Activation<T>>,
}

impl<T: Eq> Click<T> {
    /// Handle one button's press or release using the target under that event.
    /// A release always consumes the stored press, including a cancelled click.
    pub(crate) fn input(&mut self, state: ElementState, target: Option<T>) -> ClickUpdate<T> {
        let previous = self.0.take();
        let was_pressed = previous.is_some();

        match state {
            ElementState::Pressed => {
                let changed = previous != target;
                self.0 = target;
                ClickUpdate {
                    changed,
                    was_pressed,
                    activation: None,
                }
            }
            ElementState::Released => ClickUpdate {
                changed: was_pressed,
                was_pressed,
                activation: previous
                    .filter(|pressed| Some(pressed) == target.as_ref())
                    .map(Activation),
            },
        }
    }

    pub(crate) fn is_pressed(&self) -> bool {
        self.0.is_some()
    }

    /// Abandon an incomplete gesture when the target loses pointer ownership.
    pub(crate) fn cancel(&mut self) -> bool {
        self.0.take().is_some()
    }
}

/// Hover, press and focus of one press-activated control. A new state is
/// idle: not hovered, pressed or focused.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PressState {
    hovered: bool,
    click: Click,
    focused: bool,
    focus_visible: bool,
}

/// The visual effects and possible activation of a primary button event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PressUpdate {
    pub(crate) changed: bool,
    pub(crate) activation: Option<Activation<()>>,
}

impl PressState {
    pub(crate) fn hovered(self) -> bool {
        self.hovered
    }

    pub(crate) fn pressed(self) -> bool {
        self.click.is_pressed()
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
        let cancelled = self.click.cancel();
        self.set_hover(false) || cancelled
    }

    /// Default input for a primary-click control. Use the event coordinates
    /// for the hit when available so no intervening motion event is required.
    pub(crate) fn primary_button(&mut self, state: ElementState, hovered: bool) -> PressUpdate {
        let result = self.click.input(state, hovered.then_some(()));
        PressUpdate {
            changed: self.set_hover(hovered) || result.changed,
            activation: result.activation,
        }
    }

    /// Abandon a press without activating on release, as keyboard activation
    /// and opening a popup do.
    pub(crate) fn cancel_press(&mut self) {
        self.click.cancel();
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
        let cancelled = self.click.cancel();
        let changed = !self.focused || !self.focus_visible || cancelled;
        self.focused = true;
        self.focus_visible = true;
        changed
    }

    /// Focus left, which also abandons any press; hover stays with the
    /// pointer.
    pub(crate) fn blur(&mut self) -> bool {
        let cancelled = self.click.cancel();
        let changed = self.focused || self.focus_visible || cancelled;
        self.focused = false;
        self.focus_visible = false;
        changed
    }

    /// Paint the hover and shown focus of a composite owner that tracks
    /// them itself, such as a menu grid, without a press. Logical focus is
    /// left alone; the owner keeps it.
    pub(crate) fn mirror(&mut self, hovered: bool, focus_visible: bool) {
        self.hovered = hovered;
        self.focus_visible = focus_visible;
        self.click.cancel();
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

        assert!(state.primary_button(ElementState::Pressed, true).changed);
        assert!(state.pressed());
        assert_eq!(
            state.primary_button(ElementState::Released, true),
            PressUpdate {
                changed: true,
                activation: Some(Activation(())),
            }
        );
        assert!(state.hovered() && !state.pressed());
    }

    #[test]
    fn a_press_released_elsewhere_does_not_activate() {
        let mut state = PressState::default();
        state.primary_button(ElementState::Pressed, true);

        assert_eq!(
            state.primary_button(ElementState::Released, false),
            PressUpdate {
                changed: true,
                activation: None,
            }
        );
        assert!(!state.hovered());
    }

    #[test]
    fn a_press_outside_the_control_starts_no_press() {
        let mut state = PressState::default();

        assert!(!state.primary_button(ElementState::Pressed, false).changed);
        assert!(!state.pressed());
        assert!(
            state
                .primary_button(ElementState::Released, true)
                .activation
                .is_none()
        );
    }

    #[test]
    fn a_cancelled_press_does_not_activate_on_release() {
        let mut state = PressState::default();
        state.primary_button(ElementState::Pressed, true);
        state.cancel_press();

        assert!(
            state
                .primary_button(ElementState::Released, true)
                .activation
                .is_none()
        );
    }

    #[test]
    fn hovering_keeps_a_press_and_leaving_ends_it() {
        let mut state = PressState::default();
        state.primary_button(ElementState::Pressed, true);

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
        state.primary_button(ElementState::Pressed, true);

        assert!(state.focus_visibly());
        assert!(!state.pressed());
    }

    #[test]
    fn blurring_drops_focus_and_any_press_but_keeps_hover() {
        let mut state = PressState::default();
        state.primary_button(ElementState::Pressed, true);
        state.focus_visibly();
        state.primary_button(ElementState::Pressed, true);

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
        state.primary_button(ElementState::Pressed, true);

        state.mirror(false, true);

        assert!(!state.hovered() && !state.pressed() && state.focus_visible());
        assert!(state.focused());
    }

    #[test]
    fn a_composite_click_only_activates_the_target_pressed() {
        let mut click = Click::default();
        assert!(
            click
                .input(ElementState::Pressed, Some("first"))
                .activation
                .is_none()
        );
        let release = click.input(ElementState::Released, Some("second"));
        assert!(release.was_pressed && release.activation.is_none());
        assert!(
            click
                .input(ElementState::Released, Some("first"))
                .activation
                .is_none()
        );

        assert!(
            click
                .input(ElementState::Pressed, Some("second"))
                .activation
                .is_none()
        );
        let picked = click
            .input(ElementState::Released, Some("second"))
            .activation;
        assert_eq!(picked.map(Activation::target), Some("second"));
    }
}
