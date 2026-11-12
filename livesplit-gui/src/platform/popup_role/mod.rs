//! Content-independent native popup roles and backend selection.
//!
//! This module classifies raw parent variants without attaching parents, querying
//! focus or retaining native resources. Callers map content to a role and keep
//! handles valid for subsequent creation; role selection proves no ownership or
//! lifetime validity. The X11 backend preserves override-redirect/EWMH translation.

// The decision remains host-testable without constructing private X11 attributes.
#[cfg(any(
    test,
    all(
        unix,
        not(any(
            target_vendor = "apple",
            target_os = "android",
            target_os = "emscripten",
            target_os = "redox"
        ))
    )
))]
use winit::raw_window_handle::RawWindowHandle;

#[cfg(all(
    unix,
    not(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "emscripten",
        target_os = "redox"
    ))
))]
mod x11;
#[cfg(all(
    unix,
    not(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "emscripten",
        target_os = "redox"
    ))
))]
pub(crate) use x11::apply;

#[cfg(not(all(
    unix,
    not(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "emscripten",
        target_os = "redox"
    ))
)))]
#[cfg(winit_backend)]
mod no_native;
#[cfg(not(all(
    unix,
    not(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "emscripten",
        target_os = "redox"
    ))
)))]
#[cfg(winit_backend)]
pub(crate) use no_native::apply;

/// Native role supplied by content without exposing its concrete implementation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PopupRole {
    PopupMenu,
    Combo,
    Tooltip,
}

/// Classify only X11 parents; other backends must not query the role input.
///
/// The role is queried lazily and only once, after parent classification, without
/// a dependency on the runtime's concrete content enum.
#[cfg(any(
    test,
    all(
        unix,
        not(any(
            target_vendor = "apple",
            target_os = "android",
            target_os = "emscripten",
            target_os = "redox"
        ))
    )
))]
pub(crate) fn x11_popup_role(
    role: impl FnOnce() -> PopupRole,
    parent: Option<RawWindowHandle>,
) -> Option<PopupRole> {
    if matches!(
        parent,
        Some(RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_))
    ) {
        Some(role())
    } else {
        None
    }
}
