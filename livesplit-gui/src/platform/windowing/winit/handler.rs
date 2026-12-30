//! The winit event loop driving a backend-neutral [`EventHandler`].
//!
//! [`Adapter`] implements winit's `ApplicationHandler` by translating each
//! callback and window event into the windowing contract and forwarding it.
//! This module owns event admission and translation only: which winit events
//! reach the runner, and in what form. It deliberately does not own routing,
//! focus or window management, which stay in the runner.

use crate::platform::windowing::{
    EventHandler, WindowEvent,
    winit::{
        EventLoop, definition, input, text_drag::Transfers, window::window_id,
        x11_popup_input::PopupPointer,
    },
};
use winit::{
    application::{ApplicationHandler, macos::ApplicationHandlerExtMacOS},
    event::{self, ButtonSource},
    event_loop::ActiveEventLoop,
    window::WindowId,
};

/// winit's application handler for `H`. It owns the handler for the life of
/// the event loop, as winit requires.
pub(crate) struct Adapter<H> {
    #[cfg(target_os = "linux")]
    pub(crate) activation: crate::platform::os::linux::activation::Activation,
    pub(crate) handler: H,
    pub(crate) transfers: Transfers,
    pub(crate) popup_pointer: Option<PopupPointer>,
}

impl<H: EventHandler> ApplicationHandler for Adapter<H> {
    fn macos_handler(&mut self) -> Option<&mut dyn ApplicationHandlerExtMacOS> {
        // winit asks only on macOS, where AppKit reports key bindings.
        Some(self)
    }

    fn resumed(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.handler.resumed(EventLoop::from_winit(event_loop));
    }

    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.handler
            .surfaces_ready(EventLoop::from_winit(event_loop));
    }

    fn suspended(&mut self, _event_loop: &dyn ActiveEventLoop) {
        self.handler.surfaces_lost();
    }

    fn destroy_surfaces(&mut self, _event_loop: &dyn ActiveEventLoop) {
        self.handler.surfaces_lost();
    }

    fn about_to_wait(&mut self, event_loop: &dyn ActiveEventLoop) {
        #[cfg(target_os = "linux")]
        if let Some(active) = self.activation.finish_batch() {
            self.handler.activation_changed(active);
        }
        self.handler
            .about_to_wait(EventLoop::from_winit(event_loop));

        #[cfg(target_os = "linux")]
        if let Some(pointer) = &mut self.popup_pointer {
            pointer.listen(self.handler.has_interactive_popup(), event_loop);
        }
    }

    fn window_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        window: WindowId,
        event: event::WindowEvent,
    ) {
        #[cfg(target_os = "linux")]
        if let Some(active) = self.activation.observe(window, &event) {
            self.handler.activation_changed(active);
        }
        if let Some(pointer) = &mut self.popup_pointer {
            pointer.observe(window, &event);
        }
        if self
            .transfers
            .receive(&mut self.handler, event_loop, window, &event)
        {
            return;
        }
        let moved = matches!(event, event::WindowEvent::PointerMoved { .. });
        window_event(&mut self.handler, event_loop, window, event);
        if moved
            && let Some(source) = self.handler.native_window(window_id(window))
            && let Some(request) = source.take_drag()
        {
            self.transfers.start(event_loop, window, request);
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &dyn ActiveEventLoop,
        device: Option<event::DeviceId>,
        event: event::DeviceEvent,
    ) {
        if let Some(pointer) = &self.popup_pointer {
            pointer.on_press(device, &event, |target| {
                self.handler
                    .dismiss_popups_if_outside(target.map(window_id));
            });
        }
    }

    fn proxy_wake_up(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.handler.wake(EventLoop::from_winit(event_loop));
    }
}

impl<H: EventHandler> ApplicationHandlerExtMacOS for Adapter<H> {
    fn standard_key_binding(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        window: WindowId,
        action: &str,
    ) {
        self.handler
            .key_binding(EventLoop::from_winit(event_loop), window_id(window), action);
    }
}

/// Translate one winit window event and forward it, if the runner acts on it.
/// Desktop tests drive the runner through here with scripted winit events.
pub(crate) fn window_event<H: EventHandler>(
    handler: &mut H,
    event_loop: &dyn ActiveEventLoop,
    window: WindowId,
    event: event::WindowEvent,
) {
    // A timer overlay keeps its native panel type when lowered. Restore ordinary
    // click activation in that state, before content opens a menu or drags it;
    // elevated overlays retain the fullscreen application's activation.
    #[cfg(target_os = "macos")]
    if matches!(
        event,
        event::WindowEvent::PointerButton {
            state: event::ElementState::Pressed,
            ..
        }
    ) && let Some(window) = handler.native_window(window_id(window))
    {
        window.activate_on_pointer_press();
    }

    if let Some(event) = translate(event) {
        handler.window_event(EventLoop::from_winit(event_loop), window_id(window), event);
    }
}

/// The runner's view of a winit window event, or None for events it does not
/// act on.
fn translate(event: event::WindowEvent) -> Option<WindowEvent> {
    Some(match event {
        event::WindowEvent::CloseRequested => WindowEvent::CloseRequested,
        event::WindowEvent::ToplevelActivationChanged(false) => WindowEvent::ToplevelDeactivated,
        event::WindowEvent::Focused(focused) => WindowEvent::Focused(focused),
        event::WindowEvent::SurfaceResized(size) => WindowEvent::Resized(size),
        event::WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
            WindowEvent::ScaleFactorChanged(scale_factor)
        }
        event::WindowEvent::Moved(_) => WindowEvent::Moved,
        event::WindowEvent::Occluded(occluded) => WindowEvent::Occluded(occluded),
        event::WindowEvent::ThemeChanged(theme) => {
            WindowEvent::ThemeChanged(definition::window_theme(theme))
        }
        event::WindowEvent::RedrawRequested => WindowEvent::RedrawRequested,
        event::WindowEvent::PointerMoved { position, .. } => WindowEvent::PointerMoved(position),
        event::WindowEvent::PointerLeft { .. } => WindowEvent::PointerLeft,
        event::WindowEvent::PointerButton {
            state,
            button: ButtonSource::Mouse(button),
            position,
            ..
        } => WindowEvent::MouseInput {
            state: input::element_state(state),
            button: input::mouse_button(button),
            position,
        },
        event::WindowEvent::PointerButton { state, .. } => WindowEvent::OtherPointerButton {
            state: input::element_state(state),
        },
        event::WindowEvent::MouseWheel { delta, phase, .. } => WindowEvent::MouseWheel {
            delta: input::scroll_delta(delta)?,
            phase: input::touch_phase(phase),
            source: input::SCROLL_SOURCE,
        },
        // Winit synthesizes presses/releases for held keys on focus changes on
        // Windows and X11. These reconcile physical key state, not user actions:
        // closing a suggestion popup while a letter is held would otherwise insert
        // it again in the owner. Filter before routing so synthetic Down/Enter/Tab
        // cannot reopen a popup, activate a control or traverse focus either.
        // Modifier state continues through the separate ModifiersChanged event.
        // https://rust-windowing.github.io/winit/winit/event/enum.WindowEvent.html#variant.KeyboardInput
        event::WindowEvent::KeyboardInput {
            is_synthetic: true, ..
        } => return None,
        event::WindowEvent::KeyboardInput { event, .. } => {
            WindowEvent::Keyboard(input::key_event(&event))
        }
        event::WindowEvent::ModifiersChanged(modifiers) => {
            WindowEvent::ModifiersChanged(input::modifiers(modifiers.state()))
        }
        event::WindowEvent::Ime(event) => WindowEvent::Ime(input::ime(event)),
        // Moves of touch contacts and pens are reported as pointer moves,
        // which the GUI treats as hover; the remaining events (file drops,
        // gestures and so on) are not supported.
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use crate::{
        interaction::events::{self as gui_input, Key, KeyLocation, NamedKey},
        platform::windowing::winit::handler::*,
    };
    use std::assert_matches;

    #[test]
    fn toplevel_deactivation_has_a_separate_route_from_keyboard_focus() {
        assert_matches!(
            translate(event::WindowEvent::ToplevelActivationChanged(false)),
            Some(WindowEvent::ToplevelDeactivated)
        );
        assert_matches!(
            translate(event::WindowEvent::ToplevelActivationChanged(true)),
            None
        );
        assert_matches!(
            translate(event::WindowEvent::Focused(false)),
            Some(WindowEvent::Focused(false))
        );
    }
    use winit::keyboard::{self, NativeKeyCode};

    fn character_event(
        text: &str,
        state: event::ElementState,
        repeat: bool,
        synthetic: bool,
    ) -> event::WindowEvent {
        let logical_key = keyboard::Key::Character(text.into());
        let text = (state == event::ElementState::Pressed).then(|| text.into());

        event::WindowEvent::KeyboardInput {
            device_id: None,
            event: event::KeyEvent {
                physical_key: keyboard::PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
                key_without_modifiers: logical_key.clone(),
                logical_key,
                text: text.clone(),
                text_with_all_modifiers: text,
                location: KeyLocation::Standard,
                state,
                repeat,
            },
            is_synthetic: synthetic,
        }
    }

    // The focus-return case observes the portable engine's keyboard editing.
    #[cfg(not(native_text))]
    #[test]
    fn popup_focus_return_inserts_each_character_once_and_preserves_real_repeats() {
        use crate::text::editor::{TextInputField, controller_without_clipboard};

        for text in ["t", "r", " ", "é", "👩‍💻"] {
            let mut controller = controller_without_clipboard();
            let mut fields = [TextInputField::new((), "query".into(), false)];
            fields[0].input.set_caret("query".len(), false);

            // The real press is returned by the popup. Windows/X11 can then report
            // release/press reconciliation while focus moves back to the owner,
            // before the user's actual repeat or release arrives.
            for event in [
                character_event(text, event::ElementState::Pressed, false, false),
                character_event(text, event::ElementState::Released, false, true),
                character_event(text, event::ElementState::Pressed, false, true),
                character_event(text, event::ElementState::Pressed, true, false),
                character_event(text, event::ElementState::Released, false, false),
            ] {
                if let Some(WindowEvent::Keyboard(event)) = translate(event) {
                    controller.handle_keyboard_input(&mut fields, &[], &event);
                }
            }

            assert_eq!(fields[0].input.text(), format!("query{text}{text}"));
        }
    }

    #[test]
    fn presses_of_other_pointer_devices_arrive_without_their_details() {
        let press = |button| event::WindowEvent::PointerButton {
            device_id: None,
            state: event::ElementState::Pressed,
            position: (3.0, 4.0).into(),
            primary: true,
            button,
            is_macos_activation_click: false,
        };

        // A touch or pen press still reaches the modal guard.
        assert_eq!(
            translate(press(ButtonSource::Unknown(0))),
            Some(WindowEvent::OtherPointerButton {
                state: gui_input::ElementState::Pressed,
            })
        );
        assert_matches!(
            translate(press(ButtonSource::Mouse(event::MouseButton::Left))),
            Some(WindowEvent::MouseInput { .. })
        );
    }

    #[test]
    fn focus_keys_never_reach_popup_navigation_or_shortcuts_but_native_events_survive() {
        for key in [
            NamedKey::ArrowDown,
            NamedKey::Enter,
            NamedKey::Tab,
            NamedKey::Backspace,
        ] {
            for state in [event::ElementState::Pressed, event::ElementState::Released] {
                let mut native = character_event("", state, false, false);

                if let event::WindowEvent::KeyboardInput { event, .. } = &mut native {
                    event.logical_key = keyboard::Key::Named(key);
                    event.key_without_modifiers = keyboard::Key::Named(key);
                    event.text = None;
                    event.text_with_all_modifiers = None;
                }

                let mut synthetic = native.clone();

                if let event::WindowEvent::KeyboardInput { is_synthetic, .. } = &mut synthetic {
                    *is_synthetic = true;
                }

                assert_eq!(translate(synthetic), None);

                let Some(WindowEvent::Keyboard(event)) = translate(native) else {
                    panic!("a real {key:?} key event must be delivered");
                };
                assert_eq!(event.logical_key, Key::Named(key));
            }
        }

        // Focus notifications, modifier changes and IME text have their own
        // semantics; admission must preserve those instead of filtering by timing.
        assert_eq!(
            translate(event::WindowEvent::Focused(false)),
            Some(WindowEvent::Focused(false))
        );
        assert_eq!(
            translate(event::WindowEvent::Focused(true)),
            Some(WindowEvent::Focused(true))
        );
        assert_eq!(
            translate(event::WindowEvent::ModifiersChanged(
                keyboard::ModifiersState::CONTROL.into()
            )),
            Some(WindowEvent::ModifiersChanged(
                gui_input::ModifiersState::CONTROL
            ))
        );
        assert_eq!(
            translate(event::WindowEvent::Ime(event::Ime::Commit("文字".into()))),
            Some(WindowEvent::Ime(gui_input::Ime::Commit("文字".into())))
        );
    }
}
