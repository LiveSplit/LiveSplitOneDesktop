//! The GUI's view of a native window: its identity, the handle content
//! receives with events, the requests content may make of it, and the
//! vocabulary applications describe their windows with.
//!
//! This module owns the backend-neutral window vocabulary. It deliberately
//! exposes only what widgets and applications need (identity, scale, size and
//! the start of a move or resize), not window management, which belongs to the
//! runner and its windowing backend. The runner lends [`Window`] to content
//! on the UI thread. Callers use it only for the duration of
//! the event or callback that lent it. Backends translate the descriptive types
//! (level, buttons, theme, icon) when they create or update a native window.

pub(crate) mod anchor;

use crate::{
    GuiResult,
    graphics::text::TextAntialiasing,
    interaction::events::{CursorIcon, NavigationAvailability},
};
use dpi::{LogicalPosition, PhysicalPosition, PhysicalSize, Size};
use std::{io, rc::Rc, sync::Arc};

/// Operations available to content for the duration of a borrowed window event.
/// Implementations run on the window's UI thread. Coordinate queries preserve
/// the distinction between an unavailable desktop origin and the fallback origin.
pub(crate) trait ContentWindowOps {
    fn text_drag_source(&self) -> Option<&dyn crate::TextDragSource> {
        None
    }

    fn title(&self) -> String;
    fn id(&self) -> WindowId;
    fn scale_factor(&self) -> f64;
    fn surface_size(&self) -> PhysicalSize<u32>;
    fn drag_window(&self) -> GuiResult<()>;
    fn drag_resize_window(&self, direction: ResizeDirection) -> GuiResult<()>;
    fn surface_screen_position(&self) -> PhysicalPosition<i32>;
    fn known_surface_screen_position(&self) -> Option<PhysicalPosition<i32>>;
    fn popup_parent_position(&self) -> Option<LogicalPosition<f64>>;
    fn popup_area(&self) -> Option<(PhysicalPosition<i32>, PhysicalSize<u32>)>;
}

/// A native window lent to content for one event or callback.
///
/// It holds a strong reference to the backend's window but no other state;
/// the runner's window state owns the window's lifetime. Content only ever
/// borrows it, and it is deliberately not `Clone`: a copy content kept would
/// keep the native window open after the runner removed the window, alive but
/// no longer managed.
///
/// ```compile_fail
/// fn keep(window: &livesplit_gui::Window) -> livesplit_gui::Window {
///     window.clone()
/// }
/// ```
pub struct Window {
    ops: Rc<dyn ContentWindowOps>,
}

impl Window {
    /// Native outgoing text drag support for this window, when available.
    pub fn text_drag_source(&self) -> Option<&dyn crate::TextDragSource> {
        self.ops.text_drag_source()
    }

    pub(crate) fn new(ops: Rc<dyn ContentWindowOps>) -> Self {
        Self { ops }
    }

    /// Another handle to the same window, for the runner, which lends one
    /// while its own window state is borrowed. Content cannot call it (see
    /// the type's documentation).
    pub(crate) fn duplicate(&self) -> Self {
        Self {
            ops: self.ops.clone(),
        }
    }

    /// The title, for accessibility. Content sets titles through its window
    /// definition rather than here.
    pub(crate) fn title(&self) -> String {
        self.ops.title()
    }

    pub fn id(&self) -> WindowId {
        self.ops.id()
    }

    /// Physical pixels per logical pixel.
    pub fn scale_factor(&self) -> f64 {
        self.ops.scale_factor()
    }

    /// The drawable area's size in physical pixels, excluding decorations.
    pub fn surface_size(&self) -> PhysicalSize<u32> {
        self.ops.surface_size()
    }

    /// Let the user move the window with the pointer button that is pressed
    /// right now. Call it only while handling that press.
    pub fn drag_window(&self) -> GuiResult<()> {
        self.ops.drag_window()
    }

    /// Let the user resize the window from `direction` with the pointer button
    /// that is pressed right now. Call it only while handling that press.
    pub fn drag_resize_window(&self, direction: ResizeDirection) -> GuiResult<()> {
        self.ops.drag_resize_window(direction)
    }

    /// The screen position of the drawable area's origin, where popup anchors
    /// are measured from.
    pub(crate) fn surface_screen_position(&self) -> PhysicalPosition<i32> {
        self.ops.surface_screen_position()
    }

    /// Where the surface starts on screen, if the platform tells where its
    /// windows are; Wayland does not.
    pub(crate) fn known_surface_screen_position(&self) -> Option<PhysicalPosition<i32>> {
        self.ops.known_surface_screen_position()
    }

    pub(crate) fn popup_parent_position(&self) -> Option<LogicalPosition<f64>> {
        self.ops.popup_parent_position()
    }

    /// The backend's usable popup placement area, if known. Sizing against the
    /// same area as native placement keeps taskbars from hiding scrollable rows.
    pub(crate) fn popup_area(&self) -> Option<(PhysicalPosition<i32>, PhysicalSize<u32>)> {
        self.ops.popup_area()
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct WindowKey(u64);

impl WindowKey {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn raw(self) -> u64 {
        self.0
    }
}

/// How an application wants one of its windows to look and behave. The
/// runner creates the native window from this and keeps it in sync with the
/// title, theme and level of later definitions; the remaining fields apply
/// only when the window is created.
pub struct WindowDefinition {
    pub key: WindowKey,
    /// Updated with the editor so native commands reflect this window's history.
    pub navigation: NavigationAvailability,
    /// The title bar and task switcher text.
    pub title: String,
    /// The drawable area's initial size. None lets the platform choose.
    pub surface_size: Option<Size>,
    /// The smallest drawable area the user may resize the window to.
    pub min_surface_size: Option<Size>,
    pub resizable: bool,
    /// Whether the platform draws a title bar and frame. Without them, content
    /// draws its own chrome and starts moves and resizes through [`crate::Window`].
    pub decorations: bool,
    pub buttons: WindowButtons,
    pub icon: Option<WindowIcon>,
    /// Request per-pixel alpha on supported backends when creating the window.
    /// The backend decides how: Windows presentation manages its own
    /// composition styles rather than the native window's transparency hint.
    pub transparent: bool,
    /// The window's text antialiasing preference (subpixel by default, where
    /// the backend and an opaque surface allow it).
    pub text_antialiasing: TextAntialiasing,
    pub theme: Option<WindowTheme>,
    pub window_level: WindowLevel,
    /// Creation-time eligibility to overlay other applications' fullscreen
    /// windows when raised to [`WindowLevel::AlwaysOnTop`]. Backends may need a
    /// different native window type; this does not itself raise the window.
    pub fullscreen_overlay: bool,
    /// Space participation is independent of temporary stacking changes.
    pub fullscreen_mode: FullscreenMode,
    pub owner: Option<WindowKey>,
    pub modal: bool,
    pub show_in_taskbar: bool,
}

impl WindowDefinition {
    /// A resizable, decorated window with every title bar button, no icon
    /// and a platform-chosen size.
    pub fn new(key: WindowKey, title: impl Into<String>) -> Self {
        Self {
            key,
            title: title.into(),
            navigation: NavigationAvailability::default(),
            surface_size: None,
            min_surface_size: None,
            resizable: true,
            decorations: true,
            buttons: WindowButtons::default(),
            icon: None,
            transparent: false,
            text_antialiasing: TextAntialiasing::Subpixel,
            theme: None,
            window_level: WindowLevel::Normal,
            fullscreen_overlay: false,
            fullscreen_mode: FullscreenMode::Disabled,
            owner: None,
            modal: false,
            show_in_taskbar: true,
        }
    }

    pub const fn navigation(mut self, availability: NavigationAvailability) -> Self {
        self.navigation = availability;
        self
    }

    pub fn surface_size(mut self, size: impl Into<Size>) -> Self {
        self.surface_size = Some(size.into());
        self
    }

    pub fn min_surface_size(mut self, size: impl Into<Size>) -> Self {
        self.min_surface_size = Some(size.into());
        self
    }

    pub const fn resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }

    pub const fn decorations(mut self, decorations: bool) -> Self {
        self.decorations = decorations;
        self
    }

    pub fn icon(mut self, icon: Option<WindowIcon>) -> Self {
        self.icon = icon;
        self
    }

    pub const fn transparent(mut self, transparent: bool) -> Self {
        self.transparent = transparent;
        self
    }

    pub const fn text_antialiasing(mut self, text_antialiasing: TextAntialiasing) -> Self {
        self.text_antialiasing = text_antialiasing;
        self
    }

    pub const fn theme(mut self, theme: Option<WindowTheme>) -> Self {
        self.theme = theme;
        self
    }

    pub const fn window_level(mut self, window_level: WindowLevel) -> Self {
        self.window_level = window_level;
        self
    }

    /// Allow this window to overlay fullscreen applications while always on top.
    /// Set this independently of its current level: native window types are
    /// selected at creation. macOS uses a nonactivating panel; other backends
    /// preserve their ordinary window type and stacking behavior.
    pub const fn fullscreen_overlay(mut self, fullscreen_overlay: bool) -> Self {
        self.fullscreen_overlay = fullscreen_overlay;
        self
    }

    pub const fn owner(mut self, owner: WindowKey) -> Self {
        self.owner = Some(owner);
        self
    }

    pub const fn modal(mut self, modal: bool) -> Self {
        self.modal = modal;
        self
    }

    pub const fn show_in_taskbar(mut self, show_in_taskbar: bool) -> Self {
        self.show_in_taskbar = show_in_taskbar;
        self
    }

    pub fn dialog(mut self, owner: WindowKey) -> Self {
        self.owner = Some(owner);
        self.modal = true;
        self.show_in_taskbar = false;
        // Modal dialogs are transient task-focused surfaces that should not
        // become independent top-level windows in the window manager. Allowing
        // maximize/minimize on modal children leads to surprising UX (for
        // example: minimizing the dialog while the owner stays blocked, or
        // maximizing tiny confirmation prompts into mostly empty windows).
        // We normalize this here so every caller of `.dialog(...)` gets
        // consistent behavior without duplicating platform-window attributes
        // in each individual dialog implementation.
        self.buttons = WindowButtons::CLOSE;
        self
    }
}

/// Identifies one native window, including popups, for as long as it exists.
///
/// Identifiers come from the windowing backend and may be reused after a window
/// closes, so content must not retain them beyond the window's lifetime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowId(usize);

impl WindowId {
    /// Wrap a backend's raw identifier. Only backends (and tests that need
    /// distinct stand-ins) create identifiers; content receives them.
    pub(crate) const fn from_raw(id: usize) -> Self {
        Self(id)
    }

    /// The backend's raw identifier. Only desktop tests need it, to address
    /// the fixture on its own backend (winit event identity or Win32 HWND).
    #[cfg(test)]
    pub(crate) const fn into_raw(self) -> usize {
        self.0
    }
}

/// The edge or corner a window is resized from, for
/// [`Window::drag_resize_window`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResizeDirection {
    East,
    North,
    NorthEast,
    NorthWest,
    South,
    SouthEast,
    SouthWest,
    West,
}

/// The pointer shape that shows a resize from this edge or corner.
impl From<ResizeDirection> for CursorIcon {
    fn from(direction: ResizeDirection) -> Self {
        match direction {
            ResizeDirection::East => CursorIcon::EResize,
            ResizeDirection::North => CursorIcon::NResize,
            ResizeDirection::NorthEast => CursorIcon::NeResize,
            ResizeDirection::NorthWest => CursorIcon::NwResize,
            ResizeDirection::South => CursorIcon::SResize,
            ResizeDirection::SouthEast => CursorIcon::SeResize,
            ResizeDirection::SouthWest => CursorIcon::SwResize,
            ResizeDirection::West => CursorIcon::WResize,
        }
    }
}

/// How an overlay-capable window participates alongside fullscreen applications.
/// This changes Space membership, not stacking or application modality.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FullscreenMode {
    /// Ordinary desktop membership, including when Always On Top is disabled.
    #[default]
    Disabled,
    /// Follow the active Space, including other applications' fullscreen Spaces.
    Overlay,
    /// Join the current fullscreen Space for an editor or dialog without
    /// following the timer across every desktop Space.
    Auxiliary,
}

/// Where a window stacks relative to other applications' windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WindowLevel {
    #[default]
    Normal,
    /// Above ordinary windows, as for an always-on-top timer.
    AlwaysOnTop,
}

/// The light or dark variant of native window chrome (title bars, materials
/// behind popups), as the system reports it or a window requests it. Content
/// colors are chosen separately through `theme::Appearance`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowTheme {
    Light,
    Dark,
}

bitflags::bitflags! {
    /// The title bar buttons a window enables, where the platform has them.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct WindowButtons: u8 {
        const CLOSE = 1 << 0;
        const MINIMIZE = 1 << 1;
        const MAXIMIZE = 1 << 2;
    }
}

impl Default for WindowButtons {
    fn default() -> Self {
        Self::all()
    }
}

/// A window's icon, shown in its title bar and task switcher.
///
/// Cloning shares the image, so applications can cache one icon and hand it
/// to every window definition without copying pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowIcon(Arc<IconSource>);

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum IconSource {
    Rgba {
        rgba: Box<[u8]>,
        width: u32,
        height: u32,
    },
    Resource(u16),
}

/// Bytes per pixel of RGBA icon data: one byte each for red, green, blue and
/// alpha.
const RGBA_BYTES_PER_PIXEL: usize = 4;

impl WindowIcon {
    /// An icon from straight (not premultiplied) RGBA pixels, row by row from
    /// the top. Fails when the data does not hold exactly `width` by `height`
    /// pixels.
    pub fn from_rgba(rgba: Vec<u8>, width: u32, height: u32) -> GuiResult<Self> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(RGBA_BYTES_PER_PIXEL));

        if expected != Some(rgba.len()) {
            return Err(io::Error::other(format!(
                "a {width}x{height} RGBA icon needs {expected:?} bytes, not {}",
                rgba.len()
            ))
            .into());
        }

        Ok(Self(Arc::new(IconSource::Rgba {
            rgba: rgba.into_boxed_slice(),
            width,
            height,
        })))
    }

    /// The icon resource with this ordinal in the executable. Only Windows
    /// executables carry icon resources; backends elsewhere show no icon.
    pub fn from_resource(ordinal: u16) -> Self {
        Self(Arc::new(IconSource::Resource(ordinal)))
    }

    pub(crate) fn source(&self) -> &IconSource {
        &self.0
    }
}

#[cfg(any(test, feature = "test-support"))]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Probe {
        id_queries: std::cell::Cell<usize>,
        popup_geometry: Option<(PhysicalPosition<i32>, f64)>,
    }

    impl ContentWindowOps for Probe {
        fn id(&self) -> WindowId {
            self.id_queries.set(self.id_queries.get() + 1);
            WindowId::from_raw(42)
        }

        fn title(&self) -> String {
            unreachable!("borrowing a window must not query the backend")
        }

        fn scale_factor(&self) -> f64 {
            self.popup_geometry
                .expect("only popup tests supply a window scale factor")
                .1
        }

        fn surface_size(&self) -> PhysicalSize<u32> {
            unreachable!("borrowing a window must not query the backend")
        }

        fn drag_window(&self) -> GuiResult<()> {
            unreachable!("borrowing a window must not query the backend")
        }

        fn drag_resize_window(&self, _direction: ResizeDirection) -> GuiResult<()> {
            unreachable!("borrowing a window must not query the backend")
        }

        fn surface_screen_position(&self) -> PhysicalPosition<i32> {
            self.popup_geometry
                .expect("only popup tests supply a window screen position")
                .0
        }

        fn known_surface_screen_position(&self) -> Option<PhysicalPosition<i32>> {
            unreachable!("borrowing a window must not query the backend")
        }

        fn popup_parent_position(&self) -> Option<LogicalPosition<f64>> {
            unreachable!("borrowing a window must not query the backend")
        }

        fn popup_area(&self) -> Option<(PhysicalPosition<i32>, PhysicalSize<u32>)> {
            self.popup_geometry
                .expect("only popup tests query monitor bounds");
            // The test window has a screen position but no attached monitor.
            None
        }
    }

    impl Window {
        /// Lend pointer events a window identity without creating a native window.
        /// The probe rejects geometry and desktop operations, which makes these
        /// tests exercise only the widget's own laid-out rectangles.
        pub fn for_widget_test() -> Self {
            Self::new(Rc::new(Probe::default()))
        }

        /// Supply both coordinate systems for popup requests without a native
        /// window. Window management still fails if the test invokes it.
        pub fn for_popup_test() -> Self {
            Self::new(Rc::new(Probe {
                popup_geometry: Some((PhysicalPosition::new(0, 0), 1.0)),
                ..Probe::default()
            }))
        }
    }

    #[test]
    fn dispatch_reuses_the_registered_view_without_querying_native_state() {
        let probe = Rc::new(Probe::default());
        let registered = Window::new(probe.clone());

        for _ in 0..256 {
            let event_view = registered.duplicate();
            assert!(Rc::ptr_eq(&registered.ops, &event_view.ops));
            assert_eq!(Rc::strong_count(&probe), 3);
        }

        assert_eq!(probe.id_queries.get(), 0);
        assert_eq!(registered.id(), WindowId::from_raw(42));
        assert_eq!(probe.id_queries.get(), 1);
    }

    #[test]
    fn rgba_icons_need_exactly_one_pixel_per_position() {
        assert!(WindowIcon::from_rgba(vec![0; 2 * 3 * 4], 2, 3).is_ok());
        assert!(WindowIcon::from_rgba(vec![0; 2 * 3 * 4 - 1], 2, 3).is_err());
        assert!(WindowIcon::from_rgba(vec![0; 4], u32::MAX, u32::MAX).is_err());
    }
}
