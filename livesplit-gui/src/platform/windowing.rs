//! The contract every windowing backend implements for the runner and the
//! platform services: native windows ([`NativeWindowOps`]), the window events
//! a backend delivers ([`WindowEvent`]), and the callbacks its event loop makes
//! into the runner ([`EventHandler`]).
//!
//! The backend is selected at compile time as `platform::backend` (winit
//! everywhere today); the runner and the services name its concrete types and
//! call them through these traits, so the compiler checks each backend against
//! the same contract without dynamic dispatch. This module owns only the
//! contract. It deliberately does not own window management policy (the
//! runner's) or anything OS-specific (each OS's platform module's).
//!
//! Every method must be called on the UI thread that owns the event loop.
//! Native windows are reference counted; the runner's window state owns the
//! strong references that keep a window open, and other holders must release
//! theirs before the runner tears the window down.

use crate::{
    GuiResult, WindowId, WindowLevel, WindowTheme,
    input::{
        CursorIcon, ElementState, Ime, KeyEvent, ModifiersState, MouseButton, MouseScrollDelta,
        ScrollSource, TouchPhase,
    },
    platform::backend::EventLoop,
    window::ResizeDirection,
};
use dpi::{PhysicalPosition, PhysicalSize, Size};
use raw_window_handle::HasWindowHandle;

/// A native window as the runner and platform services use it.
///
/// Cloning shares the same native window. The raw handle lets OS-specific
/// services reach the window directly (an HWND on Windows); they must not
/// depend on the backend's own window type, so a native backend can replace
/// it. Methods mirror the requests the runner makes; queries the platform
/// cannot answer return `None`.
pub(crate) trait NativeWindowOps: HasWindowHandle + Clone {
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

    fn set_outer_position(&self, position: PhysicalPosition<i32>);

    /// The outer window's size, including decorations.
    fn outer_size(&self) -> PhysicalSize<u32>;

    /// The position and size of the monitor showing the window, if known.
    fn monitor_bounds(&self) -> Option<(PhysicalPosition<i32>, PhysicalSize<u32>)>;

    /// Only Windows presenters choose window styles from this, so only
    /// Windows backends provide it.
    #[cfg(target_os = "windows")]
    fn is_decorated(&self) -> bool;

    fn title(&self) -> String;

    fn set_title(&self, title: &str);

    /// None follows the system theme.
    fn set_theme(&self, theme: Option<WindowTheme>);

    fn set_window_level(&self, level: WindowLevel);

    fn set_visible(&self, visible: bool);

    fn is_minimized(&self) -> Option<bool>;

    fn has_focus(&self) -> bool;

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

    /// Let the user resize the window from `direction` with the pointer
    /// button pressed now.
    fn drag_resize_window(&self, direction: ResizeDirection) -> GuiResult<()>;
}

/// A window event as backends deliver it to the runner.
///
/// It carries only what the runner acts on. Backends drop everything else,
/// including the synthetic key presses some platforms generate when focus
/// moves (they reconcile key state rather than report user input), and
/// pointer buttons from devices other than a mouse. Input payloads use the
/// GUI's input types.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum WindowEvent {
    CloseRequested,
    Focused(bool),
    /// The drawable area's new size in physical pixels.
    Resized(PhysicalSize<u32>),
    /// The new number of physical pixels per logical pixel.
    ScaleFactorChanged(f64),
    /// The window moved on screen.
    Moved,
    /// Whether the window became fully hidden by other windows.
    Occluded(bool),
    /// The system's light/dark preference for window chrome changed.
    ThemeChanged(WindowTheme),
    /// The backend is ready for the window's next frame.
    RedrawRequested,
    /// The pointer moved, in physical pixels relative to the drawable area.
    PointerMoved(PhysicalPosition<f64>),
    PointerLeft,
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
    Keyboard(KeyEvent),
    ModifiersChanged(ModifiersState),
    Ime(Ime),
}

/// What a backend's event loop drives: the runner. Every call happens on the
/// UI thread from inside the backend's event loop, one at a time.
pub(crate) trait EventHandler {
    /// The application started or resumed.
    fn resumed(&mut self, event_loop: &EventLoop);

    /// Windows and their surfaces may now be created.
    fn surfaces_ready(&mut self, event_loop: &EventLoop);

    /// The platform took the surfaces away (suspension); release them.
    fn surfaces_lost(&mut self);

    /// The backend handled every pending event and is about to wait.
    fn about_to_wait(&mut self, event_loop: &EventLoop);

    fn window_event(&mut self, event_loop: &EventLoop, window: WindowId, event: WindowEvent);

    /// A wake handle was used: background work or a timer needs attention.
    fn wake(&mut self, event_loop: &EventLoop);

    /// The platform's text system asked for a standard editing action by name
    /// (an AppKit key binding selector, such as `deleteBackward:`), for the
    /// key it is interpreting. Only macOS has such bindings.
    fn key_binding(&mut self, event_loop: &EventLoop, window: WindowId, action: &str);
}
