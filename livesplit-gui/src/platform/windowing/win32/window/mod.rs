//! The Win32 backend's native window behind the backend contract.
//!
//! [`NativeWindow`] owns one HWND: the window is destroyed when the last
//! clone drops, which must happen on the UI thread that created it (the type
//! is not `Send`). The runner's window state holds the clone that keeps a
//! window open. Presenters, platform services and owned windows retain clones
//! while they depend on that HWND.
//!
//! Each window's mutable state lives in a [`WindowData`] shared between the
//! `NativeWindow` and the window itself: the window's user data holds one
//! strong reference from `WM_NCCREATE` until `WM_NCDESTROY`, so the window
//! procedure can reach the state for every message, including those sent while
//! the window is being created or destroyed. This module creates windows and
//! answers the runner's requests; translating messages into events is
//! `procedure`'s job.

pub(crate) mod class;
pub(crate) mod dpi_change;
pub(crate) mod icon;
pub(crate) mod placement;
pub(crate) mod procedure;
pub(crate) mod style;
mod text_drag;
pub(crate) mod theme;

use crate::{
    GuiResult, WindowButtons, WindowId, WindowLevel, WindowTheme, diagnostics,
    host::window::ResizeDirection,
    interaction::events::{CursorIcon, ImeHint, ModifiersState},
    platform::windowing::{
        ImeRequest, ImeRequestError, MonitorBounds, NativeWindowOps, PopupSpec, WindowSpec,
        win32::{
            EventLoop,
            accessibility::Provider,
            event_loop::failure_run::FailureRun,
            keyboard::Keyboard,
            pointer::{self, PointerState, cursor, touchpad::Touchpad},
            window::{
                icon::Icon,
                placement::{Anchor, Placement},
                procedure::CLASS,
                style::{Frame, Styles},
            },
        },
    },
};
use dpi::{PhysicalPosition, PhysicalSize, Size};
use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use std::{
    cell::{Cell, OnceCell},
    fmt, io, mem,
    num::NonZeroIsize,
    ptr,
    rc::{Rc, Weak},
};
use windows_sys::Win32::{
    Foundation::{FALSE, HWND, POINT, RECT, TRUE},
    Graphics::Gdi::{
        ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        RDW_INTERNALPAINT, RedrawWindow,
    },
    UI::{
        HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow},
        Input::KeyboardAndMouse::{
            EnableWindow, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
            KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput, VK_LMENU, VK_MENU,
        },
        WindowsAndMessaging::{
            CW_USEDEFAULT, CreateWindowExW, DestroyWindow, EnableMenuItem, GWL_EXSTYLE, GWL_STYLE,
            GetClientRect, GetCursorPos, GetForegroundWindow, GetSystemMenu, GetWindowLongW,
            GetWindowRect, GetWindowTextLengthW, GetWindowTextW, HWND_NOTOPMOST, HWND_TOPMOST,
            IsIconic, IsWindowVisible, MF_BYCOMMAND, MF_GRAYED, SC_CLOSE, SW_HIDE, SW_SHOW,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetCursor, SetForegroundWindow,
            SetWindowPos, SetWindowTextW, ShowWindow, USER_DEFAULT_SCREEN_DPI, WindowFromPoint,
        },
    },
};

/// The state a window shares with its window procedure. Only touched on the
/// UI thread; `Cell`s because the procedure runs reentrantly inside requests
/// such as resizing, which send messages synchronously.
pub(crate) struct WindowData {
    text_drag: Cell<Option<text_drag::Payload>>,
    drop_target: Cell<Option<text_drag::Registration>>,
    drag_origin: std::cell::RefCell<
        Option<(
            windows::Win32::System::Com::IDataObject,
            Rc<crate::TextDragOrigin>,
        )>,
    >,
    /// The loop that delivers this window's events. Weak, because the loop
    /// owns the handler that owns the windows.
    pub(crate) event_loop: Weak<EventLoop>,
    // The runner owns the UIA provider. WM_GETOBJECT can borrow it only while
    // the runner still publishes this window's tree.
    pub(crate) accessibility: OnceCell<Weak<Provider>>,
    pub(crate) frame: Frame,
    /// The smallest drawable area the user may resize the window to.
    pub(crate) min_surface_size: Option<Size>,
    /// Physical pixels per logical pixel, kept current from `WM_DPICHANGED`.
    pub(crate) scale_factor: Cell<f64>,
    /// The cursor `WM_SETCURSOR` shows over the drawable area.
    pub(crate) cursor: Cell<CursorIcon>,
    /// The theme the window asked for; None follows the system.
    pub(crate) requested_theme: Cell<Option<WindowTheme>>,
    /// The theme the chrome is drawn in now.
    pub(crate) theme: Cell<WindowTheme>,
    /// Whether the window has keyboard focus, from `WM_SETFOCUS` and
    /// `WM_KILLFOCUS`.
    pub(crate) focused: Cell<bool>,
    /// The modifiers last reported to the runner for this window.
    pub(crate) modifiers: Cell<ModifiersState>,
    pub(crate) pointer: PointerState,
    pub(crate) keyboard: Keyboard,
    pub(crate) tsf: crate::tsf::live::Host,
    /// Where a popup is anchored; None for application windows.
    pub(crate) anchor: Cell<Option<Anchor>>,
    /// Whether `placement::replace` is moving this popup right now. Moving it
    /// onto a monitor with another scale sends `WM_DPICHANGED` from inside
    /// that move, for a popup the placement already sized for the new scale.
    pub(crate) placing: Cell<bool>,
    /// Failures of `placement::replace`, which runs on every move of the
    /// popup's anchor, so a lasting one is reported once.
    pub(crate) placement_failures: FailureRun,
    /// Whether `WM_NCCREATE` took the window's reference to this state, so a
    /// failed creation knows whether the reference is still the creator's.
    pub(crate) attached: Cell<bool>,
    /// Precision touchpad scrolling, where DirectManipulation is available.
    /// Torn down in `WM_DESTROY`, while the window still exists.
    pub(crate) touchpad: OnceCell<Touchpad>,
    /// The icon the window shows, if it has one of its own. It lives in the
    /// window's state because the window releases its reference to the state
    /// only in `WM_NCDESTROY`: the icon is destroyed after the window, and
    /// never while a window that could not be destroyed (a CBT hook can veto
    /// `DestroyWindow`) still shows it.
    icon: OnceCell<Icon>,
    /// Destroying an owner also destroys its owned HWNDs. Hold the parent
    /// through native teardown so a dialog's handle stays valid even if
    /// shutdown releases the owner's registry entry first. A popup keeps
    /// its anchor parent, whose ancestry includes the native menu owner.
    /// Edges only point to already-created windows and cannot form a cycle.
    _parent: Option<NativeWindow>,
}

impl WindowData {
    pub(crate) fn new(
        event_loop: Weak<EventLoop>,
        frame: Frame,
        min_surface_size: Option<Size>,
        parent: Option<&NativeWindow>,
    ) -> Self {
        let tsf =
            crate::tsf::live::Host::new(event_loop.upgrade().and_then(|e| e.text_services.clone()));
        Self {
            event_loop,
            text_drag: Cell::new(None),
            drop_target: Cell::new(None),
            drag_origin: Default::default(),
            accessibility: OnceCell::new(),
            frame,
            min_surface_size,
            scale_factor: Cell::new(1.0),
            cursor: Cell::new(CursorIcon::Default),
            requested_theme: Cell::new(None),
            theme: Cell::new(WindowTheme::Light),
            focused: Cell::new(false),
            modifiers: Cell::new(ModifiersState::empty()),
            pointer: PointerState::default(),
            keyboard: Keyboard::default(),
            tsf,
            anchor: Cell::new(None),
            placing: Cell::new(false),
            placement_failures: FailureRun::default(),
            attached: Cell::new(false),
            touchpad: OnceCell::new(),
            icon: OnceCell::new(),
            _parent: parent.cloned(),
        }
    }

    /// The theme a window with this request shows now.
    pub(crate) fn effective_theme(&self) -> WindowTheme {
        self.requested_theme
            .get()
            .unwrap_or_else(|| system_or_light(theme::system_theme()))
    }

    /// The window's new theme after a system setting changed, if the window
    /// follows the system and its theme differs from the one it shows, which
    /// it then shows. None for windows with a theme of their own, for which
    /// the system's theme is not even read.
    pub(crate) fn system_theme_changed(&self) -> Option<WindowTheme> {
        if self.requested_theme.get().is_some() {
            return None;
        }

        self.show_system_theme(theme::system_theme())
    }

    /// Show the theme for the system's preference `system` (None: the system
    /// has none), returning it if it differs from the one shown before. Split
    /// from reading the preference so tests can choose it.
    fn show_system_theme(&self, system: Option<WindowTheme>) -> Option<WindowTheme> {
        let theme = system_or_light(system);
        (self.theme.replace(theme) != theme).then_some(theme)
    }
}

/// The theme to show for the system's preference: light where the system has
/// none, as before Windows had dark app themes.
fn system_or_light(system: Option<WindowTheme>) -> WindowTheme {
    system.unwrap_or(WindowTheme::Light)
}

#[derive(Clone)]
pub(crate) struct NativeWindow(Rc<Owned>);

/// The HWND and its state. Destroys the window when the last clone drops.
struct Owned {
    hwnd: HWND,
    data: Rc<WindowData>,
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: This is the window's last owner, on the thread that created
        // it. Destroying it sends WM_NCDESTROY, which releases the window's
        // reference to its state; ours is released after.
        if unsafe { DestroyWindow(self.hwnd) } == 0 {
            diagnostics::report(format_args!(
                "[window] Cannot destroy a window: {}",
                io::Error::last_os_error()
            ));
        }
    }
}

/// A reference that does not keep the window open, for handles content keeps
/// between events (`NativeModalHost`) and for desktop tests that check the
/// runner released a window.
#[derive(Clone)]
pub(crate) struct WeakNativeWindow(Weak<Owned>);

impl NativeWindow {
    pub(crate) fn downgrade(&self) -> WeakNativeWindow {
        WeakNativeWindow(Rc::downgrade(&self.0))
    }
}

impl WeakNativeWindow {
    pub(crate) fn upgrade(&self) -> Option<NativeWindow> {
        self.0.upgrade().map(NativeWindow)
    }
}

impl fmt::Debug for NativeWindow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("NativeWindow").field(&self.0.hwnd).finish()
    }
}

/// The application window `spec` describes, created hidden.
pub(crate) fn create_window(
    event_loop: Weak<EventLoop>,
    spec: &WindowSpec<'_>,
) -> GuiResult<NativeWindow> {
    let definition = spec.definition;
    let owner = spec.owner.map_or(ptr::null_mut(), NativeWindow::hwnd);
    let styles = style::window_styles(definition, !owner.is_null(), spec.surface);
    let data = WindowData::new(
        event_loop,
        style::window_frame(definition),
        definition.min_surface_size,
        spec.owner,
    );
    data.requested_theme.set(definition.theme);

    // `spec.transparent` needs nothing here: presentation gives windows their
    // alpha itself, through DirectComposition (created without a redirection
    // bitmap) or a layered window, and the window's own transparency hint
    // would conflict with both.
    let icon = definition.icon.as_ref().and_then(Icon::load);
    let window = create(styles, &definition.title, owner, data, None, icon)?;
    window.update_scale_factor();

    if let Some(size) = definition.surface_size {
        window.request_surface_size(size);
    }

    let data = window.data();
    data.theme.set(data.effective_theme());
    theme::apply(window.hwnd(), data.theme.get(), false);

    if !definition.buttons.contains(WindowButtons::CLOSE) {
        // The close button follows the system menu's Close item.
        // SAFETY: The window is live on this thread; its system menu belongs
        // to it and is not destroyed by this query.
        unsafe {
            EnableMenuItem(
                GetSystemMenu(window.hwnd(), FALSE),
                SC_CLOSE,
                MF_BYCOMMAND | MF_GRAYED,
            );
        }
    }

    Ok(window)
}

/// The popup `spec` describes for `parent`, created hidden at its position.
///
/// The popup is owned by `spec.native_owner` (the window the popup manager
/// resolved) or else `parent`, so it stays above and closes with that window.
/// It is anchored at its logical position in `parent`'s drawable area and
/// kept on screen (see `placement`). It is created at its place, so it gets
/// the right monitor's DPI from the start.
pub(crate) fn create_popup(
    event_loop: Weak<EventLoop>,
    spec: &PopupSpec,
    parent: &NativeWindow,
) -> GuiResult<NativeWindow> {
    let owner = spec
        .native_owner
        .map_or_else(|| parent.hwnd(), |owner| owner.as_raw() as HWND);
    let styles = style::popup_styles(spec.surface);
    let anchor = Anchor {
        window: parent.hwnd(),
        beside: spec.anchor,
    };
    let (placement, fallbacks) = placement::place(anchor, spec.logical_size);
    // Opening a popup is a single placement, so its fallbacks are always
    // worth reporting.
    fallbacks.report();
    let data = WindowData::new(event_loop, Frame::Popup, None, Some(parent));
    data.anchor.set(Some(anchor));
    data.scale_factor.set(placement.scale_factor);
    let window = create(styles, "", owner, data, Some(placement), None)?;

    let data = window.data();
    data.theme.set(data.effective_theme());
    theme::apply(window.hwnd(), data.theme.get(), false);
    Ok(window)
}

/// Create a hidden window of the backend's class with `data` as its state,
/// at `placement` or where Windows chooses, showing `icon`.
fn create(
    styles: Styles,
    title: &str,
    owner: HWND,
    data: WindowData,
    placement: Option<Placement>,
    icon: Option<Icon>,
) -> GuiResult<NativeWindow> {
    let data = Rc::new(data);
    // The window's own reference, which WM_NCCREATE stores in the user data.
    let reference = Rc::into_raw(data.clone());
    let title = wide(title);

    // CW_USEDEFAULT lets Windows choose the initial placement; the caller
    // sizes application windows next.
    let (x, y, width, height) = placement.map_or(
        (CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT),
        |placement| {
            (
                placement.position.x,
                placement.position.y,
                placement.size.width as i32,
                placement.size.height as i32,
            )
        },
    );

    // SAFETY: The class is registered with the backend's window procedure,
    // which takes `reference` from the creation parameter in WM_NCCREATE.
    // The title is NUL-terminated and alive for the call. `owner` is null or
    // a live window of this thread.
    let hwnd = unsafe {
        CreateWindowExW(
            styles.ex_style,
            CLASS,
            title.as_ptr(),
            styles.style,
            x,
            y,
            width,
            height,
            owner,
            ptr::null_mut(),
            class::instance(),
            reference.cast(),
        )
    };

    if hwnd.is_null() {
        let error = io::Error::last_os_error();

        if !data.attached.get() {
            // SAFETY: WM_NCCREATE never took the reference, so it is still
            // ours to release, exactly once. If it had taken it, the window
            // released it in WM_NCDESTROY.
            drop(unsafe { Rc::from_raw(reference) });
        }

        return Err(error.into());
    }

    data.tsf
        .associate(windows::Win32::Foundation::HWND(hwnd), true);

    match text_drag::Registration::new(hwnd, Rc::downgrade(&data)) {
        Ok(target) => data.drop_target.set(Some(target)),
        Err(error) => diagnostics::report(format_args!(
            "Cannot register window for text drops: {error}"
        )),
    }

    if let Some(touchpad) = data
        .event_loop
        .upgrade()
        .and_then(|event_loop| event_loop.com_apartment())
        .and_then(|apartment| Touchpad::new(hwnd, apartment))
    {
        data.touchpad.get_or_init(|| touchpad);
    }

    if let Some(icon) = icon {
        data.icon.get_or_init(|| icon).show(hwnd);
    }

    Ok(NativeWindow(Rc::new(Owned { hwnd, data })))
}

/// The drawable area's size of the live window `hwnd`, in physical pixels.
pub(crate) fn surface_size(hwnd: HWND) -> PhysicalSize<u32> {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };

    // SAFETY: Queries a live window of this thread into a local rectangle;
    // a failure leaves the empty rectangle.
    unsafe { GetClientRect(hwnd, &mut rect) };
    PhysicalSize::new(
        (rect.right - rect.left).max(0) as u32,
        (rect.bottom - rect.top).max(0) as u32,
    )
}

/// `text` as a NUL-terminated wide string.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Physical pixels per logical pixel for `dpi`. Windows' logical pixel is
/// 96 DPI.
pub(crate) fn scale_factor(dpi: u32) -> f64 {
    f64::from(dpi) / f64::from(USER_DEFAULT_SCREEN_DPI)
}

/// The effective DPI of `hwnd`. The event loop asks for per-monitor awareness
/// at startup, so this is normally the DPI of the monitor the window is on;
/// if the host process already chose another awareness mode (for example in
/// its manifest), it is the DPI that mode reports, such as the system DPI.
/// `GetDpiForWindow` reports zero for an invalid handle, including null; such
/// a window is treated as being at Windows' logical 96 DPI, so callers never
/// divide by or scale with zero.
pub(crate) fn window_dpi(hwnd: HWND) -> u32 {
    // SAFETY: GetDpiForWindow only reads the window's DPI; an invalid handle
    // makes it return zero rather than touch memory.
    match unsafe { GetDpiForWindow(hwnd) } {
        0 => USER_DEFAULT_SCREEN_DPI,
        dpi => dpi,
    }
}

/// The outer size that gives `hwnd` a drawable area of `surface` at `dpi`.
/// Only decorated windows have a frame around the drawable area.
pub(crate) fn outer_size(
    hwnd: HWND,
    frame: Frame,
    surface: PhysicalSize<u32>,
    dpi: u32,
) -> PhysicalSize<u32> {
    if frame != Frame::Decorated {
        return surface;
    }

    let mut rect = RECT {
        left: 0,
        top: 0,
        right: surface.width as i32,
        bottom: surface.height as i32,
    };

    // SAFETY: Reads the live window's styles and adjusts a local rectangle.
    let adjusted = unsafe {
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        AdjustWindowRectExForDpi(&mut rect, style, FALSE, ex_style, dpi)
    };

    if adjusted == 0 {
        diagnostics::report(format_args!(
            "[window] Cannot size the window frame: {}",
            io::Error::last_os_error()
        ));
        return surface;
    }

    PhysicalSize::new(
        (rect.right - rect.left).max(0) as u32,
        (rect.bottom - rect.top).max(0) as u32,
    )
}

impl NativeWindow {
    pub(crate) fn hwnd(&self) -> HWND {
        self.0.hwnd
    }

    pub(crate) fn attach_accessibility(&self, provider: Weak<Provider>) {
        assert!(
            self.data().accessibility.set(provider).is_ok(),
            "each live window has a single accessibility adapter"
        );
    }

    pub(crate) fn text_store(&self) -> &crate::tsf::live::Host {
        &self.data().tsf
    }

    fn data(&self) -> &WindowData {
        &self.0.data
    }

    /// A popup's explicit chrome theme, if its native material requested
    /// one. Ordinary transparent windows have no material behind them.
    pub(crate) fn popup_theme(&self) -> Option<WindowTheme> {
        let data = self.data();
        if data.frame == Frame::Popup {
            data.requested_theme.get()
        } else {
            None
        }
    }

    fn dpi(&self) -> u32 {
        window_dpi(self.hwnd())
    }

    /// Re-read the scale of the monitor the window is on, before it shows.
    /// Visible windows learn about changes from `WM_DPICHANGED` instead.
    fn update_scale_factor(&self) {
        self.data().scale_factor.set(scale_factor(self.dpi()));
    }

    fn outer_rect(&self) -> RECT {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };

        // SAFETY: Queries this live window into a local rectangle; a failure
        // leaves the empty rectangle.
        unsafe { GetWindowRect(self.hwnd(), &mut rect) };
        rect
    }

    /// The drawable area's origin on screen.
    fn surface_screen_origin(&self) -> PhysicalPosition<i32> {
        let mut origin = POINT { x: 0, y: 0 };

        // SAFETY: Converts a local point for this live window; a failure
        // leaves the origin unchanged.
        unsafe { ClientToScreen(self.hwnd(), &mut origin) };
        PhysicalPosition::new(origin.x, origin.y)
    }

    /// Whether the pointer is over this window now.
    fn under_pointer(&self) -> bool {
        let mut position = POINT { x: 0, y: 0 };

        // SAFETY: Reads the cursor position into a local point and looks up
        // the window there; no handle is retained.
        unsafe { GetCursorPos(&mut position) != 0 && WindowFromPoint(position) == self.hwnd() }
    }
}

impl HasWindowHandle for NativeWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let hwnd = NonZeroIsize::new(self.hwnd() as isize)
            .expect("a created window always has a non-null HWND");
        let mut handle = Win32WindowHandle::new(hwnd);
        handle.hinstance = NonZeroIsize::new(class::instance() as isize);

        // SAFETY: The HWND stays valid for as long as `self` is borrowed,
        // because the window is only destroyed when the last owner drops.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(handle)) })
    }
}

impl NativeWindow {
    fn monitor_area(&self, work_area: bool) -> MonitorBounds {
        let mut info = MONITORINFO {
            cbSize: mem::size_of::<MONITORINFO>() as u32,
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

        // SAFETY: The nearest monitor always exists for a live window, and
        // `info` is a writable MONITORINFO with its size set.
        let found = unsafe {
            let monitor = MonitorFromWindow(self.hwnd(), MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(monitor, &mut info)
        } != 0;

        // The nearest monitor always exists, so a failure leaves only its
        // bounds unknown.
        if !found {
            return MonitorBounds::Unknown;
        }

        let bounds = if work_area {
            info.rcWork
        } else {
            info.rcMonitor
        };
        MonitorBounds::Known(
            PhysicalPosition::new(bounds.left, bounds.top),
            PhysicalSize::new(
                (bounds.right - bounds.left).max(0) as u32,
                (bounds.bottom - bounds.top).max(0) as u32,
            ),
        )
    }
}

impl NativeWindowOps for NativeWindow {
    const RETAINED_TEXT_STORE: bool = true;

    fn retained_text_service(
        &self,
    ) -> Option<&dyn crate::platform::windowing::RetainedTextService> {
        Some(self)
    }

    fn id(&self) -> WindowId {
        procedure::window_id(self.hwnd())
    }

    fn scale_factor(&self) -> f64 {
        self.data().scale_factor.get()
    }

    fn surface_size(&self) -> PhysicalSize<u32> {
        surface_size(self.hwnd())
    }

    fn request_surface_size(&self, size: Size) -> Option<PhysicalSize<u32>> {
        let surface = size.to_physical::<u32>(self.scale_factor());
        let outer = outer_size(self.hwnd(), self.data().frame, surface, self.dpi());

        // SAFETY: Resizes this live window without moving or activating it.
        // Windows sends WM_SIZE synchronously, so the resize event is queued
        // before this returns.
        let resized = unsafe {
            SetWindowPos(
                self.hwnd(),
                ptr::null_mut(),
                0,
                0,
                outer.width as i32,
                outer.height as i32,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        } != 0;

        if !resized {
            diagnostics::report(format_args!(
                "[window] Cannot resize a window: {}",
                io::Error::last_os_error()
            ));
            return None;
        }

        // The size is applied at once, although Windows may have clamped it
        // (to the minimum or the screen).
        Some(self.surface_size())
    }

    fn surface_position(&self) -> PhysicalPosition<i32> {
        let origin = self.surface_screen_origin();
        let outer = self.outer_rect();
        PhysicalPosition::new(origin.x - outer.left, origin.y - outer.top)
    }

    fn outer_position(&self) -> Option<PhysicalPosition<i32>> {
        let outer = self.outer_rect();
        Some(PhysicalPosition::new(outer.left, outer.top))
    }

    fn set_outer_position(&self, position: PhysicalPosition<i32>) {
        // SAFETY: Moves this live window without resizing or activating it.
        let moved = unsafe {
            SetWindowPos(
                self.hwnd(),
                ptr::null_mut(),
                position.x,
                position.y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        } != 0;

        if !moved {
            diagnostics::report(format_args!(
                "[window] Cannot move a window: {}",
                io::Error::last_os_error()
            ));
        }
    }

    fn outer_size(&self) -> PhysicalSize<u32> {
        let outer = self.outer_rect();
        PhysicalSize::new(
            (outer.right - outer.left).max(0) as u32,
            (outer.bottom - outer.top).max(0) as u32,
        )
    }

    fn monitor_bounds(&self) -> MonitorBounds {
        self.monitor_area(false)
    }

    fn popup_area(&self) -> MonitorBounds {
        self.monitor_area(true)
    }

    fn is_decorated(&self) -> bool {
        self.data().frame == Frame::Decorated
    }

    fn title(&self) -> String {
        // SAFETY: Queries this live window's title length.
        let length = unsafe { GetWindowTextLengthW(self.hwnd()) };
        let mut title = vec![0u16; length.max(0) as usize + 1];

        // SAFETY: The buffer holds `title.len()` characters including the
        // terminator, which GetWindowTextW never exceeds.
        let copied = unsafe { GetWindowTextW(self.hwnd(), title.as_mut_ptr(), title.len() as i32) };
        String::from_utf16_lossy(&title[..copied.max(0) as usize])
    }

    fn set_title(&self, title: &str) {
        let title = wide(title);

        // SAFETY: The title is NUL-terminated and alive for the call.
        if unsafe { SetWindowTextW(self.hwnd(), title.as_ptr()) } == 0 {
            diagnostics::report(format_args!(
                "[window] Cannot set a window title: {}",
                io::Error::last_os_error()
            ));
        }
    }

    fn set_theme(&self, theme: Option<WindowTheme>) {
        let data = self.data();
        data.requested_theme.set(theme);
        let theme = data.effective_theme();

        if data.theme.replace(theme) != theme {
            theme::apply(self.hwnd(), theme, data.frame == Frame::Decorated);
        }
    }

    fn set_window_level(&self, level: WindowLevel) {
        let after = match level {
            WindowLevel::Normal => HWND_NOTOPMOST,
            WindowLevel::AlwaysOnTop => HWND_TOPMOST,
        };

        // SAFETY: Changes only this live window's z-order band.
        let applied = unsafe {
            SetWindowPos(
                self.hwnd(),
                after,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        } != 0;

        if !applied {
            diagnostics::report(format_args!(
                "[window] Cannot change a window's level: {}",
                io::Error::last_os_error()
            ));
        }
    }

    fn set_visible(&self, visible: bool) {
        // SAFETY: Shows or hides this live window. Showing activates it, as
        // the runner expects (see `platform::window::activates_on_show`).
        // The result is the previous visibility, not a success flag.
        unsafe { ShowWindow(self.hwnd(), if visible { SW_SHOW } else { SW_HIDE }) };
    }

    fn is_minimized(&self) -> Option<bool> {
        // SAFETY: Queries this live window.
        Some(unsafe { IsIconic(self.hwnd()) } != 0)
    }

    fn has_focus(&self) -> bool {
        self.data().focused.get()
    }

    fn set_input_enabled(&self, enabled: bool) {
        // SAFETY: Enables or disables input for this live window. The result
        // is the previous state, not a success flag.
        unsafe { EnableWindow(self.hwnd(), if enabled { TRUE } else { FALSE }) };
    }

    fn focus_window(&self) {
        // SAFETY: Queries this live window and the foreground window.
        let needs_activation = unsafe {
            IsWindowVisible(self.hwnd()) != 0
                && IsIconic(self.hwnd()) == 0
                && GetForegroundWindow() != self.hwnd()
        };

        if needs_activation {
            force_foreground(self.hwnd());
        }
    }

    fn set_cursor(&self, cursor: CursorIcon) {
        self.data().cursor.set(cursor);

        // Windows asks for the cursor again only when the pointer moves, so
        // apply a change at once while the pointer is over the window.
        if self.under_pointer() {
            // SAFETY: Shows a shared system cursor; the previous one is not
            // owned by us.
            unsafe { SetCursor(cursor::system_cursor(cursor)) };
        }
    }

    fn request_redraw(&self) {
        // An internal paint request produces exactly one WM_PAINT however
        // often it is made before the message is retrieved, so requests
        // coalesce, and it waits until the queue has no other messages, which
        // paces redraws behind input. Hidden windows receive no WM_PAINT;
        // showing a window invalidates it.
        // SAFETY: Marks this live window for painting; nothing is drawn now.
        unsafe { RedrawWindow(self.hwnd(), ptr::null(), ptr::null_mut(), RDW_INTERNALPAINT) };
    }

    fn pre_present_notify(&self) {
        // Presentation paces frames itself (DXGI's frame-latency wait, the
        // compositor clock or a timer), so there is nothing to prepare.
    }

    fn drag_window(&self) -> GuiResult<()> {
        pointer::start_system_drag(&self.data().pointer, self.hwnd(), None)
    }

    fn text_drag_source(&self) -> Option<&dyn crate::TextDragSource> {
        Some(self)
    }

    fn drag_resize_window(&self, direction: ResizeDirection) -> GuiResult<()> {
        pointer::start_system_drag(&self.data().pointer, self.hwnd(), Some(direction))
    }

    const IME_HINTS: ImeHint = ImeHint::NONE;

    fn request_ime_update(&self, _request: ImeRequest) -> Result<(), ImeRequestError> {
        // TSF reads scope, selection and geometry from the focused document.
        Err(ImeRequestError::NotSupported)
    }
}

/// Bring `hwnd` to the foreground.
///
/// Windows only lets a process take the foreground in certain situations
/// (for example, while it received the last input event). Simulating an Alt
/// key press and release first counts as such input, so the request is
/// honored even after another application had the foreground. winit's
/// Windows backend does the same; without it, focusing a window after a
/// background task finished would only flash its taskbar button. The
/// simulated key is a lone Alt tap, which applications ignore.
fn force_foreground(hwnd: HWND) {
    // SAFETY: Maps a virtual key code; no handles involved.
    let scan_code = unsafe { MapVirtualKeyW(u32::from(VK_MENU), MAPVK_VK_TO_VSC) } as u16;
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_LMENU,
                wScan: scan_code,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [
        key(KEYEVENTF_EXTENDEDKEY),
        key(KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP),
    ];

    // SAFETY: `inputs` holds `inputs.len()` initialized keyboard inputs of
    // the size passed. The window is live on this thread.
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            mem::size_of::<INPUT>() as i32,
        );
        SetForegroundWindow(hwnd);
    }
}

#[cfg(test)]
mod tests {
    use crate::{host::window::WindowIcon, platform::windowing::win32::window::*};
    use windows_sys::Win32::{
        Graphics::Gdi::DeleteObject,
        UI::WindowsAndMessaging::{GetIconInfo, HICON, ICONINFO},
    };

    #[test]
    fn a_windows_icon_lives_as_long_as_the_windows_reference_to_its_state() {
        fn alive(icon: HICON) -> bool {
            // SAFETY: An all-zero ICONINFO is valid output storage.
            let mut info: ICONINFO = unsafe { mem::zeroed() };

            // SAFETY: Queries the handle into local storage.
            if unsafe { GetIconInfo(icon, &mut info) } == 0 {
                return false;
            }

            // SAFETY: On success, GetIconInfo created these bitmaps for the
            // caller, which owns them and uses them nowhere else. A
            // monochrome icon has no color bitmap; deleting a null handle
            // does nothing.
            unsafe {
                DeleteObject(info.hbmMask);
                DeleteObject(info.hbmColor);
            }

            true
        }

        let source = WindowIcon::from_rgba(vec![255; 4 * 4 * 4], 4, 4).expect("valid RGBA");
        let icon = Icon::load(&source).expect("the system creates RGBA icons");

        let data = Rc::new(WindowData::new(Weak::new(), Frame::Decorated, None, None));
        let handle = data.icon.get_or_init(|| icon).raw();
        // What WM_NCCREATE takes and only WM_NCDESTROY releases.
        let window_reference = data.clone();

        // Dropping the owner's reference (as after DestroyWindow, failed or
        // not) keeps the icon while the window may still show it.
        drop(data);
        assert!(alive(handle));

        drop(window_reference);
        assert!(!alive(handle));
    }

    #[test]
    fn system_setting_changes_retheme_only_windows_following_the_system() {
        let data = WindowData::new(Weak::new(), Frame::Decorated, None, None);
        data.theme.set(WindowTheme::Light);

        // The system's theme (or high contrast) changed: a window following
        // it takes the new theme, once.
        assert_eq!(
            data.show_system_theme(Some(WindowTheme::Dark)),
            Some(WindowTheme::Dark)
        );
        assert_eq!(data.theme.get(), WindowTheme::Dark);
        assert_eq!(data.show_system_theme(Some(WindowTheme::Dark)), None);

        // Without a preference, windows are light.
        assert_eq!(data.show_system_theme(None), Some(WindowTheme::Light));
        assert_eq!(data.show_system_theme(Some(WindowTheme::Light)), None);

        // A window with its own theme keeps it whatever the system prefers.
        data.requested_theme.set(Some(WindowTheme::Dark));
        data.theme.set(WindowTheme::Dark);
        assert_eq!(data.system_theme_changed(), None);
        assert_eq!(data.theme.get(), WindowTheme::Dark);
        assert_eq!(data.effective_theme(), WindowTheme::Dark);
    }

    #[test]
    fn scale_factors_are_relative_to_96_dpi() {
        assert_eq!(scale_factor(96), 1.0);
        assert_eq!(scale_factor(144), 1.5);
        assert_eq!(scale_factor(192), 2.0);
    }

    #[test]
    fn a_window_that_no_longer_exists_is_at_96_dpi() {
        // A null handle names no window, as a destroyed one no longer does.
        assert_eq!(window_dpi(ptr::null_mut()), USER_DEFAULT_SCREEN_DPI);
    }

    #[test]
    fn wide_strings_are_nul_terminated_utf16() {
        assert_eq!(wide(""), [0]);
        assert_eq!(wide("é"), [0xE9, 0]);
        assert_eq!(wide("👩"), [0xD83D, 0xDC69, 0]);
    }
}
