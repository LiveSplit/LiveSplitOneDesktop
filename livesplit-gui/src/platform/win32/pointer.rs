//! Mouse messages to pointer events, and window moves and resizes the user
//! drives with the mouse.
//!
//! This module owns each window's pointer state ([`PointerState`]: whether
//! the pointer is inside, its last position, the button capture and a running
//! system move or resize) and the translation of mouse and wheel messages.
//! Events are reported in physical pixels relative to the drawable area, as
//! the contract requires. Touch and pen input is not translated separately:
//! the backend does not register for touch or pointer messages, so Windows
//! emulates mouse messages for it and a touchscreen acts as a mouse. (winit's
//! backend registered for touch messages, which turned that emulation off,
//! and the runner dropped them.)
//!
//! What the runner does with the events, including starting moves and
//! resizes (`start_system_drag`), is its own policy.

use crate::{
    GuiResult,
    input::{
        ElementState, ModifiersState, MouseButton, MouseScrollDelta, ScrollSource, TouchPhase,
    },
    platform::{
        input::wheel,
        win32::{keyboard::LayoutCache, modifiers},
        windowing::WindowEvent,
    },
    window::ResizeDirection,
};
use dpi::PhysicalPosition;
use std::{
    cell::{Cell, RefCell},
    io, mem,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::ScreenToClient,
    UI::{
        Controls::{HOVER_DEFAULT, WM_MOUSELEAVE},
        Input::KeyboardAndMouse::{
            ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
        },
        WindowsAndMessaging::{
            DefWindowProcW, GetClientRect, GetCursorPos, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT,
            HTCAPTION, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, PostMessageW, WHEEL_DELTA,
            WM_CAPTURECHANGED, WM_EXITSIZEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
            WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCLBUTTONDOWN,
            WM_RBUTTONDOWN, WM_RBUTTONUP, WM_XBUTTONDOWN, WM_XBUTTONUP, XBUTTON1, XBUTTON2,
        },
    },
};

/// Every wheel event's source. Wheel messages do not say which device sent
/// them (precision touchpads send them too), so the wheel policy judges the
/// delta itself, as it does for winit's events.
const SCROLL_SOURCE: ScrollSource = ScrollSource::Unknown;

/// One window's pointer state. Only used on the UI thread.
#[derive(Default)]
pub(crate) struct PointerState {
    /// Whether the pointer is over the drawable area, so that leaving it is
    /// reported once.
    inside: Cell<bool>,
    /// The last reported position, to drop the repeated `WM_MOUSEMOVE`s
    /// Windows sends without the pointer moving (for example after a window
    /// under it changes).
    last_position: Cell<Option<PhysicalPosition<f64>>>,
    /// Buttons held since a press inside the window. While any is held the
    /// window captures the mouse, so a drag that leaves the window still
    /// reports its moves and release.
    captures: Cell<u32>,
    /// Whether a system move or resize started by `start_system_drag` runs.
    dragging: Cell<bool>,
}

/// Translate a mouse message for `hwnd`, reporting events through `deliver`.
/// None leaves the message to Windows' default processing.
///
/// Pointer events carry no modifiers, so a change of the held modifiers since
/// `reported_modifiers` is reported before each of them.
#[expect(
    clippy::too_many_arguments,
    reason = "the message, the window and its states, all needed per message"
)]
pub(crate) fn handle(
    state: &PointerState,
    reported_modifiers: &Cell<ModifiersState>,
    layouts: &RefCell<LayoutCache>,
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    deliver: &dyn Fn(WindowEvent),
) -> Option<LRESULT> {
    let deliver_input = |event| {
        if let Some(change) = modifiers::changed(reported_modifiers, layouts) {
            deliver(change);
        }

        deliver(event);
    };

    match message {
        WM_MOUSEMOVE => {
            moved(state, hwnd, position(lparam), deliver, &deliver_input);
            Some(0)
        }
        WM_MOUSELEAVE => {
            // Windows ends tracking with this message; the next move inside
            // starts it again.
            if state.inside.replace(false) {
                deliver(WindowEvent::PointerLeft);
            }

            state.last_position.set(None);
            Some(0)
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => {
            capture(state, hwnd);
            let button = button(message, wparam)?;
            deliver_input(button_event(ElementState::Pressed, button, lparam));
            Some(button_result(message))
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP => {
            release(state);
            let button = button(message, wparam)?;
            deliver_input(button_event(ElementState::Released, button, lparam));
            Some(button_result(message))
        }
        WM_CAPTURECHANGED => {
            // Another window (or none) took the capture, for example a system
            // move or resize; the buttons held so far no longer hold it. A
            // window that takes the capture again keeps its count.
            if lparam as HWND != hwnd {
                state.captures.set(0);
            }

            Some(0)
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let notches = wheel_notches(wparam);
            let delta = if message == WM_MOUSEWHEEL {
                vertical_delta(notches, wheel::lines_per_notch())
            } else {
                horizontal_delta(notches, wheel::characters_per_notch())
            };

            deliver_input(WindowEvent::MouseWheel {
                delta,
                // Wheel messages have no gesture phases.
                phase: TouchPhase::Moved,
                source: SCROLL_SOURCE,
            });
            Some(0)
        }
        WM_NCLBUTTONDOWN => {
            if wparam == HTCAPTION as usize {
                // A press on the caption (a decorated window's title bar, or
                // a move from `start_system_drag`) enters Windows' modal move
                // loop, which first waits about 500 ms to tell a click from a
                // drag and stalls the application meanwhile. A queued mouse
                // move ends that wait at once; the modal loop consumes it, so
                // content never sees it. Its position must be zero: the loop
                // ignores moves with the press's coordinates. This is winit's
                // workaround, carried over with its observations.
                // SAFETY: Queues a message to this thread's live window.
                unsafe { PostMessageW(hwnd, WM_MOUSEMOVE, 0, 0) };
            }

            // Any move or resize loop runs inside the default processing.
            // SAFETY: Default processing for this thread's own window, with
            // the parameters Windows passed.
            let result = unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };

            // The drag is over, whether a loop ran (and WM_EXITSIZEMOVE
            // reported the release) or not: if the button was released before
            // this press was processed, Windows starts no loop, sends no
            // WM_EXITSIZEMOVE, and the release already reached the window as
            // an ordinary message. Without this, `dragging` would stay set
            // and refuse every later drag.
            state.dragging.set(false);
            Some(result)
        }
        WM_EXITSIZEMOVE => {
            if state.dragging.replace(false) {
                // The move loop consumed the left button's release, so the
                // runner would still consider it held. Report it now, at the
                // pointer's current position.
                post_left_release(hwnd);
            }

            None
        }
        _ => None,
    }
}

/// Start a system move (`direction` None) or resize from the pointer's
/// position, as if the user had pressed on the caption or the given edge.
/// Called while the left button is held; Windows then tracks the pointer
/// until the button is released.
pub(crate) fn start_system_drag(
    state: &PointerState,
    hwnd: HWND,
    direction: Option<ResizeDirection>,
) -> GuiResult<()> {
    // A second request during the same drag would queue another modal loop.
    if state.dragging.replace(true) {
        return Ok(());
    }

    let mut cursor = POINT { x: 0, y: 0 };

    // SAFETY: Reads the cursor position into a local point.
    if unsafe { GetCursorPos(&mut cursor) } == 0 {
        state.dragging.set(false);
        return Err(io::Error::last_os_error().into());
    }

    // The modal loop needs the mouse itself; our capture would keep it from
    // tracking the pointer. Releasing it resets `captures` through
    // WM_CAPTURECHANGED.
    // SAFETY: Releases this thread's capture, if any.
    unsafe { ReleaseCapture() };

    // Posted rather than sent, so the modal loop runs after the handler's
    // callback returns, not inside it, where every event it reports would
    // have to wait until the user releases the button.
    // SAFETY: Queues a message to this thread's live window.
    let posted = unsafe {
        PostMessageW(
            hwnd,
            WM_NCLBUTTONDOWN,
            hit_test(direction) as WPARAM,
            pack_point(cursor.x, cursor.y),
        )
    } != 0;

    if !posted {
        state.dragging.set(false);
        return Err(io::Error::last_os_error().into());
    }

    Ok(())
}

/// Report a move to `position`: leaving through `deliver`, the move itself
/// through `deliver_input`.
fn moved(
    state: &PointerState,
    hwnd: HWND,
    position: PhysicalPosition<f64>,
    deliver: &dyn Fn(WindowEvent),
    deliver_input: &dyn Fn(WindowEvent),
) {
    let inside = in_client_area(hwnd, position);

    if inside && !state.inside.replace(true) {
        // Ask for WM_MOUSELEAVE when the pointer leaves the window. Windows
        // cancels the request once it sends that message, so every entry
        // asks again.
        let mut track = TRACKMOUSEEVENT {
            cbSize: mem::size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            dwHoverTime: HOVER_DEFAULT,
        };

        // SAFETY: `track` describes this thread's live window. A failure
        // only loses the leave notification, which the next move outside a
        // captured window reports instead.
        unsafe { TrackMouseEvent(&mut track) };
    } else if !inside && state.inside.replace(false) {
        // Only possible while the mouse is captured; uncaptured moves come
        // from inside the window.
        deliver(WindowEvent::PointerLeft);
    }

    if state.last_position.replace(Some(position)) != Some(position) {
        deliver_input(WindowEvent::PointerMoved(position));
    }
}

fn capture(state: &PointerState, hwnd: HWND) {
    if state.captures.get() == 0 {
        // SAFETY: Captures the mouse for this thread's live window.
        unsafe { SetCapture(hwnd) };
    }

    state.captures.set(state.captures.get() + 1);
}

fn release(state: &PointerState) {
    let held = state.captures.get().saturating_sub(1);
    state.captures.set(held);

    if held == 0 {
        // SAFETY: Releases this thread's capture, if any. The resulting
        // WM_CAPTURECHANGED finds the count already at zero.
        unsafe { ReleaseCapture() };
    }
}

fn post_left_release(hwnd: HWND) {
    let mut cursor = POINT { x: 0, y: 0 };

    // SAFETY: Reads the cursor and converts it for this live window, both
    // into the local point. On failure, the release is reported at the
    // window's origin, which only matters for its position.
    unsafe {
        GetCursorPos(&mut cursor);
        ScreenToClient(hwnd, &mut cursor);
    }

    // SAFETY: Queues a message to this thread's live window.
    unsafe { PostMessageW(hwnd, WM_LBUTTONUP, 0, pack_point(cursor.x, cursor.y)) };
}

fn button_event(state: ElementState, button: MouseButton, lparam: LPARAM) -> WindowEvent {
    WindowEvent::MouseInput {
        state,
        button,
        position: position(lparam),
    }
}

/// The button of a button message. None for an extra button Windows does
/// not define, which the default processing then handles.
fn button(message: u32, wparam: WPARAM) -> Option<MouseButton> {
    match message {
        WM_LBUTTONDOWN | WM_LBUTTONUP => Some(MouseButton::Left),
        WM_RBUTTONDOWN | WM_RBUTTONUP => Some(MouseButton::Right),
        WM_MBUTTONDOWN | WM_MBUTTONUP => Some(MouseButton::Middle),
        _ => match high_word(wparam) {
            XBUTTON1 => Some(MouseButton::Back),
            XBUTTON2 => Some(MouseButton::Forward),
            _ => None,
        },
    }
}

/// What a handled button message returns: the extra-button messages must
/// return TRUE, the others zero.
fn button_result(message: u32) -> LRESULT {
    LRESULT::from(matches!(message, WM_XBUTTONDOWN | WM_XBUTTONUP))
}

/// The pointer position a mouse message carries: signed client coordinates
/// in the low and high words (negative while a captured drag is left or
/// above the window).
fn position(lparam: LPARAM) -> PhysicalPosition<f64> {
    let x = (lparam & 0xFFFF) as u16 as i16;
    let y = ((lparam >> 16) & 0xFFFF) as u16 as i16;
    PhysicalPosition::new(f64::from(x), f64::from(y))
}

/// `x` and `y` packed as a mouse message's coordinates.
fn pack_point(x: i32, y: i32) -> LPARAM {
    let x = x as i16 as u16 as LPARAM;
    let y = y as i16 as u16 as LPARAM;
    (y << 16) | x
}

fn high_word(value: WPARAM) -> u16 {
    ((value >> 16) & 0xFFFF) as u16
}

fn in_client_area(hwnd: HWND, position: PhysicalPosition<f64>) -> bool {
    let mut client = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };

    // SAFETY: Queries this live window into a local rectangle.
    if unsafe { GetClientRect(hwnd, &mut client) } == 0 {
        return false;
    }

    (f64::from(client.left)..f64::from(client.right)).contains(&position.x)
        && (f64::from(client.top)..f64::from(client.bottom)).contains(&position.y)
}

/// The wheel rotation a wheel message carries, in notches. Precision devices
/// report fractions of a notch.
fn wheel_notches(wparam: WPARAM) -> f32 {
    f32::from(high_word(wparam) as i16) / WHEEL_DELTA as f32
}

/// A vertical wheel delta in lines. Windows reports rotation away from the
/// user as positive, which reveals content above, as positive line deltas do.
fn vertical_delta(notches: f32, lines_per_notch: f32) -> MouseScrollDelta {
    MouseScrollDelta::LineDelta(0.0, notches * lines_per_notch)
}

/// A horizontal wheel delta in characters. Windows reports tilting right as
/// positive, which reveals content to the right, the opposite of positive
/// line deltas, so the sign flips (as in winit; see
/// https://github.com/rust-windowing/winit/pull/2105).
fn horizontal_delta(notches: f32, characters_per_notch: f32) -> MouseScrollDelta {
    MouseScrollDelta::LineDelta(-notches * characters_per_notch, 0.0)
}

/// The hit-test code whose press starts the system move (None) or resize.
fn hit_test(direction: Option<ResizeDirection>) -> u32 {
    match direction {
        None => HTCAPTION,
        Some(ResizeDirection::East) => HTRIGHT,
        Some(ResizeDirection::North) => HTTOP,
        Some(ResizeDirection::NorthEast) => HTTOPRIGHT,
        Some(ResizeDirection::NorthWest) => HTTOPLEFT,
        Some(ResizeDirection::South) => HTBOTTOM,
        Some(ResizeDirection::SouthEast) => HTBOTTOMRIGHT,
        Some(ResizeDirection::SouthWest) => HTBOTTOMLEFT,
        Some(ResizeDirection::West) => HTLEFT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_are_signed_client_coordinates() {
        assert_eq!(
            position(pack_point(10, 20)),
            PhysicalPosition::new(10.0, 20.0)
        );
        assert_eq!(
            position(pack_point(-5, -300)),
            PhysicalPosition::new(-5.0, -300.0)
        );
        // Only the low 32 bits carry the point.
        assert_eq!(
            position(pack_point(7, 8) | (1 << 40)),
            PhysicalPosition::new(7.0, 8.0)
        );
    }

    #[test]
    fn buttons_follow_their_messages() {
        assert_eq!(button(WM_LBUTTONDOWN, 0), Some(MouseButton::Left));
        assert_eq!(button(WM_RBUTTONUP, 0), Some(MouseButton::Right));
        assert_eq!(button(WM_MBUTTONDOWN, 0), Some(MouseButton::Middle));

        let extra = |button| (button as WPARAM) << 16;
        assert_eq!(
            button(WM_XBUTTONDOWN, extra(XBUTTON1)),
            Some(MouseButton::Back)
        );
        assert_eq!(
            button(WM_XBUTTONUP, extra(XBUTTON2)),
            Some(MouseButton::Forward)
        );
        assert_eq!(button(WM_XBUTTONDOWN, extra(3)), None);

        assert_eq!(button_result(WM_XBUTTONUP), 1);
        assert_eq!(button_result(WM_LBUTTONUP), 0);
    }

    #[test]
    fn wheel_deltas_scale_notches_and_flip_horizontal_tilt() {
        let raw = |delta: i16| (delta as u16 as WPARAM) << 16;

        // One notch away from the user scrolls up three lines.
        assert_eq!(wheel_notches(raw(120)), 1.0);
        assert_eq!(
            vertical_delta(wheel_notches(raw(120)), 3.0),
            MouseScrollDelta::LineDelta(0.0, 3.0)
        );
        assert_eq!(
            vertical_delta(wheel_notches(raw(-240)), 3.0),
            MouseScrollDelta::LineDelta(0.0, -6.0)
        );
        // A precision touchpad's small step stays a fraction.
        assert_eq!(wheel_notches(raw(30)), 0.25);
        // Tilting right reveals content to the right.
        assert_eq!(
            horizontal_delta(wheel_notches(raw(120)), 3.0),
            MouseScrollDelta::LineDelta(-3.0, 0.0)
        );
    }

    #[test]
    fn drags_press_on_the_matching_frame_part() {
        assert_eq!(hit_test(None), HTCAPTION);
        assert_eq!(hit_test(Some(ResizeDirection::West)), HTLEFT);
        assert_eq!(hit_test(Some(ResizeDirection::SouthEast)), HTBOTTOMRIGHT);
    }
}
