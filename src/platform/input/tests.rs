//! Window-free checks of real hotkey-focus policy and selected callback routing.
//!
//! These tests never construct a core HotkeySystem or register native shortcuts.
//! They observe the production backend state/intent/laziness directly; timer
//! command dispatch, native focus delivery and registration errors remain outside.

use crate::platform::input::{HotkeyFocus, fallback, focused_hotkey, portable, windows};
use livesplit_core::hotkey::{Hotkey, KeyCode, Modifiers};
use std::{
    cell::RefCell,
    panic::{AssertUnwindSafe, catch_unwind},
};

fn shortcut() -> Hotkey {
    Hotkey {
        key_code: KeyCode::Space,
        modifiers: Modifiers::empty(),
    }
}

#[test]
fn windows_activation_updates_registration() {
    let mut focus = windows::HotkeyFocus::new();
    let modes = RefCell::new(Vec::new());

    for active in [true, false] {
        focus.set_application_active(active, |mode| modes.borrow_mut().push(mode.active));
    }

    assert_eq!(modes.into_inner(), [false, true]);

    // A registration/lock panic happens after the cached focus write.
    // Observe that ordering through the actual state, without a native hook.
    let failed = catch_unwind(AssertUnwindSafe(|| {
        focus.set_application_active(true, |_| panic!("registration callback failed"));
    }));
    assert!(failed.is_err());
    assert!(!focus.global_mode().active);
}

#[test]
fn windows_hotkey_retry_uses_the_latest_application_activation() {
    let mut focus = windows::HotkeyFocus::new();

    // A background launch can retry before its first activation.
    assert!(focus.global_mode().active);

    for focused in [true, false] {
        focus.set_application_active(focused, |_| {});

        // Settings can retry without another foreground transition.
        for _ in 0..2 {
            assert_eq!(focus.global_mode().active, !focused);
        }
    }
}

#[test]
fn auxiliary_suspension_disables_registration_on_both_backends_and_restores_their_policy() {
    let mut windows_focus = windows::HotkeyFocus::new();
    let portable_focus = portable::HotkeyFocus::new();

    for focused in [false, true, false] {
        windows_focus.set_application_active(focused, |_| {});

        // This mode is used on open/close transitions and Settings retries.
        // Window focus cannot activate global hooks while suspension is set.
        for suspended in [true, false, true] {
            assert_eq!(
                windows_focus
                    .global_mode()
                    .unless_suspended(suspended)
                    .active,
                !focused && !suspended,
            );

            assert_eq!(
                portable_focus
                    .global_mode()
                    .unless_suspended(suspended)
                    .active,
                !suspended,
            );
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
enum Query {
    Activation,
    Resolution,
}

#[test]
fn windows_lookup_queries_activation_before_resolving() {
    for active in [false, true] {
        let queries = RefCell::new(Vec::new());

        let result = windows::focused_hotkey(
            Some(|| {
                queries.borrow_mut().push(Query::Activation);
                active
            }),
            || {
                queries.borrow_mut().push(Query::Resolution);
                Some(shortcut())
            },
        );

        assert_eq!(result, if active { None } else { Some(shortcut()) });

        assert_eq!(
            queries.into_inner(),
            if active {
                vec![Query::Activation]
            } else {
                vec![Query::Activation, Query::Resolution]
            }
        );
    }
}

#[test]
fn portable_policy_skips_registration_activation_and_resolution() {
    let mut focus = portable::HotkeyFocus::new();

    for focused in [false, true] {
        focus.set_application_active(focused, |_| {
            panic!("portable focus must not register hotkeys")
        });

        assert!(focus.global_mode().active);
    }

    assert_eq!(
        portable::focused_hotkey(
            Some(|| panic!("portable lookup must not query activation")),
            || panic!("portable lookup must not resolve a local hotkey"),
        ),
        None
    );
}

#[test]
fn selected_bindings_preserve_activation_and_lookup_policy() {
    let mut focus = HotkeyFocus::new();
    let modes = RefCell::new(Vec::new());

    for focused in [true, false] {
        focus.set_application_active(focused, |mode| modes.borrow_mut().push(mode.active));
    }

    assert_eq!(
        modes.into_inner(),
        if cfg!(target_os = "windows") {
            vec![false, true]
        } else {
            Vec::new()
        }
    );

    let queries = RefCell::new(Vec::new());

    let result = focused_hotkey(
        Some(|| {
            queries.borrow_mut().push(Query::Activation);
            false
        }),
        || {
            queries.borrow_mut().push(Query::Resolution);
            Some(shortcut())
        },
    );

    if cfg!(any(target_os = "windows", target_os = "macos")) {
        assert_eq!(result, Some(shortcut()));
        assert_eq!(queries.into_inner(), [Query::Activation, Query::Resolution]);
    } else {
        assert_eq!(result, None);
        assert!(queries.into_inner().is_empty());
    }
}

#[test]
fn macos_missing_global_hooks_allow_local_keys_without_changing_focus_policy() {
    let mut focus = portable::HotkeyFocus::new();

    for focused in [false, true, false] {
        focus.set_application_active(focused, |_| {
            panic!("Mac focus does not change global registrations")
        });
        assert!(focus.global_mode().active);
    }

    assert_eq!(
        fallback::focused_hotkey(None::<fn() -> bool>, || Some(shortcut())),
        Some(shortcut())
    );

    assert_eq!(
        fallback::focused_hotkey(Some(|| true), || panic!(
            "active global hooks must prevent duplicate local delivery"
        )),
        None,
    );
}
