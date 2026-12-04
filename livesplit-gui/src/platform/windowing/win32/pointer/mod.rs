//! Mouse messages to pointer events, and window moves and resizes the user
//! drives with the mouse.
//!
//! This module owns each window's pointer state ([`PointerState`]: whether
//! the pointer is inside, its last position, the button capture and a running
//! system move or resize) and the translation of mouse and wheel messages.
//! Events are reported in physical pixels relative to the drawable area, as
//! the contract requires. Touch and pen input is not translated separately:
//! the backend leaves the pointer messages Windows sends for them
//! (`WM_POINTER*`) to the default processing, which turns them into mouse
//! messages, so a touchscreen acts as a mouse. (winit's backend handled
//! those pointer messages itself, which keeps Windows from turning them into
//! mouse messages, and the runner dropped the touch events it reported.)
//!
//! What the runner does with the events, including starting moves and
//! resizes (`start_system_drag`), is its own policy.

pub(crate) mod cursor;
pub(crate) mod touchpad;
pub(crate) mod wheel;

use crate::{
    GuiResult, diagnostics,
    host::window::ResizeDirection,
    interaction::events::{
        ElementState, ModifiersState, MouseButton, MouseScrollDelta, ScrollSource, TouchPhase,
    },
    platform::windowing::{
        WindowEvent,
        win32::keyboard::{LayoutCache, modifiers},
    },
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
            WM_CAPTURECHANGED, WM_ENTERSIZEMOVE, WM_EXITSIZEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP,
            WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL,
            WM_NCLBUTTONDOWN, WM_NCMBUTTONDOWN, WM_NCRBUTTONDOWN, WM_NCXBUTTONDOWN, WM_RBUTTONDOWN,
            WM_RBUTTONUP, WM_XBUTTONDOWN, WM_XBUTTONUP, XBUTTON1, XBUTTON2,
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
    /// Buttons pressed inside the window whose release it still expects.
    /// While any is held the window captures the mouse, so a drag that leaves
    /// the window still reports its moves and release.
    held: Cell<HeldButtons>,
    /// Whether a system move or resize started by `start_system_drag` runs.
    dragging: Cell<bool>,
    /// Whether Windows entered its modal move or resize loop since the last
    /// caption press, which tells whether that loop consumed the mouse move
    /// queued to start it quickly.
    move_loop_entered: Cell<bool>,
    /// Whether the mouse move queued to start a move loop quickly is still
    /// queued because no loop ran to consume it. It is the next move the
    /// window receives (posted messages come before the moves Windows
    /// generates from mouse input), and is dropped there.
    ///
    /// Removing it from the queue right away instead (`PeekMessageW`) is not
    /// reliable: peeking dispatches messages sent from other threads, whose
    /// handling may run another move loop that consumes the queued move, so
    /// the removal would take a genuine move instead.
    escaped_quick_start: Cell<bool>,
    /// Whether Windows' modal move or resize loop runs now, between
    /// `WM_ENTERSIZEMOVE` and `WM_EXITSIZEMOVE`.
    in_move_loop: Cell<bool>,
}

impl PointerState {
    /// Whether the user is moving or resizing the window with the mouse right
    /// now, in Windows' modal loop.
    pub(crate) fn in_move_loop(&self) -> bool {
        self.in_move_loop.get()
    }
}

/// A set of mouse buttons, one bit each.
///
/// The buttons are tracked by identity rather than counted: a release whose
/// press this window never saw (the button was pressed over another window,
/// then the pointer entered this one) must not end the capture that a button
/// pressed here still needs. winit's backend counts, and has that gap.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct HeldButtons(u8);

impl HeldButtons {
    fn bit(button: MouseButton) -> u8 {
        match button {
            MouseButton::Left => 1 << 0,
            MouseButton::Right => 1 << 1,
            MouseButton::Middle => 1 << 2,
            MouseButton::Back => 1 << 3,
            MouseButton::Forward => 1 << 4,
            // Windows defines no other buttons (see `button`).
            MouseButton::Other(_) => 0,
        }
    }

    /// Add `button`; true if it is the first held button, which starts the
    /// capture.
    fn press(&mut self, button: MouseButton) -> bool {
        let was_empty = self.0 == 0;
        self.0 |= Self::bit(button);
        was_empty && self.0 != 0
    }

    /// Remove `button`; true if it was held and was the last, which ends the
    /// capture.
    fn release(&mut self, button: MouseButton) -> bool {
        let bit = Self::bit(button);

        if self.0 & bit == 0 {
            return false;
        }

        self.0 &= !bit;
        self.0 == 0
    }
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
            // The queued move is the first one after its press and carries
            // no buttons and the drawable area's corner. Anything else means
            // it was consumed after all, and this move is genuine.
            if state.escaped_quick_start.replace(false) && wparam == 0 && lparam == 0 {
                return Some(0);
            }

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
            let button = button(message, wparam)?;
            capture(state, hwnd, button);
            deliver_input(button_event(ElementState::Pressed, button, lparam));
            Some(button_result(message))
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP => {
            let button = button(message, wparam)?;
            release(state, button);
            deliver_input(button_event(ElementState::Released, button, lparam));
            Some(button_result(message))
        }
        WM_CAPTURECHANGED => {
            // Another window (or none) took the capture, for example a system
            // move or resize; the buttons held so far no longer hold it. A
            // window that takes the capture again keeps its buttons.
            //
            // No releases are reported for those buttons, as in winit. When
            // another window takes the capture without a system drag (the
            // system menu, another application), their releases go to that
            // window, and content may keep a drag running until the next
            // press. A release made up here would be worse: reported at the
            // last position, it would complete a click on whatever control
            // the pointer was over, which the user did not make.
            if lparam as HWND != hwnd {
                state.held.set(HeldButtons::default());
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
        WM_NCRBUTTONDOWN | WM_NCMBUTTONDOWN | WM_NCXBUTTONDOWN => {
            deliver(WindowEvent::FramePressed);
            None
        }
        WM_NCLBUTTONDOWN => {
            // Nonactivating popups keep the owner focused. Its frame press
            // dismisses them before DefWindowProc enters a modal resize or move.
            deliver(WindowEvent::FramePressed);
            Some(left_frame_pressed(state, hwnd, wparam, lparam))
        }
        WM_ENTERSIZEMOVE => {
            state.move_loop_entered.set(true);
            state.in_move_loop.set(true);
            None
        }
        WM_EXITSIZEMOVE => {
            move_loop_exited(state, hwnd, &deliver_input);
            None
        }
        _ => None,
    }
}

/// The default processing of a left press on the frame, around which a
/// press on the caption is made to start its move loop without delay.
fn left_frame_pressed(state: &PointerState, hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    state.move_loop_entered.set(false);

    // A press on the caption (a decorated window's title bar, or a
    // move from `start_system_drag`) enters Windows' modal move loop,
    // which first waits about 500 ms to tell a click from a drag and
    // stalls the application meanwhile. A queued mouse move ends that
    // wait at once; the modal loop consumes it, so content never sees
    // it. Its position must be zero: the loop ignores moves with the
    // press's coordinates. This is winit's workaround, carried over
    // with its observations.
    let quick_start_queued = wparam == HTCAPTION as usize && {
        // SAFETY: Queues a message to this thread's live window.
        unsafe { PostMessageW(hwnd, WM_MOUSEMOVE, 0, 0) != 0 }
    };

    // Any move or resize loop runs inside the default processing.
    // SAFETY: Default processing for this thread's own window, with
    // the parameters Windows passed.
    let result = unsafe { DefWindowProcW(hwnd, WM_NCLBUTTONDOWN, wparam, lparam) };

    // Without a loop (the button was released before this press was
    // processed), nothing consumed the queued move, and dispatching
    // it would report a move to the drawable area's corner that the
    // pointer never made. winit has that gap.
    state
        .escaped_quick_start
        .set(quick_start_queued && !state.move_loop_entered.get());

    // The drag is over, whether a loop ran (and WM_EXITSIZEMOVE
    // reported the release) or not: if the button was released before
    // this press was processed, Windows starts no loop, sends no
    // WM_EXITSIZEMOVE, and the release already reached the window as
    // an ordinary message. Without this, `dragging` would stay set
    // and refuse every later drag.
    state.dragging.set(false);

    result
}

/// Windows' modal move or resize loop ended. A drag started by
/// `start_system_drag` gets the release that the loop consumed.
fn move_loop_exited(state: &PointerState, hwnd: HWND, deliver_input: &dyn Fn(WindowEvent)) {
    state.in_move_loop.set(false);

    if state.dragging.replace(false) {
        // The move loop consumed the left button's release, so the
        // runner would still consider it held. Report it now, at the
        // pointer's current position.
        let release = left_release(hwnd);

        // Posted, so it arrives after the loop has ended and Windows
        // has finished the move. If it cannot be queued, report it
        // right away instead: early is better than never, which
        // would leave the button held in the runner.
        // SAFETY: Queues a message to this thread's live window.
        if unsafe { PostMessageW(hwnd, WM_LBUTTONUP, 0, release) } == 0 {
            diagnostics::report(format_args!(
                "[pointer] Cannot queue the release after a window drag: {}",
                io::Error::last_os_error()
            ));
            deliver_input(button_event(
                ElementState::Released,
                MouseButton::Left,
                release,
            ));
        }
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
    // tracking the pointer. Releasing it forgets the held buttons through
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
        // captured window reports instead, so it is reported and handling
        // goes on.
        if unsafe { TrackMouseEvent(&mut track) } == 0 {
            diagnostics::report(format_args!(
                "[pointer] Cannot track the pointer leaving a window: {}",
                io::Error::last_os_error()
            ));
        }
    } else if !inside && state.inside.replace(false) {
        // Only possible while the mouse is captured; uncaptured moves come
        // from inside the window.
        deliver(WindowEvent::PointerLeft);
    }

    if state.last_position.replace(Some(position)) != Some(position) {
        deliver_input(WindowEvent::PointerMoved(position));
    }
}

fn capture(state: &PointerState, hwnd: HWND, button: MouseButton) {
    let mut held = state.held.get();

    if held.press(button) {
        // SAFETY: Captures the mouse for this thread's live window.
        unsafe { SetCapture(hwnd) };
    }

    state.held.set(held);
}

fn release(state: &PointerState, button: MouseButton) {
    let mut held = state.held.get();
    let last = held.release(button);
    state.held.set(held);

    if last {
        // SAFETY: Releases this thread's capture, if any. The resulting
        // WM_CAPTURECHANGED finds no buttons held already.
        unsafe { ReleaseCapture() };
    }
}

/// The coordinates of a left-button release at the pointer's position.
fn left_release(hwnd: HWND) -> LPARAM {
    let mut cursor = POINT { x: 0, y: 0 };

    // SAFETY: Reads the cursor and converts it for this live window, both
    // into the local point. On failure, the release is reported at the
    // window's origin, which only matters for its position.
    unsafe {
        GetCursorPos(&mut cursor);
        ScreenToClient(hwnd, &mut cursor);
    }

    pack_point(cursor.x, cursor.y)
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
fn wheel_notches(wparam: WPARAM) -> f64 {
    f64::from(high_word(wparam) as i16) / f64::from(WHEEL_DELTA)
}

/// A vertical wheel delta in lines. Windows reports rotation away from the
/// user as positive, which reveals content above, as positive line deltas do.
fn vertical_delta(notches: f64, lines_per_notch: f32) -> MouseScrollDelta {
    // A zero preference disables this axis for discrete controls as well.
    let steps = if lines_per_notch == 0.0 { 0.0 } else { notches };
    MouseScrollDelta::LineDelta {
        lines: (0.0, notches as f32 * lines_per_notch),
        steps: (0.0, steps),
    }
}

/// A horizontal wheel delta in characters. Windows reports tilting right as
/// positive, which reveals content to the right, the opposite of positive
/// line deltas, so the sign flips (as in winit; see
/// https://github.com/rust-windowing/winit/pull/2105).
fn horizontal_delta(notches: f64, characters_per_notch: f32) -> MouseScrollDelta {
    let steps = if characters_per_notch == 0.0 {
        0.0
    } else {
        -notches
    };
    MouseScrollDelta::LineDelta {
        lines: (-notches as f32 * characters_per_notch, 0.0),
        steps: (steps, 0.0),
    }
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
    use std::ptr;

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
            MouseScrollDelta::LineDelta {
                lines: (0.0, 3.0),
                steps: (0.0, 1.0)
            }
        );
        assert_eq!(
            vertical_delta(wheel_notches(raw(-240)), 3.0),
            MouseScrollDelta::LineDelta {
                lines: (0.0, -6.0),
                steps: (0.0, -2.0)
            }
        );
        // A precision touchpad's small step stays a fraction.
        assert_eq!(wheel_notches(raw(30)), 0.25);
        assert_eq!(
            vertical_delta(wheel_notches(raw(30)), 4.0),
            MouseScrollDelta::LineDelta {
                lines: (0.0, 1.0),
                steps: (0.0, 0.25)
            }
        );
        assert_eq!(
            vertical_delta(1.0, 0.0),
            MouseScrollDelta::wheel_steps(0.0, 0.0)
        );
        assert_eq!(
            horizontal_delta(1.0, 0.0),
            MouseScrollDelta::wheel_steps(0.0, 0.0)
        );
        // Tilting right reveals content to the right.
        assert_eq!(
            horizontal_delta(wheel_notches(raw(120)), 3.0),
            MouseScrollDelta::LineDelta {
                lines: (-3.0, 0.0),
                steps: (-1.0, 0.0)
            }
        );
    }

    #[test]
    fn only_releases_of_buttons_pressed_here_end_the_capture() {
        let mut held = HeldButtons::default();

        // The first press captures; further presses keep it.
        assert!(held.press(MouseButton::Left));
        assert!(!held.press(MouseButton::Right));

        // Middle was pressed over another window before the pointer came
        // here: its release must not end the capture Left and Right need.
        assert!(!held.release(MouseButton::Middle));
        assert!(!held.release(MouseButton::Right));
        // A second release of the same button is not counted twice.
        assert!(!held.release(MouseButton::Right));
        assert!(held.release(MouseButton::Left));
        assert_eq!(held, HeldButtons::default());

        // Unknown buttons are never tracked.
        assert!(!held.press(MouseButton::Other(9)));
        assert!(!held.release(MouseButton::Other(9)));
    }

    #[test]
    fn every_button_is_tracked_on_its_own_and_repeated_presses_count_once() {
        const BUTTONS: [MouseButton; 5] = [
            MouseButton::Left,
            MouseButton::Right,
            MouseButton::Middle,
            MouseButton::Back,
            MouseButton::Forward,
        ];
        let mut held = HeldButtons::default();

        for (index, button) in BUTTONS.into_iter().enumerate() {
            assert_eq!(held.press(button), index == 0, "{button:?}");
            // A repeated press (a missed release) adds nothing.
            assert!(!held.press(button), "{button:?}");
        }

        for (index, button) in BUTTONS.into_iter().enumerate() {
            assert_eq!(
                held.release(button),
                index == BUTTONS.len() - 1,
                "{button:?}"
            );
        }
    }

    /// Translate `message` for `hwnd`, which is no window, returning what was
    /// delivered.
    fn handle_without_window(
        state: &PointerState,
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Vec<WindowEvent> {
        let modifiers = Cell::new(ModifiersState::empty());
        let layouts = RefCell::new(LayoutCache::default());
        let delivered = RefCell::new(Vec::new());

        handle(
            state,
            &modifiers,
            &layouts,
            hwnd,
            message,
            wparam,
            lparam,
            &|event| delivered.borrow_mut().push(event),
        );

        delivered.into_inner()
    }

    fn moves(events: &[WindowEvent]) -> usize {
        events
            .iter()
            .filter(|event| matches!(event, WindowEvent::PointerMoved(_)))
            .count()
    }

    #[test]
    fn a_move_queued_for_a_move_loop_that_never_ran_is_not_reported() {
        let state = PointerState::default();
        state.escaped_quick_start.set(true);

        // The queued move: no buttons, at the corner.
        let queued = handle_without_window(&state, ptr::null_mut(), WM_MOUSEMOVE, 0, 0);
        assert_eq!(moves(&queued), 0);

        // Only that one: the pointer can still really move to the corner.
        let genuine = handle_without_window(&state, ptr::null_mut(), WM_MOUSEMOVE, 0, 0);
        assert_eq!(moves(&genuine), 1);
    }

    #[test]
    fn a_genuine_move_first_shows_the_queued_move_was_consumed() {
        let state = PointerState::default();
        state.escaped_quick_start.set(true);

        let first =
            handle_without_window(&state, ptr::null_mut(), WM_MOUSEMOVE, 0, pack_point(30, 40));
        assert_eq!(moves(&first), 1);

        // No move is dropped later on.
        let corner = handle_without_window(&state, ptr::null_mut(), WM_MOUSEMOVE, 0, 0);
        assert_eq!(moves(&corner), 1);
    }

    #[test]
    fn a_release_after_a_window_drag_is_reported_even_if_it_cannot_be_queued() {
        // Not a window handle, so posting to it fails (a null handle would
        // post to the thread's queue instead).
        const NO_WINDOW: HWND = 1 as HWND;

        let state = PointerState::default();
        state.dragging.set(true);
        state.in_move_loop.set(true);

        let delivered = handle_without_window(&state, NO_WINDOW, WM_EXITSIZEMOVE, 0, 0);

        assert!(delivered.iter().any(|event| matches!(
            event,
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            }
        )));
        assert!(!state.dragging.get());
        assert!(!state.in_move_loop());
    }

    #[test]
    fn drags_press_on_the_matching_frame_part() {
        assert_eq!(hit_test(None), HTCAPTION);
        assert_eq!(hit_test(Some(ResizeDirection::West)), HTLEFT);
        assert_eq!(hit_test(Some(ResizeDirection::SouthEast)), HTBOTTOMRIGHT);
    }
}
