//! Hermetic observations of the actual bulk collection-clear helper.
//!
//! Owned tokens borrow one local Drop trace, not native resources or a replica
//! Runner. Entry order within each collection is left unspecified; popup release
//! must precede ordinary owners. Native destruction needs integration coverage. Panic tests
//! inspect only completed earlier and untouched later collections; they never
//! inspect the interrupted container's representation or change the panic hook.

use crate::runtime::application::windows::registry::storage::*;
use std::{
    cell::RefCell,
    panic::{AssertUnwindSafe, catch_unwind, panic_any},
};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Key {
    Owner,
    Dialog,
}

// Two different keys make group-order assertions exercise unordered maps rather
// than accidentally depending on a singleton's deterministic position.
const KEYS: [Key; 2] = [Key::Owner, Key::Dialog];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Popup {
    Root,
    Child,
}

const POPUPS: [Popup; 2] = [Popup::Root, Popup::Child];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    Windows,
    Index,
    Popups,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Effect {
    Window(Key),
    Index(Key),
    Popup(Popup),
}

type Trace = RefCell<Vec<Effect>>;

struct Token<'a> {
    effect: Effect,
    fault: Option<Phase>,
    trace: &'a Trace,
}

impl Drop for Token<'_> {
    fn drop(&mut self) {
        self.trace.borrow_mut().push(self.effect);

        if let Some(phase) = self.fault {
            panic_any(phase);
        }
    }
}

fn token(effect: Effect, trace: &Trace) -> Token<'_> {
    Token {
        effect,
        fault: None,
        trace,
    }
}

fn windows(trace: &Trace) -> HashMap<Key, Token<'_>> {
    KEYS.into_iter()
        .map(|key| (key, token(Effect::Window(key), trace)))
        .collect()
}

fn index(trace: &Trace) -> HashMap<Key, Token<'_>> {
    KEYS.into_iter()
        .map(|id| (id, token(Effect::Index(id), trace)))
        .collect()
}

fn popups(trace: &Trace) -> Vec<Token<'_>> {
    POPUPS
        .into_iter()
        .map(|id| token(Effect::Popup(id), trace))
        .collect()
}

#[test]
fn bulk_clear_releases_popup_storage_before_ordinary_windows() {
    let trace = Trace::default();
    let mut windows = windows(&trace);
    let mut index = index(&trace);
    let mut popups = popups(&trace);
    clear(&mut windows, &mut index, || popups.clear());
    assert!(windows.is_empty());
    assert!(index.is_empty());
    assert!(popups.is_empty());
    let effects = trace.borrow();
    assert_eq!(effects.len(), KEYS.len() + KEYS.len() + POPUPS.len());
    let (popup_effects, rest) = effects.split_at(POPUPS.len());
    let (window_effects, index_effects) = rest.split_at(KEYS.len());

    for key in KEYS {
        assert!(window_effects.contains(&Effect::Window(key)));
        assert!(index_effects.contains(&Effect::Index(key)));
    }

    for popup in POPUPS {
        assert!(popup_effects.contains(&Effect::Popup(popup)));
    }
}

#[test]
fn bulk_clear_retains_allocations_and_repeat_is_noop() {
    let trace = Trace::default();
    let mut windows = windows(&trace);
    let mut index = index(&trace);
    let mut popups = popups(&trace);
    let capacities = (windows.capacity(), index.capacity(), popups.capacity());
    clear(&mut windows, &mut index, || popups.clear());
    let drops = trace.borrow().len();
    assert_eq!(drops, KEYS.len() + KEYS.len() + POPUPS.len());

    assert_eq!(
        (windows.capacity(), index.capacity(), popups.capacity()),
        capacities,
    );

    clear(&mut windows, &mut index, || popups.clear());
    assert_eq!(trace.borrow().len(), drops);

    assert_eq!(
        (windows.capacity(), index.capacity(), popups.capacity()),
        capacities,
    );
}

#[test]
fn empty_groups_do_not_skip_other_collections() {
    for (has_window, has_index, has_popup, expected) in [
        (false, false, false, &[][..]),
        (true, false, false, &[Effect::Window(Key::Owner)][..]),
        (false, true, false, &[Effect::Index(Key::Owner)][..]),
        (false, false, true, &[Effect::Popup(Popup::Root)][..]),
    ] {
        let trace = Trace::default();
        let mut windows = HashMap::new();
        let mut index = HashMap::new();
        let mut popups = Vec::new();

        if has_window {
            windows.insert(Key::Owner, token(Effect::Window(Key::Owner), &trace));
        }

        if has_index {
            index.insert(Key::Owner, token(Effect::Index(Key::Owner), &trace));
        }

        if has_popup {
            popups.push(token(Effect::Popup(Popup::Root), &trace));
        }

        clear(&mut windows, &mut index, || popups.clear());
        assert!(windows.is_empty());
        assert!(index.is_empty());
        assert!(popups.is_empty());
        assert_eq!(trace.borrow().as_slice(), expected);
    }
}

fn assert_bulk_unwind(phase: Phase) {
    let trace = Trace::default();
    let mut window = token(Effect::Window(Key::Owner), &trace);
    let mut indexed = token(Effect::Index(Key::Owner), &trace);
    let mut popup = token(Effect::Popup(Popup::Root), &trace);

    match phase {
        Phase::Windows => window.fault = Some(phase),
        Phase::Index => indexed.fault = Some(phase),
        Phase::Popups => popup.fault = Some(phase),
    }

    // Exactly one owned token in each group, with only one destructor allowed
    // to panic. Other containers remain caller-owned outside the caught unwind.
    let mut windows = HashMap::from([(Key::Owner, window)]);
    let mut index = HashMap::from([(Key::Owner, indexed)]);
    let mut popups = vec![popup];
    let caught = catch_unwind(AssertUnwindSafe(|| {
        clear(&mut windows, &mut index, || popups.clear());
    }));
    let Err(payload) = caught else {
        panic!("the injected destructor fault must unwind");
    };

    assert_eq!(payload.downcast_ref::<Phase>(), Some(&phase));

    match phase {
        Phase::Windows => {
            // Never inspect windows after its interrupted clear.
            assert_eq!(index.len(), 1);
            assert_eq!(index.keys().next().copied(), Some(Key::Owner));

            assert_eq!(
                index.get(&Key::Owner).map(|value| value.effect),
                Some(Effect::Index(Key::Owner)),
            );

            assert!(popups.is_empty());

            assert_eq!(
                trace.borrow().as_slice(),
                &[Effect::Popup(Popup::Root), Effect::Window(Key::Owner)]
            );
        }
        Phase::Index => {
            assert!(windows.is_empty());
            // Never inspect index after its interrupted clear.
            assert!(popups.is_empty());

            assert_eq!(
                trace.borrow().as_slice(),
                &[
                    Effect::Popup(Popup::Root),
                    Effect::Window(Key::Owner),
                    Effect::Index(Key::Owner)
                ],
            );
        }
        Phase::Popups => {
            assert_eq!(windows.len(), 1);
            assert_eq!(index.len(), 1);
            // Never inspect popups after its interrupted clear.
            assert_eq!(trace.borrow().as_slice(), &[Effect::Popup(Popup::Root),],);
        }
    }
}

#[test]
fn window_drop_unwind_leaves_popup_storage_already_released() {
    assert_bulk_unwind(Phase::Windows);
}

#[test]
fn index_drop_unwind_occurs_after_popup_and_window_release() {
    assert_bulk_unwind(Phase::Index);
}

#[test]
fn popup_drop_unwind_keeps_ordinary_owners_alive() {
    assert_bulk_unwind(Phase::Popups);
}
