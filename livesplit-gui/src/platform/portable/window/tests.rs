//! Window-free checks of portable native-modal dispatch through the real facade.
//!
//! No native window, domain graph or copied backend model is constructed. Panic
//! guards ensure the selected no-op backend does not eagerly enumerate windows
//! or traverse modal blockers; both callbacks stay dormant for this policy.

use crate::platform::window::sync_modal_window_states;
use std::iter::Empty;
use winit::window::Window;

#[test]
fn modal_enablement_skips_registry_and_blocker_queries() {
    sync_modal_window_states(
        || -> Empty<((), &dyn Window)> {
            panic!("portable native modal policy must not enumerate the registry")
        },
        |()| panic!("portable native modal policy must not query modal blockers"),
    );
}
