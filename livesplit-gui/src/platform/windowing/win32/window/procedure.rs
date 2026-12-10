//! The backend's window procedure: Win32 messages to window events.
//!
//! Windows calls [`window_procedure`] for every message of every application
//! window and popup, both from the event loop's dispatch and synchronously
//! from inside API calls (creating, resizing, showing or destroying a window
//! sends messages at once). This module owns that translation and the
//! messages Windows needs answered on the spot (frame size, minimum size,
//! cursor). It hands every event to the event loop, which decides when the
//! handler sees it; it never calls the handler itself.
//!
//! Mouse and wheel messages are translated by `pointer`, keyboard messages
//! by `keyboard` and text-service queries by `tsf`. This module routes them
//! and reports modifier changes ahead of key events.

use crate::{
    WindowId, diagnostics,
    input::Navigation,
    platform::windowing::{
        WindowEvent,
        win32::{
            accessibility::Provider,
            keyboard::{self, LayoutCache, modifiers},
            pointer::{self, cursor, touchpad},
            window::{
                WindowData, dpi_change, outer_size, placement, scale_factor, style::Frame,
                surface_size, text_drag, theme, window_dpi,
            },
        },
    },
};
use dpi::PhysicalSize;
use std::{cell::RefCell, io, mem::ManuallyDrop, ptr, rc::Rc};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect, ValidateRect,
        },
        System::SystemServices::{APPCOMMAND_BROWSER_BACKWARD, APPCOMMAND_BROWSER_FORWARD},
        UI::{
            Input::KeyboardAndMouse::VK_ESCAPE,
            WindowsAndMessaging::{
                CREATESTRUCTW, DM_POINTERHITTEST, DefWindowProcW, FAPPCOMMAND_MASK, GCLP_WNDPROC,
                GWLP_USERDATA, GetClassLongPtrW, GetWindowLongPtrW, HTCLIENT, IsZoomed,
                MA_NOACTIVATE, MINMAXINFO, MNC_CLOSE, NCCALCSIZE_PARAMS, SC_MOVE, SC_SIZE,
                SIZE_MINIMIZED, SWP_NOACTIVATE, SWP_NOZORDER, SetCursor, SetWindowLongPtrW,
                SetWindowPos, WM_ACTIVATEAPP, WM_APPCOMMAND, WM_CHAR, WM_CLOSE, WM_DESTROY,
                WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_IME_CHAR, WM_IME_COMPOSITION,
                WM_IME_ENDCOMPOSITION, WM_IME_REQUEST, WM_IME_STARTCOMPOSITION, WM_INPUTLANGCHANGE,
                WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_MENUCHAR, WM_MOUSEACTIVATE, WM_MOVE,
                WM_NCCALCSIZE, WM_NCCREATE, WM_NCDESTROY, WM_PAINT, WM_SETCURSOR, WM_SETFOCUS,
                WM_SETTINGCHANGE, WM_SIZE, WM_SYSCHAR, WM_SYSCOLORCHANGE, WM_SYSCOMMAND,
                WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER,
            },
        },
    },
    core::PCWSTR,
    w,
};

/// The class of the backend's application windows and popups.
pub(crate) const CLASS: PCWSTR = w!("LiveSplitOne.Window");

/// Windows reserves the low four bits for details such as the dragged edge.
/// See <https://learn.microsoft.com/en-us/windows/win32/menurc/wm-syscommand>.
const SYSTEM_COMMAND_MASK: u32 = 0xfff0;

/// GET_APPCOMMAND_LPARAM strips the device bits (mouse, keyboard or OEM).
/// A driver or gesture utility may send only this semantic message.
fn history_command(lparam: LPARAM) -> Option<Navigation> {
    match (lparam as u32 >> u16::BITS) & !FAPPCOMMAND_MASK {
        APPCOMMAND_BROWSER_BACKWARD => Some(Navigation::Back),
        APPCOMMAND_BROWSER_FORWARD => Some(Navigation::Forward),
        _ => None,
    }
}

/// The GUI's identifier for `hwnd`. Window handles are unique among live
/// windows, as winit's Windows backend also relies on.
pub(crate) fn window_id(hwnd: HWND) -> WindowId {
    WindowId::from_raw(hwnd as usize)
}

/// The state of `hwnd`, if it is one of the backend's windows (of [`CLASS`],
/// between `WM_NCCREATE` and `WM_NCDESTROY`). Other windows of the thread,
/// such as the input method's, have unrelated user data.
pub(crate) fn window_data(hwnd: HWND) -> Option<Rc<WindowData>> {
    // The class's procedure stays ours even when presentation or the
    // preferences observer subclass a window, so it identifies the class.
    // SAFETY: Reads a class field of a live window of this thread.
    let class_procedure = unsafe { GetClassLongPtrW(hwnd, GCLP_WNDPROC) };

    if class_procedure != window_procedure as *const () as usize {
        return None;
    }

    // SAFETY: For windows of this class, the user data is null or the
    // window's reference to its state, which the window keeps alive.
    let data = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const WindowData;

    if data.is_null() {
        return None;
    }

    // SAFETY: `data` came from `Rc::into_raw` and is owned by the window;
    // borrowing it to clone leaves that reference in place.
    Some(unsafe { Rc::clone(&ManuallyDrop::new(Rc::from_raw(data))) })
}

/// The window procedure of [`CLASS`].
///
/// # Safety
///
/// Only Windows calls this, for windows of [`CLASS`] created by `window`,
/// whose creation parameter is a reference from `Rc::into_raw` to their
/// [`WindowData`].
pub(crate) unsafe extern "system" fn window_procedure(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_NCCREATE => {
            // SAFETY: For WM_NCCREATE, lparam is the CREATESTRUCTW whose
            // creation parameter is the window's reference to its state (see
            // the contract above). The window owns it from here on.
            unsafe {
                let create = &*(lparam as *const CREATESTRUCTW);
                let data = create.lpCreateParams as *const WindowData;
                (*data).attached.set(true);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, data as isize);
            }
        }
        WM_NCDESTROY => {
            // SAFETY: The user data is null or the reference stored in
            // WM_NCCREATE, which this last message releases exactly once.
            unsafe {
                let data = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *const WindowData;

                if !data.is_null() {
                    drop(Rc::from_raw(data));
                }
            }
        }
        _ => {
            // SAFETY: The user data is null (messages before WM_NCCREATE,
            // such as the first WM_GETMINMAXINFO) or the window's reference
            // to its state.
            let data = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const WindowData;

            if !data.is_null() {
                // Hold a reference of our own for the whole message: the
                // handler may drop the window's last owner while handling an
                // event, which destroys the window and releases the window's
                // reference before this returns.
                // SAFETY: `data` came from `Rc::into_raw` and is still owned
                // by the window, so borrowing it to clone is sound; the
                // borrowed `Rc` is never dropped.
                let data = unsafe { Rc::clone(&ManuallyDrop::new(Rc::from_raw(data))) };

                // SAFETY: Forwarded from this procedure's own contract.
                if let Some(result) = unsafe { handle(&data, hwnd, message, wparam, lparam) } {
                    return result;
                }
            }
        }
    }

    // SAFETY: Default processing for this thread's own window.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

/// Handle `message` for the window `hwnd` with state `data`. None leaves the
/// message to Windows' default processing.
///
/// # Safety
///
/// `wparam` and `lparam` are the parameters Windows passed with `message`.
unsafe fn handle(
    data: &WindowData,
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> Option<LRESULT> {
    // Held for the whole message: the loop delivers the events, and input
    // translation needs its keyboard layouts. It is gone only while the
    // loop is being torn down, when nothing is delivered any more.
    let event_loop = data.event_loop.upgrade();
    let deliver = |event| {
        if let Some(event_loop) = &event_loop {
            event_loop.deliver(window_id(hwnd), event);
        }
    };

    if let Some(result) = Provider::window_message(&data.accessibility, message, wparam, lparam) {
        return Some(result);
    }

    if keyboard::is_keyboard_message(message) {
        let layouts = event_loop.as_deref()?.keyboard_layouts();
        return keyboard_message(data, layouts, hwnd, message, wparam, lparam, &deliver);
    }

    match message {
        text_drag::START => {
            if let Some(payload) = data.text_drag.take()
                && let Err(error) = event_loop
                    .as_ref()?
                    .run_native_drag(|| text_drag::run(hwnd, data, payload))
            {
                diagnostics::report(format_args!("Cannot start native text drag: {error}"));
            }
            Some(0)
        }
        // Keep the owner's caption active even with Windows' activate-on-hover
        // setting. MA_NOACTIVATE still delivers the triggering mouse press.
        WM_MOUSEACTIVATE if data.frame == Frame::Popup => Some(MA_NOACTIVATE as LRESULT),
        // Both a caption/border press and the keyboard Move/Size commands
        // enter the system's nested message loop through DefWindowProc here.
        WM_SYSCOMMAND if matches!(wparam as u32 & SYSTEM_COMMAND_MASK, SC_MOVE | SC_SIZE) => {
            Some(event_loop.as_ref()?.run_native_drag(|| {
                // SAFETY: Default handling for this live HWND and the
                // unchanged parameters of its current system command.
                unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
            }))
        }
        WM_NCCALCSIZE if wparam != 0 && data.frame == Frame::Undecorated => {
            // SAFETY: With wparam set, lparam is the writable
            // NCCALCSIZE_PARAMS of this message.
            let params = unsafe { &mut *(lparam as *mut NCCALCSIZE_PARAMS) };
            // SAFETY: Queries this live window.
            let maximized = unsafe { IsZoomed(hwnd) } != 0;
            undecorated_client_area(&mut params.rgrc[0], maximized);
            // Zero keeps the proposed rectangle, now the whole window, as
            // the client area.
            Some(0)
        }
        WM_IME_REQUEST => {
            // ATOK and Mozc use compatibility requests with a TSF document.
            // SAFETY: The synchronous message lends the buffer for precisely
            // the subcommand in wparam. Only recognized structures are accessed.
            let request =
                unsafe { crate::tsf::reconversion::Request::from_message(wparam, lparam) }?;
            Some(data.tsf.ime_request(request))
        }
        WM_DESTROY => {
            data.tsf.detach();
            data.tsf
                .associate(windows::Win32::Foundation::HWND(hwnd), false);
            drop(data.drop_target.take());
            // DirectManipulation needs the window while it lets go of it.
            if let Some(touchpad) = data.touchpad.get() {
                touchpad.destroy();
            }

            None
        }
        // Every precision touchpad input sequence starts with this hit test;
        // taking the contact hands the whole gesture to DirectManipulation.
        DM_POINTERHITTEST => data
            .touchpad
            .get()
            .is_some_and(|touchpad| touchpad.pointer_hit_test(wparam, &deliver))
            .then_some(0),
        WM_TIMER if wparam == touchpad::UPDATE_TIMER_ID => {
            if let Some(touchpad) = data.touchpad.get() {
                touchpad.pump(&deliver);
            }

            Some(0)
        }
        WM_APPCOMMAND => {
            deliver(WindowEvent::Navigate(history_command(lparam)?));
            // TRUE acknowledges the recognized command; DefWindowProc would
            // otherwise forward it up the window hierarchy or to the shell.
            Some(1)
        }
        WM_CLOSE => {
            // The runner decides whether and when the window closes, so the
            // default processing (destroying it) must not run.
            deliver(WindowEvent::CloseRequested);
            Some(0)
        }
        WM_ACTIVATEAPP => {
            // Global timer shortcuts follow application activation across
            // all of its windows, including owned editor dialogs.
            event_loop.as_ref()?.activation_changed(wparam != 0);
            None
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            let focused = message == WM_SETFOCUS;
            data.focused.set(focused);

            // Keys pressed in a composition may be released while another
            // window has focus; their releases never arrive here.
            data.keyboard.clear_processed_keys();

            // Modifiers may have changed while another window had focus;
            // report them before the focus, as winit does, so the first input
            // after focusing sees the right state. Losing focus forgets them,
            // as the runner does, so that a modifier still held when focus
            // returns is reported again.
            if !focused {
                deliver(modifiers::released(&data.modifiers));
            } else if let Some(event_loop) = &event_loop
                && let Some(change) =
                    modifiers::changed(&data.modifiers, event_loop.keyboard_layouts())
            {
                deliver(change);
            }

            deliver(WindowEvent::Focused(focused));
            Some(0)
        }
        WM_INPUTLANGCHANGE => {
            // Read the new layout now rather than on the next key press,
            // which layout switchers (Punto Switcher) were observed to freeze
            // in winit otherwise, and which could be a dead key whose pending
            // state would compose with every key read (see
            // `LayoutCache::with_current_layout`). Default processing passes
            // the message on to child windows, as Windows requires.
            if let Some(event_loop) = &event_loop {
                event_loop.keyboard_layouts().borrow_mut().current();
            }

            None
        }
        // Alt with a key that has no menu mnemonic: close the (absent) menu
        // instead of beeping.
        WM_MENUCHAR => Some((MNC_CLOSE << 16) as LRESULT),
        WM_SIZE => {
            // Minimizing reports an empty drawable area; nothing is shown
            // then, and restoring reports the real size again.
            if wparam != SIZE_MINIMIZED as usize {
                deliver(WindowEvent::Resized(PhysicalSize::new(
                    low_word(lparam as usize),
                    high_word(lparam as usize),
                )));
            }

            Some(0)
        }
        WM_MOVE => {
            deliver(WindowEvent::Moved);
            // The focused document may draw in a hosted popup. Publish the
            // screen transform after the popup has followed its owner.
            placement::follow(hwnd);
            data.tsf.layout_changed();
            Some(0)
        }
        WM_DPICHANGED => {
            // Both words carry the same DPI.
            let scale = scale_factor(low_word(wparam));
            let previous = data.scale_factor.replace(scale);

            if previous != scale {
                deliver(WindowEvent::ScaleFactorChanged(scale));
            }

            // A popup keeps its logical size and is placed from its anchor
            // again: Windows' suggestion scales it around the pointer, which
            // could leave it off its anchor or off screen. When its own
            // placement moved it, that placement already did this.
            if data.anchor.get().is_some() {
                if let Some(size) =
                    placement::size_after_scale_change(data, surface_size(hwnd), previous)
                {
                    placement::replace(hwnd, data, size);
                }

                // Popups anchored to this one are anchored in its logical
                // pixels, whose physical size just changed.
                placement::follow(hwnd);
                return Some(0);
            }

            // Windows suggests the rectangle that keeps the window's logical
            // size and its position relative to the pointer; Windows 10's
            // suggestion is corrected (see `dpi_change`). The resize event
            // follows from WM_SIZE.
            // SAFETY: lparam is this message's suggested RECT.
            let suggested = unsafe { *(lparam as *const RECT) };
            let target = dpi_change::rect_after_dpi_change(
                hwnd,
                data,
                suggested,
                previous,
                scale,
                low_word(wparam),
            );

            // SAFETY: Moves and resizes this live window.
            let moved = unsafe {
                SetWindowPos(
                    hwnd,
                    ptr::null_mut(),
                    target.left,
                    target.top,
                    target.right - target.left,
                    target.bottom - target.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                ) != 0
            };

            // The new scale is already reported; the window keeps its old
            // physical size, so its content shows at another logical size
            // until the next resize.
            if !moved {
                diagnostics::report(format_args!(
                    "[window] Cannot resize a window for its new scale: {}",
                    io::Error::last_os_error()
                ));
            }

            // Popups are anchored in this window's logical pixels, whose
            // physical size just changed. The move above may have kept the
            // window's position, sending no WM_MOVE, or sent it before the
            // new scale applied, as winit's backend also observed.
            placement::follow(hwnd);
            data.tsf.layout_changed();
            Some(0)
        }
        WM_PAINT => {
            // Validate first: a redraw requested while handling the event
            // must produce the next WM_PAINT, and validating afterwards
            // would swallow it. Content draws the whole surface, so there is
            // no update region to paint with GDI.
            // SAFETY: Validates this live window's whole client area.
            unsafe { ValidateRect(hwnd, ptr::null()) };
            deliver(WindowEvent::RedrawRequested);
            Some(0)
        }
        // Content paints every pixel, so erasing would only flash the
        // background while resizing. Non-zero reports the erase as done.
        WM_ERASEBKGND => Some(1),
        WM_GETMINMAXINFO => {
            if let Some(min) = data.min_surface_size {
                let dpi = window_dpi(hwnd);
                let surface = min.to_physical::<u32>(data.scale_factor.get());
                let outer = outer_size(hwnd, data.frame, surface, dpi);

                // SAFETY: lparam is this message's writable MINMAXINFO.
                let info = unsafe { &mut *(lparam as *mut MINMAXINFO) };
                info.ptMinTrackSize = POINT {
                    x: outer.width as i32,
                    y: outer.height as i32,
                };
            }

            Some(0)
        }
        // Over the frame, Windows shows its own resize and arrow cursors.
        WM_SETCURSOR if low_word(lparam as usize) == HTCLIENT => {
            // SAFETY: Shows a shared system cursor.
            unsafe { SetCursor(cursor::system_cursor(data.cursor.get())) };
            // Non-zero stops default processing from resetting the cursor.
            Some(1)
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
            // The system theme depends on the app theme preference (reported
            // as the `ImmersiveColorSet` setting area) and on high contrast
            // (reported as SPI_SETHIGHCONTRAST, followed by WM_SYSCOLORCHANGE,
            // which Microsoft names as the point to refresh after it). Rather
            // than recognizing each, every setting or color change reads the
            // theme again, as winit's Windows backend does for settings;
            // these broadcasts are rare and the read is two cheap queries.
            if let Some(theme) = data.system_theme_changed() {
                // Windows repaints the title bars itself after a system
                // theme change, so no refresh is needed.
                theme::apply(hwnd, theme, false);
                deliver(WindowEvent::ThemeChanged(theme));
            }

            // Default processing passes the broadcast on as usual.
            None
        }
        _ => {
            // Windows can forward compatibility composition messages to the
            // HWND even after a text service wrote the result into the store.
            // Let ordinary WM_CHAR input continue through the keyboard path.
            if matches!(
                message,
                WM_IME_STARTCOMPOSITION | WM_IME_COMPOSITION | WM_IME_ENDCOMPOSITION | WM_IME_CHAR
            ) {
                return Some(0);
            }
            let layouts = event_loop.as_deref()?.keyboard_layouts();
            pointer::handle(
                &data.pointer,
                &data.modifiers,
                layouts,
                hwnd,
                message,
                wparam,
                lparam,
                &deliver,
            )
        }
    }
}

/// Translate a keyboard message, reporting a modifier change before the key
/// events it completes, as winit does.
fn keyboard_message(
    data: &WindowData,
    layouts: &RefCell<LayoutCache>,
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    deliver: &dyn Fn(WindowEvent),
) -> Option<LRESULT> {
    let transition = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP);
    if transition && let Some(change) = modifiers::changed(&data.modifiers, layouts) {
        deliver(change);
    }

    let composition_escape = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN)
        && wparam == usize::from(VK_ESCAPE)
        && data.tsf.owns_escape();
    let outcome =
        data.keyboard
            .assemble(layouts, hwnd, message, wparam, lparam, composition_escape);

    for event in outcome.events {
        deliver(WindowEvent::Keyboard(event));
    }

    match message {
        // Default processing implements Alt+F4 and the system menu
        // (Alt+Space).
        WM_SYSKEYDOWN => None,
        // Default processing would enter menu mode when Alt is released,
        // which a window without a menu bar only shows as a stuck focus.
        WM_SYSKEYUP => Some(0),
        _ if outcome.handled || transition => Some(0),
        // Only independent character messages reach here. The assembler
        // consumed characters paired with either ordinary or processor keys.
        WM_CHAR | WM_SYSCHAR
            if data.focused.get()
                && u16::try_from(wparam).is_ok_and(|unit| data.tsf.character(unit)) =>
        {
            Some(0)
        }
        _ => None,
    }
}

/// Make the whole window the client area of an undecorated window, so the
/// caption and frame its styles keep (see `style::window_styles`) are never
/// drawn. A maximized window extends past the monitor by the invisible
/// frame's thickness, so it is limited to the monitor's work area instead,
/// which also keeps the taskbar visible.
fn undecorated_client_area(proposed: &mut RECT, maximized: bool) {
    if !maximized {
        return;
    }

    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        rcMonitor: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        rcWork: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        dwFlags: 0,
    };

    // SAFETY: The nearest monitor always exists; `info` is a writable
    // MONITORINFO with its size set. The monitor is chosen from the proposed
    // rectangle because the window's own placement is mid-change.
    let found = unsafe {
        let monitor = MonitorFromRect(proposed, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info)
    } != 0;

    if found {
        *proposed = info.rcWork;
    }
}

fn low_word(value: usize) -> u32 {
    (value & 0xFFFF) as u32
}

fn high_word(value: usize) -> u32 {
    ((value >> 16) & 0xFFFF) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{WindowTheme, platform::windowing::win32::window::style::Frame};
    use std::rc::Weak;

    #[test]
    fn setting_and_color_changes_both_read_the_system_theme_again() {
        // The app theme preference arrives as WM_SETTINGCHANGE, high
        // contrast ends with WM_SYSCOLORCHANGE; both must re-read the theme.
        for message in [WM_SETTINGCHANGE, WM_SYSCOLORCHANGE] {
            let data = WindowData::new(Weak::new(), Frame::Decorated, None, None);
            let system = data.effective_theme();
            let stale = match system {
                WindowTheme::Light => WindowTheme::Dark,
                WindowTheme::Dark => WindowTheme::Light,
            };
            data.theme.set(stale);

            // No window, so applying the theme to the title bar fails
            // harmlessly; the broadcast's parameters are not read.
            // SAFETY: Neither message's parameters are dereferenced.
            let handled = unsafe { handle(&data, ptr::null_mut(), message, 0, 0) };

            // Default processing passes the broadcast on.
            assert_eq!(handled, None, "{message:#x}");
            // The expectation is the live preference: only a theme change
            // while the test runs could fail this.
            assert_eq!(data.theme.get(), system, "{message:#x}");
        }
    }

    #[test]
    fn a_window_that_cannot_resize_for_its_new_scale_still_takes_it() {
        const DPI_200_PERCENT: usize = 192;

        let data = WindowData::new(Weak::new(), Frame::Decorated, None, None);
        let suggested = RECT {
            left: 0,
            top: 0,
            right: 800,
            bottom: 600,
        };

        // No window, so the resize to the suggested rectangle fails; the
        // failure is reported and the message still counts as handled.
        // SAFETY: Both words of wparam carry the DPI and lparam points to a
        // RECT alive for the call, as Windows passes them.
        let handled = unsafe {
            handle(
                &data,
                ptr::null_mut(),
                WM_DPICHANGED,
                DPI_200_PERCENT << 16 | DPI_200_PERCENT,
                &suggested as *const RECT as LPARAM,
            )
        };

        assert_eq!(handled, Some(0));
        // The content draws at the new scale; only the size lags until the
        // next resize.
        assert_eq!(data.scale_factor.get(), 2.0);
    }

    #[test]
    fn history_commands_ignore_device_and_modifier_bits() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            FAPPCOMMAND_KEY, FAPPCOMMAND_MOUSE, FAPPCOMMAND_OEM,
        };

        for device in [FAPPCOMMAND_KEY, FAPPCOMMAND_MOUSE, FAPPCOMMAND_OEM] {
            for (command, expected) in [
                (APPCOMMAND_BROWSER_BACKWARD, Some(Navigation::Back)),
                (APPCOMMAND_BROWSER_FORWARD, Some(Navigation::Forward)),
                (0, None),
            ] {
                let packed = ((device | command) << u16::BITS) | u32::from(u16::MAX);
                assert_eq!(history_command(packed as LPARAM), expected);
            }
        }
    }

    #[test]
    fn message_words_split_packed_sizes() {
        // WM_SIZE packs the width into the low word and the height into the
        // high word; the upper half of a 64-bit LPARAM is unused.
        let packed = (1080usize << 16) | 1920;
        assert_eq!(low_word(packed), 1920);
        assert_eq!(high_word(packed), 1080);
        assert_eq!(high_word(packed | (1 << 40)), 1080);
    }

    #[test]
    fn restored_undecorated_windows_keep_the_proposed_client_area() {
        let mut proposed = RECT {
            left: 10,
            top: 20,
            right: 310,
            bottom: 220,
        };
        let original = proposed;
        undecorated_client_area(&mut proposed, false);
        assert_eq!(
            (proposed.left, proposed.top, proposed.right, proposed.bottom),
            (original.left, original.top, original.right, original.bottom)
        );
    }
}
