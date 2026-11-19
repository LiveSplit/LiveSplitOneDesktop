//! Lazy local-key admission when native global registrations are inactive.
//!
//! Platform backends choose whether to use this policy. Callers supply the
//! activation query for an existing hook and a key resolver. The query releases
//! the hook lock before resolution. The window and application own focus and
//! suspension respectively.

use livesplit_core::hotkey::Hotkey;

/// Resolve locally only when global registration is inactive, independent of the
/// cached focus bit. Adding a focus check would change the old fallback behavior.
pub fn focused_hotkey(
    global_hook: Option<impl FnOnce() -> bool>,
    resolve: impl FnOnce() -> Option<Hotkey>,
) -> Option<Hotkey> {
    if global_hook.is_some_and(|is_active| is_active()) {
        return None;
    }

    resolve()
}
