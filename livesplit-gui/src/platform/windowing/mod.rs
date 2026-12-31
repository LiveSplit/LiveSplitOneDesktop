//! The contract every windowing backend implements for the runner and the
//! platform services: native windows ([`NativeWindowOps`]), the window events
//! a backend delivers ([`WindowEvent`]), and the callbacks its event loop makes
//! into the runner ([`EventHandler`]).
//!
//! The backend is selected at compile time as `platform::backend` (Win32 on
//! Windows, winit elsewhere; see `platform`); the runner and the services name
//! its concrete types and call them through these traits, so the compiler
//! checks each backend against the same contract without dynamic dispatch.
//! This module owns only the contract. It deliberately does not own window
//! management policy (the runner's) or anything OS-specific (each OS's
//! platform module's).
//!
//! Every method must be called on the UI thread that owns the event loop.
//! Native windows are reference counted; the runner's window state owns the
//! strong references that keep a window open, and other holders must release
//! theirs before the runner tears the window down.

pub(crate) mod handles;
#[cfg(all(test, target_os = "windows"))]
pub(crate) mod test_support;
pub(crate) mod win32;
#[cfg(winit_backend)]
pub(crate) mod winit;

use crate::{
    FileDrop, GuiResult, TextDrop, WakeHandle, WindowDefinition, WindowId, WindowLevel,
    WindowTheme,
    host::window::{ResizeDirection, anchor::PopupAnchor},
    interaction::events::{
        CursorIcon, ElementState, Ime, ImeHint, ImeSurrounding, KeyEvent, ModifiersState,
        MouseButton, MouseScrollDelta, Navigation, ScrollSource, TouchPhase,
    },
    platform::{
        backend::{EventLoop, NativeWindow},
        window::popup::{PopupHandle, PopupRole},
    },
};
use dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize, Size};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use std::{fmt, rc::Rc, time::Instant};

/// A native service that edits the retained widget directly. It shares the
/// runner's native edit delivery order, while the widget still draws its caret.
pub(crate) trait RetainedTextService {
    fn sync(
        &self,
        editing: Option<&crate::EditingContext>,
        geometry: Option<&NativeWindow>,
        wake: &WakeHandle,
    );
    fn pending(&self) -> bool;
    fn drain(&self) -> Option<crate::text::editor::native::Edit>;
    fn finish(&self);
    fn layout_changed(&self);
}

/// A native window as the runner and platform services use it.
///
/// Cloning shares the same native window. The raw handle lets OS-specific
/// services reach the window directly (an HWND on Windows); they must not
/// depend on the backend's own window type, so a native backend can replace
/// it. Methods mirror the requests the runner makes; queries the platform
/// cannot answer return `None`.
pub(crate) trait NativeWindowOps: HasWindowHandle + Clone {
    const RETAINED_TEXT_STORE: bool = false;

    fn retained_text_service(&self) -> Option<&dyn RetainedTextService> {
        None
    }

    fn id(&self) -> WindowId;

    /// Physical pixels per logical pixel.
    fn scale_factor(&self) -> f64;

    /// The drawable area's size in physical pixels, excluding decorations.
    fn surface_size(&self) -> PhysicalSize<u32>;

    /// Ask for a new drawable size. Returns the size when the platform applied
    /// it at once; otherwise a resize event follows (or never comes, if the
    /// platform refused).
    fn request_surface_size(&self, size: Size) -> Option<PhysicalSize<u32>>;

    /// The drawable area's origin relative to the outer window's origin.
    fn surface_position(&self) -> PhysicalPosition<i32>;

    /// The outer window's screen position, where the platform exposes one
    /// (Wayland does not).
    fn outer_position(&self) -> Option<PhysicalPosition<i32>>;

    /// An anchored popup's configured position in its parent's logical units,
    /// when the backend exposes relative positions instead of desktop ones.
    /// Ordinary windows and backends with desktop geometry return None.
    fn popup_parent_position(&self) -> Option<LogicalPosition<f64>> {
        None
    }

    fn set_outer_position(&self, position: PhysicalPosition<i32>);

    /// The outer window's size, including decorations.
    fn outer_size(&self) -> PhysicalSize<u32>;

    /// What the backend knows about the monitor showing the window.
    fn monitor_bounds(&self) -> MonitorBounds;

    /// The area the backend uses when fitting popups, in physical screen
    /// pixels. Work-area reservations (taskbars, Dock) must constrain sizing
    /// as well as placement. Backends without that capability use the monitor.
    fn popup_area(&self) -> MonitorBounds {
        self.monitor_bounds()
    }

    /// Only Windows presenters choose window styles from this, so only
    /// Windows backends provide it.
    #[cfg(target_os = "windows")]
    fn is_decorated(&self) -> bool;

    fn title(&self) -> String;

    fn set_title(&self, title: &str);

    /// None follows the system theme.
    fn set_theme(&self, theme: Option<WindowTheme>);

    /// Sets how the native window participates in fullscreen Spaces.
    /// Note: Backends without separate fullscreen Space membership keep their
    /// established window behavior. This does not raise or focus a window.
    fn set_fullscreen_mode(&self, _mode: crate::FullscreenMode) {}

    /// Give clicked windows keyboard focus unless the timer should leave the game active.
    /// Note: Called only for admitted presses, after native/owned modal guards.
    /// Most backends already activate ordinary windows natively.
    fn activate_on_pointer_press(&self) {}

    fn set_window_level(&self, level: WindowLevel);

    fn set_visible(&self, visible: bool);

    fn is_minimized(&self) -> Option<bool>;

    fn has_focus(&self) -> bool;

    /// Whether this popup opened with an explicit grab whose dismissal the
    /// backend reports through CloseRequested, independently of keyboard focus.
    fn uses_popup_grab(&self) -> bool {
        false
    }

    /// Whether the window accepts user input. Owners of an open modal dialog
    /// are disabled; only Windows has per-window input enabling, so only
    /// Windows backends provide it, and elsewhere the runner's event routing
    /// alone enforces modality.
    #[cfg(target_os = "windows")]
    fn set_input_enabled(&self, enabled: bool);

    /// Bring the window to the front and give it keyboard focus.
    fn focus_window(&self);

    fn set_cursor(&self, cursor: CursorIcon);

    /// Ask for a redraw event. Several requests before it arrives coalesce.
    fn request_redraw(&self);

    /// Tell the backend a frame is about to be presented, right before the
    /// presenter submits it, so it can pace the next redraw event.
    fn pre_present_notify(&self);

    /// Let the user move the window with the pointer button pressed now.
    fn drag_window(&self) -> GuiResult<()>;

    /// Native text transfer for an outgoing drag, if this backend provides it.
    fn text_drag_source(&self) -> Option<&dyn crate::TextDragSource> {
        None
    }

    /// Let the user resize the window from `direction` with the pointer
    /// button pressed now.
    fn drag_resize_window(&self, direction: ResizeDirection) -> GuiResult<()>;

    /// Hints this backend can convey. The runner compares only these bits so
    /// switching fields with the same native hints leaves composition alone.
    const IME_HINTS: ImeHint;

    /// Start, update or end the window's input-method session. The backend
    /// reports when the platform's session was already in the other state,
    /// so the caller can repair its own view of it.
    fn request_ime_update(&self, request: ImeRequest) -> Result<(), ImeRequestError>;
}

/// The caret's logical rectangle, where input-method candidate windows open.
pub(crate) type ImeArea = (LogicalPosition<f64>, LogicalSize<f64>);

/// An input-method session request for one window. The hint tells the input
/// method how to treat the content, and the surrounding text is what it may
/// read around the caret: an empty excerpt for secret fields and for content
/// without text. Backends whose protocol has no surrounding text ignore it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ImeRequest {
    Enable {
        hint: ImeHint,
        area: ImeArea,
        surrounding: Rc<ImeSurrounding>,
    },
    /// Update the caret area, and the hint and surrounding text when there
    /// are new ones.
    Update {
        hint: Option<ImeHint>,
        area: ImeArea,
        surrounding: Option<Rc<ImeSurrounding>>,
    },
    Disable,
}

/// What a backend knows about the monitor showing a window.
///
/// A monitor whose bounds are unknown differs from no monitor at all: callers
/// fall back to another window's monitor only when there is none, rather than
/// constrain a window to a monitor it may not be on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MonitorBounds {
    /// The backend cannot tell which monitor shows the window.
    #[cfg_attr(
        all(win32_backend, not(test)),
        expect(
            dead_code,
            reason = "Windows always finds the monitor nearest to a window"
        )
    )]
    NoMonitor,
    /// A monitor shows the window, but its position or size is unknown
    /// (Wayland, for example, reports no monitor positions).
    Unknown,
    /// The monitor's position and size, in physical pixels.
    Known(PhysicalPosition<i32>, PhysicalSize<u32>),
}

impl MonitorBounds {
    /// The bounds, if they are known.
    pub(crate) fn known(self) -> Option<(PhysicalPosition<i32>, PhysicalSize<u32>)> {
        match self {
            Self::Known(position, size) => Some((position, size)),
            Self::NoMonitor | Self::Unknown => None,
        }
    }
}

/// Why the platform refused an input-method request.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ImeRequestError {
    /// The session was not enabled (for an update or disable).
    #[cfg_attr(
        all(win32_backend, not(test)),
        expect(
            dead_code,
            reason = "only a window-system IME negotiates session changes"
        )
    )]
    NotEnabled,
    /// The session was already enabled (for an enable).
    #[cfg_attr(
        all(win32_backend, not(test)),
        expect(
            dead_code,
            reason = "only a window-system IME negotiates session changes"
        )
    )]
    AlreadyEnabled,
    /// The platform's input method cannot do this, which some window systems
    /// legitimately report.
    NotSupported,
    /// Any other refusal, described for diagnostics.
    #[cfg(winit_backend)]
    Other(String),
}

impl fmt::Display for ImeRequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotEnabled => f.write_str("the input method is not enabled"),
            Self::AlreadyEnabled => f.write_str("the input method is already enabled"),
            Self::NotSupported => f.write_str("the input method does not support this"),
            #[cfg(winit_backend)]
            Self::Other(error) => f.write_str(error),
        }
    }
}

/// What presentation needs from a window before it is created, because it
/// cannot be changed afterwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct SurfaceRequirements {
    /// Ask Windows not to allocate a redirection bitmap: GPU presentation
    /// composes through DirectComposition, so the bitmap would go unused. Other
    /// platforms have no such bitmap.
    pub(crate) no_redirection_bitmap: bool,
}

/// Everything a backend needs to create one of the application's windows.
/// The window is created hidden; the runner shows it after setting it up.
pub(crate) struct WindowSpec<'a> {
    pub(crate) definition: &'a WindowDefinition,
    /// The window owning this one (for dialogs), if it is open.
    pub(crate) owner: Option<&'a NativeWindow>,
    /// Whether the native window needs per-pixel alpha, which may be more
    /// than the definition asked for when the presenter must preserve alpha.
    #[cfg_attr(
        win32_backend,
        expect(
            dead_code,
            reason = "Windows presentation provides alpha itself, so Win32 windows need no hint"
        )
    )]
    pub(crate) transparent: bool,
    pub(crate) surface: SurfaceRequirements,
}

pub(crate) struct PopupSpec {
    #[cfg_attr(
        win32_backend,
        expect(dead_code, reason = "only X11 window managers distinguish popup roles")
    )]
    pub(crate) role: PopupRole,
    /// Whether to request native focus on backends that transfer it.
    #[cfg_attr(
        win32_backend,
        expect(dead_code, reason = "Win32 always hosts popup input in the owner")
    )]
    pub(crate) wants_focus: bool,
    pub(crate) logical_size: LogicalSize<f64>,
    /// What the popup must clear when it flips around its anchor.
    pub(crate) anchor: PopupAnchor,
    /// Screen position, for backends that place popups in screen space.
    #[cfg_attr(
        all(win32_backend, not(test)),
        expect(
            dead_code,
            reason = "only placement tests compare the desktop fallback on Win32"
        )
    )]
    pub(crate) screen_position: PhysicalPosition<i32>,
    /// The owner token the popup content captured from its window.
    pub(crate) native_owner: Option<PopupHandle>,
    pub(crate) surface: SurfaceRequirements,
}

/// The event-loop services the runner uses while handling a callback.
///
/// A backend lends its event loop only for the duration of a callback. The
/// display handle lets platform policy tell display protocols apart (X11 or
/// Wayland) without naming the backend.
pub(crate) trait EventLoopOps: HasDisplayHandle {
    fn create_window(&self, spec: &WindowSpec<'_>) -> GuiResult<NativeWindow>;

    /// A compositor may decline a popup before it maps. In that case the owner
    /// stays live and receives neither a child window nor a close event.
    fn create_popup(
        &self,
        spec: &PopupSpec,
        parent: &NativeWindow,
    ) -> GuiResult<Option<NativeWindow>>;

    /// End the event loop after the current callback.
    fn exit(&self);

    /// Wait for events, but wake no later than `deadline` if there is one.
    fn wait_until(&self, deadline: Option<Instant>);

    /// The system's light/dark preference for window chrome, if known.
    fn system_theme(&self) -> Option<WindowTheme>;

    /// A handle any thread can use to wake this event loop.
    fn waker(&self) -> WakeHandle;

    /// Whether the handler asked the loop to exit. The Windows desktop tests
    /// check that the runner did not exit during a scripted step.
    #[cfg(all(test, target_os = "windows"))]
    fn exiting(&self) -> bool;
}

/// A window event as backends deliver it to the runner.
///
/// It carries only what the runner acts on. Backends drop everything else,
/// including the synthetic key presses some platforms generate when focus
/// moves (they reconcile key state rather than report user input). Pointer
/// buttons from devices other than a mouse arrive without their details (see
/// [`WindowEvent::OtherPointerButton`]). Input payloads use the GUI's input
/// types.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum WindowEvent {
    CloseRequested,
    /// The OS recognized a history action, independently of its input device.
    Navigate(Navigation),
    Focused(bool),
    /// The whole native window family lost activation, even if one of its
    /// popups still has keyboard focus.
    #[cfg_attr(
        all(win32_backend, not(test)),
        expect(dead_code, reason = "only Wayland reports toplevel deactivation")
    )]
    ToplevelDeactivated,
    /// The drawable area's new size in physical pixels.
    Resized(PhysicalSize<u32>),
    /// The new number of physical pixels per logical pixel.
    ScaleFactorChanged(f64),
    /// The window moved on screen.
    Moved,
    /// Whether the window became fully hidden by other windows.
    #[cfg_attr(
        win32_backend,
        expect(
            dead_code,
            reason = "Windows reports no occlusion; winit's Windows backend never sent it either"
        )
    )]
    Occluded(bool),
    /// The system's light/dark preference for window chrome changed.
    ThemeChanged(WindowTheme),
    /// The backend is ready for the window's next frame.
    RedrawRequested,
    /// The pointer moved, in physical pixels relative to the drawable area.
    PointerMoved(PhysicalPosition<f64>),
    PointerLeft,
    /// The user pressed the native window frame. This dismisses an owned popup
    /// without delivering a fictitious click inside the owner's content.
    #[cfg_attr(
        all(winit_backend, not(test)),
        expect(dead_code, reason = "winit does not report native frame presses")
    )]
    FramePressed,
    MouseInput {
        state: ElementState,
        button: MouseButton,
        /// Physical pixels relative to the drawable area.
        position: PhysicalPosition<f64>,
    },
    MouseWheel {
        delta: MouseScrollDelta,
        phase: TouchPhase,
        source: ScrollSource,
    },
    /// A button of a pointer device the GUI takes no input from (a touch
    /// contact or a pen) changed state. Content never sees it, but a press
    /// still commits an input-method composition and brings a blocking dialog
    /// forward, as any press on a blocked window does: a touch on an owner
    /// window may arrive with no focus or move event before it.
    #[cfg_attr(
        all(win32_backend, not(test)),
        expect(
            dead_code,
            reason = "Windows turns touch and pen into mouse input for this backend"
        )
    )]
    OtherPointerButton {
        state: ElementState,
    },
    Keyboard(KeyEvent),
    ModifiersChanged(ModifiersState),
    #[cfg_attr(
        all(win32_backend, not(test)),
        expect(
            dead_code,
            reason = "TSF edits the focused document directly; other backends send IME events"
        )
    )]
    Ime(Ime),
}

/// Synchronous drag input. Unlike queued native events, the drop must be
/// acknowledged during this callback or rejected without changing the model.
#[derive(Clone, Copy)]
pub(crate) enum DragEvent<'a> {
    Text(TextDrop<'a>),
    File(FileDrop<'a>),
    Leave,
}

/// What a backend's event loop drives: the runner. Every call happens on the
/// UI thread from inside the backend's event loop, one at a time.
pub(crate) trait EventHandler {
    /// Resolve the live owner before using window-local input state. A window
    /// may have been closed by the event that requested a drag.
    #[cfg(winit_backend)]
    fn native_window(&self, id: WindowId) -> Option<&NativeWindow>;

    /// Hit-test or insert synchronously so native drag negotiation uses the
    /// same clipped geometry and editing policy as pointer input.
    fn drag_target(&mut self, _event_loop: &EventLoop, _window: WindowId, _event: DragEvent<'_>) {}

    /// The application started or resumed.
    fn resumed(&mut self, event_loop: &EventLoop);

    /// The foreground application changed. Backends aggregate transfers among
    /// their own windows before notifying the application.
    #[cfg_attr(
        not(any(win32_backend, target_os = "linux")),
        expect(
            dead_code,
            reason = "AppKit publishes activation through its application delegate"
        )
    )]
    fn activation_changed(&mut self, _active: bool) {}

    /// Whether an interactive popup needs clicks outside an unfocused owner.
    #[cfg_attr(
        not(target_os = "linux"),
        expect(dead_code, reason = "only X11 needs a scoped outside-click listener")
    )]
    fn has_interactive_popup(&self) -> bool {
        false
    }

    /// An X11 button press can land on the desktop without changing focus.
    /// The last pointer target may already have closed by the time it is used.
    #[cfg_attr(
        not(winit_backend),
        expect(dead_code, reason = "only X11 observes untargeted presses")
    )]
    fn dismiss_popups_if_outside(&mut self, _target: Option<WindowId>) {}

    /// Windows and their surfaces may now be created.
    fn surfaces_ready(&mut self, event_loop: &EventLoop);

    /// The platform took the surfaces away (suspension); release them.
    #[cfg_attr(
        win32_backend,
        expect(dead_code, reason = "Windows never takes window surfaces away")
    )]
    fn surfaces_lost(&mut self);

    /// The backend handled every pending event and is about to wait.
    fn about_to_wait(&mut self, event_loop: &EventLoop);

    fn window_event(&mut self, event_loop: &EventLoop, window: WindowId, event: WindowEvent);

    /// A wake handle was used: background work or a timer needs attention.
    fn wake(&mut self, event_loop: &EventLoop);

    /// The platform's text system asked for a standard editing action by name
    /// (an AppKit key binding selector, such as `deleteBackward:`), for the
    /// key it is interpreting. Only macOS has such bindings.
    #[cfg_attr(
        win32_backend,
        expect(dead_code, reason = "only macOS has key bindings")
    )]
    fn key_binding(&mut self, event_loop: &EventLoop, window: WindowId, action: &str);
}
