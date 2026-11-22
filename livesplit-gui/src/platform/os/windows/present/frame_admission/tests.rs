//! Hermetic traces of the production D3D permit-transition helpers.
//!
//! Observations are injected results, not a duplicate admission state machine.
//! Tests own only a local flag/trace and boxed errors: no GPU, native handles,
//! window, worker, display or timing-dependent wait is constructed. Native driver,
//! presentation, fallback and teardown behavior remain outside this coverage.

use crate::platform::os::windows::present::frame_admission::*;
use std::{
    cell::RefCell,
    error::Error,
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    ptr,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Effect {
    Device,
    Waiter,
    Present,
}

fn failure() -> Box<dyn Error> {
    Box::new(io::Error::other("injected D3D admission failure"))
}

#[test]
fn retained_permit_skips_device_and_waiter() -> GuiResult<()> {
    let mut acquired = true;
    let trace = RefCell::new(Vec::new());

    for _ in 0..2 {
        assert!(acquire(
            &mut acquired,
            || {
                trace.borrow_mut().push(Effect::Device);
                Err(failure())
            },
            || {
                trace.borrow_mut().push(Effect::Waiter);
                Err(failure())
            },
        )?);
        assert!(acquired);
    }

    assert!(trace.borrow().is_empty());
    Ok(())
}

#[test]
fn acquisition_queries_device_then_waiter_until_ready() -> GuiResult<()> {
    let mut acquired = false;
    let trace = RefCell::new(Vec::new());

    for ready in [false, true, true] {
        assert_eq!(
            acquire(
                &mut acquired,
                || {
                    trace.borrow_mut().push(Effect::Device);
                    Ok(())
                },
                || {
                    trace.borrow_mut().push(Effect::Waiter);
                    Ok(ready)
                },
            )?,
            ready
        );

        assert_eq!(acquired, ready);
    }

    assert_eq!(
        trace.borrow().as_slice(),
        &[
            Effect::Device,
            Effect::Waiter,
            Effect::Device,
            Effect::Waiter
        ]
    );

    Ok(())
}

#[test]
fn device_error_preserves_identity_and_skips_waiter() {
    let mut acquired = false;
    let trace = RefCell::new(Vec::new());
    let expected = failure();
    let identity: *const dyn Error = expected.as_ref();

    let result = acquire(
        &mut acquired,
        || {
            trace.borrow_mut().push(Effect::Device);
            Err(expected)
        },
        || {
            trace.borrow_mut().push(Effect::Waiter);
            Ok(true)
        },
    );

    let Err(actual) = result else {
        panic!("the injected device error must propagate");
    };

    assert!(ptr::eq(actual.as_ref(), identity));
    assert!(!acquired);
    assert_eq!(trace.borrow().as_slice(), &[Effect::Device]);
}

#[test]
fn waiter_error_preserves_identity_without_acquiring() {
    let mut acquired = false;
    let trace = RefCell::new(Vec::new());
    let expected = failure();
    let identity: *const dyn Error = expected.as_ref();

    let result = acquire(
        &mut acquired,
        || {
            trace.borrow_mut().push(Effect::Device);
            Ok(())
        },
        || {
            trace.borrow_mut().push(Effect::Waiter);
            Err(expected)
        },
    );

    let Err(actual) = result else {
        panic!("the injected waiter error must propagate");
    };

    assert!(ptr::eq(actual.as_ref(), identity));
    assert!(!acquired);
    assert_eq!(trace.borrow().as_slice(), &[Effect::Device, Effect::Waiter]);
}

#[test]
fn presentation_consumes_permit_for_success_and_error() {
    for outcome in [Ok(()), Err(failure())] {
        let mut acquired = true;
        let trace = RefCell::new(Vec::new());
        let identity = outcome
            .as_ref()
            .err()
            .map(|error| error.as_ref() as *const dyn Error);
        let result = present(&mut acquired, || {
            trace.borrow_mut().push(Effect::Present);
            outcome
        });
        assert!(!acquired);
        assert_eq!(trace.borrow().as_slice(), &[Effect::Present]);

        match (result, identity) {
            (Ok(()), None) => {}
            (Err(actual), Some(identity)) => assert!(ptr::eq(actual.as_ref(), identity)),
            _ => panic!("presentation must return its callback's exact outcome"),
        }
    }
}

#[test]
fn presentation_consumes_permit_before_callback_unwinds() {
    let mut acquired = true;
    let trace = RefCell::new(Vec::new());
    // Only local fixture state is involved. Catching this deliberate unwind
    // makes consume-before-callback observable without aliasing the mutable
    // flag, changing the global panic hook or claiming native panic recovery.
    let result = catch_unwind(AssertUnwindSafe(|| {
        present(&mut acquired, || {
            trace.borrow_mut().push(Effect::Present);
            panic!("injected local presentation unwind");
        })
    }));
    assert!(result.is_err());
    assert!(!acquired);
    assert_eq!(trace.borrow().as_slice(), &[Effect::Present]);
}

#[test]
fn acquire_present_acquire_trace_rearms_native_queries() -> GuiResult<()> {
    let mut acquired = false;
    let trace = RefCell::new(Vec::new());

    let check_device = || {
        trace.borrow_mut().push(Effect::Device);
        Ok(())
    };

    let try_acquire = || {
        trace.borrow_mut().push(Effect::Waiter);
        Ok(true)
    };

    assert!(acquire(&mut acquired, check_device, try_acquire)?);
    assert!(acquired);
    assert!(acquire(&mut acquired, check_device, try_acquire)?);
    assert!(acquired);
    present(&mut acquired, || {
        trace.borrow_mut().push(Effect::Present);
        Ok(())
    })?;
    assert!(!acquired);
    assert!(acquire(&mut acquired, check_device, try_acquire)?);
    assert!(acquired);

    assert_eq!(
        trace.borrow().as_slice(),
        &[
            Effect::Device,
            Effect::Waiter,
            Effect::Present,
            Effect::Device,
            Effect::Waiter,
        ]
    );

    Ok(())
}
