//! Hermetic selection and ordered-effect tests through the production input seams.
//!
//! Inert entries provide identity/eligibility observations without native windows
//! or a duplicated runner. Callbacks record independent expected effects; one
//! removal effect invalidates later lookup data. Local fault/payload fixtures
//! expose callback interruption and ownership without globals or native resources.
//! Every trace borrow ends before another callback or an injected unwind.

use crate::{
    application::runner::popup_input::*,
    input::{KeyLocation, NamedKey},
    popup_runtime::PopupClose,
    theme::Appearance,
    widgets::{Button, ButtonData, Event, Row, Widget},
};
use Effect::{Applied, At, Identity, Lookup, OwnerOf, PayloadDropped, WantsFocus};
use Hook::{Apply, Caret, Cursor, Handle, Ime};
use Id::{Child, Deepest, Latest, Other, OtherOwner, Owner, Root, Tooltip, TooltipChild};
use std::{
    cell::RefCell,
    panic::{AssertUnwindSafe, catch_unwind, panic_any},
};
use winit::{
    event::{ElementState, KeyEvent},
    keyboard::{Key, ModifiersState, NativeKeyCode, PhysicalKey},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Id {
    Owner,
    Root,
    Child,
    Latest,
    Tooltip,
    TooltipChild,
    Deepest,
    Other,
    OtherOwner,
}

impl ButtonData for Id {
    fn label(&self) -> &str {
        "fixture.control"
    }
}

fn key(named: NamedKey) -> KeyEvent {
    KeyEvent {
        physical_key: PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
        logical_key: Key::Named(named),
        text: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
        text_with_all_modifiers: None,
        key_without_modifiers: Key::Named(named),
    }
}

#[test]
fn owner_focused_lists_preserve_shift_tab_and_modifier_release() {
    let style = Appearance::Dark.button_style();
    let mut owner = Row::new()
        .push(Button::with_style(Root, style.clone()))
        .push(Button::with_style(Owner, style.clone()))
        .push(Button::with_style(Child, style));

    for (modifiers, expected) in [
        (ModifiersState::SHIFT, Root),
        (ModifiersState::empty(), Child),
    ] {
        owner.clear_focus();
        assert!(owner.focus_first());
        assert!(owner.advance_focus_within(false));

        let consumed = forward_modifiers(
            &mut owner,
            Some(Root),
            |_, _| true,
            |_, _| PopupUpdate::none(),
            |_, _, _| {},
        );

        // Mirror the runner's owner fallback after forwarding to a list. Use
        // the actual container router, since it retains Tab's Shift state.
        if !consumed {
            owner.handle_event(Event::ModifiersChanged(modifiers));
        }

        owner.handle_event(Event::KeyboardInput(&key(NamedKey::Tab)));

        assert_eq!(
            owner
                .handle_event(Event::KeyboardInput(&key(NamedKey::Enter)))
                .message,
            Some(expected)
        );
    }
}

#[test]
fn focus_taking_popup_modifiers_remain_exclusive_and_finish_before_return() {
    let mut delivered = false;
    assert!(forward_modifiers(
        &mut delivered,
        Some(Root),
        |_, _| false,
        |_, _| PopupUpdate::none(),
        |delivered, _, _| *delivered = true,
    ));
    assert!(delivered);
    assert!(!forward_modifiers(
        &mut delivered,
        None::<Id>,
        |_, _| panic!("no selected popup"),
        |_, _| panic!("no selected popup"),
        |_, _, _| panic!("no selected popup"),
    ));
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Hook {
    Handle,
    Apply,
    Caret,
    Ime,
    Cursor,
}

type Flags = (bool, bool, bool, bool);
const NO_EFFECT: Flags = (false, false, false, false);
const REDRAW: Flags = (true, false, false, false);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Effect {
    OwnerOf(Id),
    WantsFocus(Id),
    Identity(Id),
    At(Hook, Id),
    Applied(Id, Flags),
    Lookup(Id),
    PayloadDropped,
}

type Trace = RefCell<Vec<Effect>>;

struct Entry {
    id: Id,
    owner: Id,
    focusable: bool,
}

fn entry(id: Id, owner: Id, focusable: bool) -> Entry {
    Entry {
        id,
        owner,
        focusable,
    }
}

fn select(entries: &[Entry], owner: Id) -> Option<Id> {
    topmost_focusable_descendant(entries, owner, |p| p.id, |p| p.owner, |p| p.focusable)
}

#[test]
fn deepest_latest_eligible_branch_wins_over_tooltips_and_other_branches() {
    // Child precedes its parent. A deeper branch under Root must not redirect
    // input from the later eligible Latest branch, nor may a tooltip do so.
    let mut entries = vec![
        entry(Child, Root, true),
        entry(Root, Owner, true),
        entry(Other, Owner, false),
        entry(Latest, Owner, true),
        entry(Tooltip, Latest, false),
    ];
    assert_eq!(select(&entries, Owner), Some(Latest));

    entries.push(entry(TooltipChild, Tooltip, true));
    // A focusable descendant beneath an ineligible child is not traversed.
    assert_eq!(select(&entries, Owner), Some(Latest));
    entries.push(entry(Deepest, Latest, true));
    assert_eq!(select(&entries, Owner), Some(Deepest));
}

#[test]
fn selection_queries_owner_before_focus_and_only_selected_identity() {
    let trace = Trace::default();
    let entries = [
        entry(Root, Owner, true),
        entry(Other, OtherOwner, true),
        entry(Tooltip, Owner, false),
    ];

    let selected = topmost_focusable_descendant(
        &entries,
        Owner,
        |p| {
            trace.borrow_mut().push(Identity(p.id));
            p.id
        },
        |p| {
            trace.borrow_mut().push(OwnerOf(p.id));
            p.owner
        },
        |p| {
            trace.borrow_mut().push(WantsFocus(p.id));
            p.focusable
        },
    );

    assert_eq!(selected, Some(Root));

    assert_eq!(
        *trace.borrow(),
        [
            OwnerOf(Tooltip),
            WantsFocus(Tooltip),
            OwnerOf(Other),
            OwnerOf(Root),
            WantsFocus(Root),
            Identity(Root),
            OwnerOf(Tooltip),
            OwnerOf(Other),
            OwnerOf(Root),
        ],
    );
}

#[test]
fn no_eligible_direct_child_returns_no_target() {
    assert_eq!(select(&[], Owner), None);
    let entries = [entry(Tooltip, Owner, false), entry(Child, Root, true)];
    assert_eq!(select(&entries, Owner), None);
    assert_eq!(select(&entries, Other), None);
}

struct Payload<'a>(&'a Trace);

impl Drop for Payload<'_> {
    fn drop(&mut self) {
        self.0.borrow_mut().push(PayloadDropped);
    }
}

#[test]
fn missing_forward_target_skips_callbacks_and_releases_owned_payload() {
    let trace = Trace::default();
    let payload = Payload(&trace);

    let handled = forward(
        &mut &trace,
        None::<Id>,
        move |_, _| {
            drop(payload);
            panic!("a missing forwarding target must not invoke its handler");
        },
        |_, _, _| panic!("a missing forwarding target must not invoke completion"),
    );

    assert!(!handled);
    assert_eq!(*trace.borrow(), [PayloadDropped]);
}

fn flags(update: PopupUpdate) -> Flags {
    (
        update.redraw_popup,
        update.redraw_owner,
        update.should_close(),
        update.close == PopupClose::Hierarchy,
    )
}

fn update(flags: Flags) -> PopupUpdate {
    PopupUpdate {
        result: None,
        redraw_popup: flags.0,
        redraw_owner: flags.1,
        close: match (flags.2, flags.3) {
            (false, false) => PopupClose::None,
            (true, false) => PopupClose::Subtree,
            (true, true) => PopupClose::Hierarchy,
            (false, true) => panic!("ancestor closure requires a closing fixture"),
        },
    }
}

#[test]
fn selected_no_effect_input_is_consumed_with_apply_only_completion() {
    let trace = Trace::default();

    let handled = forward(
        &mut &trace,
        Some(Root),
        |trace, id| {
            trace.borrow_mut().push(At(Handle, id));
            PopupUpdate::none()
        },
        |trace, id, update| trace.borrow_mut().push(Applied(id, flags(update))),
    );

    assert!(handled);

    assert_eq!(
        *trace.borrow(),
        [At(Handle, Root), Applied(Root, NO_EFFECT)]
    );
}

// Only injected lookup data is stored here. There is no popup lifecycle model;
// tests choose whether an apply callback invalidates that data before lookup.
struct Context<'a> {
    trace: &'a Trace,
    present: bool,
}

fn reset_if_present(context: &mut Context<'_>, id: Id) {
    context.trace.borrow_mut().push(Lookup(id));

    if context.present {
        context.trace.borrow_mut().push(At(Caret, id));
    }
}

fn sync_ime(context: &mut Context<'_>, id: Id) {
    context.trace.borrow_mut().push(At(Ime, id));
}

fn sync_cursor(context: &mut Context<'_>, id: Id) {
    context.trace.borrow_mut().push(At(Cursor, id));
}

fn finish(context: &mut Context<'_>, id: Id, update: PopupUpdate) {
    finish_input_update(
        context,
        id,
        update,
        |context, id, update| context.trace.borrow_mut().push(Applied(id, flags(update))),
        reset_if_present,
        sync_ime,
        sync_cursor,
    );
}

#[test]
fn completion_preserves_flags_and_only_popup_redraw_triggers_caret_lookup() {
    let cases: &[(Flags, &[Effect])] = &[
        (
            NO_EFFECT,
            &[Applied(Root, NO_EFFECT), At(Ime, Root), At(Cursor, Root)],
        ),
        (
            (false, true, false, false),
            &[
                Applied(Root, (false, true, false, false)),
                At(Ime, Root),
                At(Cursor, Root),
            ],
        ),
        (
            (false, true, true, true),
            &[
                Applied(Root, (false, true, true, true)),
                At(Ime, Root),
                At(Cursor, Root),
            ],
        ),
        (
            REDRAW,
            &[
                Applied(Root, REDRAW),
                Lookup(Root),
                At(Caret, Root),
                At(Ime, Root),
                At(Cursor, Root),
            ],
        ),
        (
            (true, true, true, true),
            &[
                Applied(Root, (true, true, true, true)),
                Lookup(Root),
                At(Caret, Root),
                At(Ime, Root),
                At(Cursor, Root),
            ],
        ),
    ];

    for &(input, expected) in cases {
        let trace = Trace::default();

        let mut context = Context {
            trace: &trace,
            present: true,
        };

        finish(&mut context, Root, update(input));
        assert_eq!(trace.borrow().as_slice(), expected);
    }
}

#[test]
fn apply_removal_precedes_fresh_caret_lookup_and_later_synchronization() {
    let trace = Trace::default();

    let mut context = Context {
        trace: &trace,
        present: true,
    };

    let closing_redraw = (true, false, true, false);

    finish_input_update(
        &mut context,
        Root,
        update(closing_redraw),
        |context, id, update| {
            context.trace.borrow_mut().push(Applied(id, flags(update)));
            context.present = false;
        },
        reset_if_present,
        sync_ime,
        sync_cursor,
    );

    assert_eq!(
        *trace.borrow(),
        [
            Applied(Root, closing_redraw),
            Lookup(Root),
            At(Ime, Root),
            At(Cursor, Root)
        ],
    );
}

#[test]
fn selected_dispatch_composes_forwarding_with_ordered_input_completion() {
    let trace = Trace::default();

    let mut context = Context {
        trace: &trace,
        present: true,
    };

    let entries = [entry(Root, Owner, true), entry(Child, Root, true)];
    let target = select(&entries, Owner);
    let payload = Payload(&trace);
    assert!(forward(
        &mut context,
        target,
        move |context, id| {
            context.trace.borrow_mut().push(At(Handle, id));
            drop(payload);
            PopupUpdate::redraw_popup()
        },
        finish,
    ));

    assert_eq!(
        *trace.borrow(),
        [
            At(Handle, Child),
            PayloadDropped,
            Applied(Child, REDRAW),
            Lookup(Child),
            At(Caret, Child),
            At(Ime, Child),
            At(Cursor, Child),
        ],
    );
}

fn record_or_interrupt(context: &mut &Trace, id: Id, hook: Hook, fault: Hook) {
    context.borrow_mut().push(At(hook, id));

    if hook == fault {
        panic_any(hook);
    }
}

#[test]
fn interrupted_callbacks_stop_later_input_effects() {
    let cases: &[(Hook, &[Hook])] = &[
        (Handle, &[Handle]),
        (Apply, &[Handle, Apply]),
        (Caret, &[Handle, Apply, Caret]),
        (Ime, &[Handle, Apply, Caret, Ime]),
        (Cursor, &[Handle, Apply, Caret, Ime, Cursor]),
    ];

    for &(fault, expected) in cases {
        let trace = Trace::default();
        let result = catch_unwind(AssertUnwindSafe(|| {
            forward(
                &mut &trace,
                Some(Root),
                |context, id| {
                    record_or_interrupt(context, id, Handle, fault);
                    PopupUpdate::redraw_popup()
                },
                |context, id, update| {
                    finish_input_update(
                        context,
                        id,
                        update,
                        |context, id, _| record_or_interrupt(context, id, Apply, fault),
                        |context, id| record_or_interrupt(context, id, Caret, fault),
                        |context, id| record_or_interrupt(context, id, Ime, fault),
                        |context, id| record_or_interrupt(context, id, Cursor, fault),
                    );
                },
            );
        }));
        let Err(payload) = result else {
            panic!("the injected input callback fault must unwind");
        };

        assert_eq!(payload.downcast_ref::<Hook>(), Some(&fault));
        let expected: Vec<_> = expected.iter().map(|hook| At(*hook, Root)).collect();
        assert_eq!(*trace.borrow(), expected);
    }
}
