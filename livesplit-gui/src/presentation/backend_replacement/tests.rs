//! Hermetic ownership traces of the production backend-slot protocol.
//!
//! Non-Clone values borrow a test-local trace; boxed 'static fixture errors own
//! an Rc to that same acyclic trace. No native resource, backend model or window
//! is constructed. Replacement tokens are created inside the factory, so skipped
//! callbacks cannot release pre-created captures and distort the Drop oracle.
//! Every dynamic borrow ends before another callback; panic hooks are untouched.

use crate::presentation::backend_replacement::*;
use Effect::{Created, Dropped, ErrorDropped, Prepared, Wrapped};
use Role::{New, Old};
use std::{
    cell::{Cell, RefCell},
    error::Error,
    fmt,
    panic::{AssertUnwindSafe, catch_unwind, panic_any},
    ptr,
    rc::Rc,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Role {
    Old,
    New,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Fault {
    Creation,
    Preparation,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Hook {
    DropOld,
    Create,
    Prepare,
    Wrap,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Effect {
    Dropped(Role),
    Created,
    Prepared,
    Wrapped,
    ErrorDropped(Fault),
}

type Trace = Rc<RefCell<Vec<Effect>>>;

struct Value<'a> {
    role: Role,
    trace: &'a Trace,
    fault: Option<Hook>,
}

impl Drop for Value<'_> {
    fn drop(&mut self) {
        self.trace.borrow_mut().push(Dropped(self.role));

        if let Some(hook) = self.fault {
            panic_any(hook);
        }
    }
}

#[derive(Debug)]
struct Failure {
    fault: Fault,
    trace: Trace,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "injected {:?} replacement failure", self.fault)
    }
}

impl Error for Failure {}

impl Drop for Failure {
    fn drop(&mut self) {
        self.trace.borrow_mut().push(ErrorDropped(self.fault));
    }
}

fn value(role: Role, trace: &Trace) -> Box<Value<'_>> {
    Box::new(Value {
        role,
        trace,
        fault: None,
    })
}

fn failure(fault: Fault, trace: &Trace) -> Box<dyn Error> {
    Box::new(Failure {
        fault,
        trace: trace.clone(),
    })
}

fn returned_error(result: GuiResult<()>) -> Box<dyn Error> {
    let Err(error) = result else {
        panic!("the injected replacement failure must propagate");
    };
    error
}

fn assert_trace(trace: &Trace, expected: &[Effect]) {
    assert_eq!(trace.borrow().as_slice(), expected);
}

fn assert_successful_replacement(has_old: bool) -> GuiResult<()> {
    let trace = Trace::default();
    let mut backend = has_old.then(|| value(Old, &trace));
    let identity = Cell::new(None::<*const Value<'_>>);
    replace(
        &mut backend,
        || {
            trace.borrow_mut().push(Created);
            let new = value(New, &trace);
            identity.set(Some(ptr::from_ref(new.as_ref())));
            Ok(new)
        },
        |new| {
            assert_eq!(Some(ptr::from_ref(new.as_ref())), identity.get());
            trace.borrow_mut().push(Prepared);
            Ok(())
        },
        |new| {
            assert_eq!(Some(ptr::from_ref(new.as_ref())), identity.get());
            trace.borrow_mut().push(Wrapped);
            new
        },
    )?;
    let Some(installed) = backend.as_ref() else {
        panic!("successful replacement must install the prepared value");
    };

    assert!(identity.get().is_some());
    assert_eq!(Some(ptr::from_ref(installed.as_ref())), identity.get());

    assert_trace(
        &trace,
        if has_old {
            &[Dropped(Old), Created, Prepared, Wrapped]
        } else {
            &[Created, Prepared, Wrapped]
        },
    );

    // Releasing the actual slot is a fixture boundary, not simulated native Drop.
    drop(backend.take());

    assert_trace(
        &trace,
        if has_old {
            &[Dropped(Old), Created, Prepared, Wrapped, Dropped(New)]
        } else {
            &[Created, Prepared, Wrapped, Dropped(New)]
        },
    );

    Ok(())
}

#[test]
fn replacement_drops_old_before_create_prepare_and_install() -> GuiResult<()> {
    assert_successful_replacement(true)
}

#[test]
fn empty_slot_still_creates_prepares_and_installs() -> GuiResult<()> {
    assert_successful_replacement(false)
}

#[test]
fn creation_error_leaves_empty_slot_and_preserves_identity() {
    for has_old in [false, true] {
        let trace = Trace::default();
        let mut backend = has_old.then(|| value(Old, &trace));
        let error = failure(Fault::Creation, &trace);
        let identity: *const dyn Error = error.as_ref();
        let actual = returned_error(replace(
            &mut backend,
            || {
                trace.borrow_mut().push(Created);
                Err(error)
            },
            |_| {
                trace.borrow_mut().push(Prepared);
                Ok(())
            },
            |new| {
                trace.borrow_mut().push(Wrapped);
                new
            },
        ));
        assert!(backend.is_none());
        assert!(ptr::eq(actual.as_ref(), identity));

        assert_trace(
            &trace,
            if has_old {
                &[Dropped(Old), Created]
            } else {
                &[Created]
            },
        );

        drop(actual);

        assert_trace(
            &trace,
            if has_old {
                &[Dropped(Old), Created, ErrorDropped(Fault::Creation)]
            } else {
                &[Created, ErrorDropped(Fault::Creation)]
            },
        );
    }
}

#[test]
fn preparation_error_drops_uninstalled_value_and_preserves_identity() {
    let trace = Trace::default();
    let mut backend = Some(value(Old, &trace));
    let error = failure(Fault::Preparation, &trace);
    let identity: *const dyn Error = error.as_ref();
    let actual = returned_error(replace(
        &mut backend,
        || {
            trace.borrow_mut().push(Created);
            Ok(value(New, &trace))
        },
        |_| {
            trace.borrow_mut().push(Prepared);
            Err(error)
        },
        |new| {
            trace.borrow_mut().push(Wrapped);
            new
        },
    ));
    assert!(backend.is_none());
    assert!(ptr::eq(actual.as_ref(), identity));
    assert_trace(&trace, &[Dropped(Old), Created, Prepared, Dropped(New)]);
    drop(actual);

    assert_trace(
        &trace,
        &[
            Dropped(Old),
            Created,
            Prepared,
            Dropped(New),
            ErrorDropped(Fault::Preparation),
        ],
    );
}

fn assert_replacement_unwind(hook: Hook) {
    let trace = Trace::default();
    let mut old = value(Old, &trace);

    if hook == Hook::DropOld {
        old.fault = Some(hook);
    }

    let mut backend = Some(old);
    let identity = Cell::new(None::<*const Value<'_>>);
    let caught = catch_unwind(AssertUnwindSafe(|| {
        replace(
            &mut backend,
            || {
                trace.borrow_mut().push(Created);

                if hook == Hook::Create {
                    panic_any(hook);
                }

                let new = value(New, &trace);
                identity.set(Some(ptr::from_ref(new.as_ref())));
                Ok(new)
            },
            |new| {
                assert_eq!(Some(ptr::from_ref(new.as_ref())), identity.get());
                trace.borrow_mut().push(Prepared);

                if hook == Hook::Prepare {
                    panic_any(hook);
                }

                Ok(())
            },
            |new| {
                assert_eq!(Some(ptr::from_ref(new.as_ref())), identity.get());
                trace.borrow_mut().push(Wrapped);

                if hook == Hook::Wrap {
                    panic_any(hook);
                }

                new
            },
        )
    }));
    let Err(payload) = caught else {
        panic!("the injected replacement hook must unwind");
    };

    assert_eq!(payload.downcast_ref::<Hook>(), Some(&hook));
    assert!(backend.is_none());

    match hook {
        Hook::DropOld => {
            assert!(identity.get().is_none());
            assert_trace(&trace, &[Dropped(Old)]);
        }
        Hook::Create => {
            assert!(identity.get().is_none());
            assert_trace(&trace, &[Dropped(Old), Created]);
        }
        Hook::Prepare => assert_trace(&trace, &[Dropped(Old), Created, Prepared, Dropped(New)]),
        Hook::Wrap => assert_trace(
            &trace,
            &[Dropped(Old), Created, Prepared, Wrapped, Dropped(New)],
        ),
    }
}

#[test]
fn old_backend_drop_unwind_skips_creation() {
    assert_replacement_unwind(Hook::DropOld);
}

#[test]
fn creation_unwind_leaves_empty_slot() {
    assert_replacement_unwind(Hook::Create);
}

#[test]
fn preparation_unwind_drops_uninstalled_value() {
    assert_replacement_unwind(Hook::Prepare);
}

#[test]
fn wrapping_unwind_drops_uninstalled_value() {
    assert_replacement_unwind(Hook::Wrap);
}
