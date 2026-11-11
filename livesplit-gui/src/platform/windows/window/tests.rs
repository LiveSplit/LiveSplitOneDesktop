//! Window-free checks of the selected Windows native-modal dispatch contract.
//!
//! Uses the actual facade with an empty typed iterator, never constructing a
//! window or querying native state. Per-window SetEnable behavior stays in the
//! existing ignored desktop fixtures; this checks enumeration and blocker laziness.

use crate::platform::backend::NativeWindow;
use crate::platform::window::sync_modal_window_states;
use std::iter;

#[test]
fn empty_registry_enumerates_once_without_blocker_queries() {
    let mut enumerations = 0;

    sync_modal_window_states(
        || {
            enumerations += 1;
            iter::empty::<((), &NativeWindow)>()
        },
        |()| panic!("an empty registry must not query modal blockers"),
    );

    assert_eq!(enumerations, 1);
}
