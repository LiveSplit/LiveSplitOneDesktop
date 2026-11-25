//! Outside-click observation for X11 override-redirect popups. The window
//! manager may leave focus on the owner after a desktop click. XInput2 then
//! reports the button to winit without sending any window a button event.
//!
//! Match window crossings and button events by XInput2 master
//! pointer, so one seat hovering the application cannot hide another's click.
//! Crossing events only identify the recipient. The runner owns dismissal.

use raw_window_handle::RawDisplayHandle;
use std::collections::HashMap;
use winit::{
    event::{DeviceEvent, DeviceId, ElementState, PointerKind, WindowEvent},
    window::WindowId,
};

#[cfg(target_os = "linux")]
mod subscription;

pub(crate) struct PopupPointer {
    #[cfg(target_os = "linux")]
    subscription: subscription::State,
    targets: HashMap<DeviceId, WindowId>,
}

impl PopupPointer {
    pub(crate) fn for_display(display: RawDisplayHandle) -> Option<Self> {
        matches!(
            display,
            RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_)
        )
        .then(|| Self {
            #[cfg(target_os = "linux")]
            subscription: subscription::State::Idle,
            targets: HashMap::new(),
        })
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn listen(
        &mut self,
        needed: bool,
        event_loop: &dyn winit::event_loop::ActiveEventLoop,
    ) {
        self.subscription.update(needed, event_loop);
    }

    pub(crate) fn observe(&mut self, window: WindowId, event: &WindowEvent) {
        match event {
            WindowEvent::PointerEntered {
                device_id: Some(id),
                kind: PointerKind::Mouse,
                ..
            } => {
                self.targets.insert(*id, window);
            }
            WindowEvent::PointerLeft {
                device_id: Some(id),
                kind: PointerKind::Mouse,
                ..
            } => {
                if self.targets.get(id) == Some(&window) {
                    self.targets.remove(id);
                }
            }
            WindowEvent::Destroyed => self.targets.retain(|_, target| *target != window),
            _ => {}
        }
    }

    /// Report a physical press and the last client window under that pointer.
    /// X11 encodes vertical and horizontal wheel ticks as buttons 4 through 7.
    pub(crate) fn on_press(
        &self,
        device: Option<DeviceId>,
        event: &DeviceEvent,
        report: impl FnOnce(Option<WindowId>),
    ) {
        if let Some(id) = device
            && let DeviceEvent::Button {
                state: ElementState::Pressed,
                button,
                ..
            } = event
            && !(4..=7).contains(button)
        {
            report(self.targets.get(&id).copied());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::dpi::PhysicalPosition;

    #[test]
    fn desktop_presses_are_distinct_from_client_presses_and_wheel_ticks() {
        let mut pointer = PopupPointer {
            #[cfg(target_os = "linux")]
            subscription: subscription::State::Idle,
            targets: HashMap::new(),
        };
        let mouse = DeviceId::from_raw(2);
        let other = DeviceId::from_raw(4);
        let window = WindowId::from_raw(10);
        let entered = WindowEvent::PointerEntered {
            device_id: Some(mouse),
            primary: true,
            position: PhysicalPosition::new(0.0, 0.0),
            kind: PointerKind::Mouse,
        };
        let left = WindowEvent::PointerLeft {
            device_id: Some(mouse),
            primary: true,
            position: None,
            kind: PointerKind::Mouse,
        };
        let press = DeviceEvent::Button {
            button: 1,
            state: ElementState::Pressed,
        };
        let mut hits = Vec::new();

        pointer.observe(window, &entered);
        pointer.on_press(Some(mouse), &press, |target| hits.push(target));
        pointer.on_press(Some(other), &press, |target| hits.push(target));
        pointer.observe(window, &left);
        pointer.on_press(Some(mouse), &press, |target| hits.push(target));

        for event in [
            DeviceEvent::Button {
                button: 1,
                state: ElementState::Released,
            },
            DeviceEvent::Button {
                button: 4,
                state: ElementState::Pressed,
            },
        ] {
            pointer.on_press(Some(mouse), &event, |target| hits.push(target));
        }
        assert_eq!(hits, [Some(window), None, None]);
    }
}
