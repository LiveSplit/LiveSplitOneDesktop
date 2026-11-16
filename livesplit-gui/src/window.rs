//! The GUI's view of a native window: its identity, the handle content
//! receives with events, the requests content may make of it, and the
//! vocabulary applications describe their windows with.
//!
//! This module owns the backend-neutral window vocabulary. It deliberately
//! exposes only what widgets and applications need (identity, scale, size and
//! the start of a move or resize), not window management, which belongs to the
//! runner and its windowing backend. [`Window`] is selected from the active
//! backend; callers use it only on the UI thread and only for the duration of
//! the event or callback that lent it. Backends translate the descriptive types
//! (level, buttons, theme, icon) when they create or update a native window.

use crate::{
    GuiResult,
    graphics::text::TextAntialiasing,
    input::CursorIcon,
    platform::{
        backend::{NativeWindow, WeakNativeWindow},
        window::window_surface_screen_position,
        windowing::NativeWindowOps,
    },
};
use dpi::{PhysicalPosition, PhysicalSize, Size};
use std::{cell::Cell, io, rc::Rc, sync::Arc};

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
    native: NativeWindow,
}

impl Window {
    pub(crate) fn new(native: NativeWindow) -> Self {
        Self { native }
    }

    /// Another handle to the same window, for the runner, which lends one
    /// while its own window state is borrowed. Content cannot call it (see
    /// the type's documentation).
    pub(crate) fn duplicate(&self) -> Self {
        Self {
            native: self.native.clone(),
        }
    }

    /// The backend's window, for the runner and the platform layer only.
    /// Content uses the methods below instead.
    pub(crate) fn native(&self) -> &NativeWindow {
        &self.native
    }

    /// The title, for accessibility. Content sets titles through its window
    /// definition rather than here.
    pub(crate) fn title(&self) -> String {
        self.native.title()
    }

    pub fn id(&self) -> WindowId {
        self.native.id()
    }

    /// Physical pixels per logical pixel.
    pub fn scale_factor(&self) -> f64 {
        self.native.scale_factor()
    }

    /// The drawable area's size in physical pixels, excluding decorations.
    pub fn surface_size(&self) -> PhysicalSize<u32> {
        self.native.surface_size()
    }

    /// Let the user move the window with the pointer button that is pressed
    /// right now. Call it only while handling that press.
    pub fn drag_window(&self) -> GuiResult<()> {
        self.native.drag_window()
    }

    /// Let the user resize the window from `direction` with the pointer button
    /// that is pressed right now. Call it only while handling that press.
    pub fn drag_resize_window(&self, direction: ResizeDirection) -> GuiResult<()> {
        self.native.drag_resize_window(direction)
    }

    /// The screen position of the drawable area's origin, where popup anchors
    /// are measured from.
    pub(crate) fn surface_screen_position(&self) -> PhysicalPosition<i32> {
        window_surface_screen_position(&self.native)
    }

    /// The position and size of the monitor showing the window, if known.
    pub(crate) fn monitor_bounds(&self) -> Option<(PhysicalPosition<i32>, PhysicalSize<u32>)> {
        self.native.monitor_bounds().known()
    }
}

/// Runs native modals, such as file choosers, for a window, and can be kept
/// by content between events.
///
/// Native modals block the UI thread until they close, so a window definition
/// changed before one opens is not applied until after it closed. A window
/// that is always on top would cover the dialog and every other application
/// meanwhile; the host lowers it for the duration instead. It holds no strong
/// reference: once the runner removed the window, modals run without it.
#[derive(Clone)]
pub struct NativeModalHost {
    window: WeakNativeWindow,
    /// The level the runner last applied, which the modal restores.
    level: Rc<Cell<WindowLevel>>,
}

impl NativeModalHost {
    pub(crate) fn new(window: &NativeWindow, level: Rc<Cell<WindowLevel>>) -> Self {
        Self {
            window: window.downgrade(),
            level,
        }
    }

    /// Run `show`, a blocking native modal, for this window. An always-on-top
    /// window is a normal window until `show` returns, so it covers neither
    /// the modal nor other applications the user may switch to.
    pub fn run<T>(&self, show: impl FnOnce() -> T) -> T {
        let window = self.window.upgrade();

        lowered_while(
            self.level.get(),
            |level| {
                if let Some(window) = &window {
                    window.set_window_level(level);
                }
            },
            show,
        )
    }
}

/// Run `show` with a window at `level` lowered to normal if it is always on
/// top, setting levels through `set`, and restore it afterwards, also when
/// `show` unwinds.
fn lowered_while<T>(
    level: WindowLevel,
    mut set: impl FnMut(WindowLevel),
    show: impl FnOnce() -> T,
) -> T {
    struct Restore<F: FnMut(WindowLevel)>(Option<F>, WindowLevel);

    impl<F: FnMut(WindowLevel)> Drop for Restore<F> {
        fn drop(&mut self) {
            if let Some(set) = &mut self.0 {
                set(self.1);
            }
        }
    }

    if level != WindowLevel::AlwaysOnTop {
        return show();
    }

    set(WindowLevel::Normal);
    let _restore = Restore(Some(set), level);
    show()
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
            owner: None,
            modal: false,
            show_in_taskbar: true,
        }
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
    /// winit's events to a window the runner names by this identifier.
    #[cfg(all(test, winit_backend))]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba_icons_need_exactly_one_pixel_per_position() {
        assert!(WindowIcon::from_rgba(vec![0; 2 * 3 * 4], 2, 3).is_ok());
        assert!(WindowIcon::from_rgba(vec![0; 2 * 3 * 4 - 1], 2, 3).is_err());
        assert!(WindowIcon::from_rgba(vec![0; 4], u32::MAX, u32::MAX).is_err());
    }

    #[test]
    fn a_native_modal_lowers_an_always_on_top_window_until_it_closes() {
        let levels = std::cell::RefCell::new(Vec::new());
        let result = lowered_while(
            WindowLevel::AlwaysOnTop,
            |level| levels.borrow_mut().push(level),
            || {
                // The modal runs with the window already lowered.
                assert_eq!(*levels.borrow(), [WindowLevel::Normal]);
                42
            },
        );
        assert_eq!(result, 42);
        assert_eq!(
            *levels.borrow(),
            [WindowLevel::Normal, WindowLevel::AlwaysOnTop]
        );
    }

    #[test]
    fn a_native_modal_leaves_a_normal_window_alone() {
        let mut set = Vec::new();
        lowered_while(WindowLevel::Normal, |level| set.push(level), || ());
        assert!(set.is_empty());
    }

    #[test]
    fn a_native_modal_that_unwinds_still_restores_the_level() {
        let levels = std::cell::RefCell::new(Vec::new());
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            lowered_while(
                WindowLevel::AlwaysOnTop,
                |level| levels.borrow_mut().push(level),
                || panic!("fixture.modal"),
            )
        }));
        assert!(unwound.is_err());
        assert_eq!(
            *levels.borrow(),
            [WindowLevel::Normal, WindowLevel::AlwaysOnTop]
        );
    }
}
