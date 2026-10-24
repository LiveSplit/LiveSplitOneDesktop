//! Lazy local-key admission when native global registrations are inactive.
//!
//! Platform backends choose whether to use this policy. Callers supply the
//! activation query and key resolver without retaining native resources or
//! holding a hotkey lock across resolution. Window focus and suspension remain
//! with the event recipient and application, respectively.

use livesplit_core::hotkey::Hotkey;

/// Resolve locally only when global registration is inactive, independent of the
/// cached focus bit. Adding a focus check would change the old fallback behavior.
pub fn focused_hotkey(
    global_active: impl FnOnce() -> bool,
    resolve: impl FnOnce() -> Option<Hotkey>,
) -> Option<Hotkey> {
    if global_active() {
        return None;
    }

    resolve()
}
