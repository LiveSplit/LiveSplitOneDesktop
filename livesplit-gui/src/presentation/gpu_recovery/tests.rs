//! Hermetic effect/drop traces of the production GPU facade protocol.
//!
//! Unit resource/receiver tokens carry no duplicate backend state. Injected
//! observations drive the real helpers, without native GPU/window construction.
//! The acyclic Rc trace is confined to one test thread; boxed 'static errors and
//! move-only values own it to make their Drop order observable. No trace borrow
//! spans a callback. Native replacement/driver/lifetime behavior is source-reviewed
//! or desktop-tested separately; these tests do not acknowledge WindowState frames.

use crate::presentation::gpu_recovery::*;
use std::{cell::RefCell, fmt, ptr, rc::Rc};

type Trace = Rc<RefCell<Vec<Effect>>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Fault {
    Drawing,
    Presentation,
    Readiness,
    Resize,
    Recovery,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Effect {
    Draw,
    Present,
    Recover,
    Post,
    DropError(Fault),
    DropValue,
}

#[derive(Debug)]
struct ObservedError {
    fault: Fault,
    trace: Trace,
}

impl fmt::Display for ObservedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "injected {:?} failure", self.fault)
    }
}

impl Error for ObservedError {}

impl Drop for ObservedError {
    fn drop(&mut self) {
        self.trace.borrow_mut().push(Effect::DropError(self.fault));
    }
}

struct DrawValue(Trace);

impl Drop for DrawValue {
    fn drop(&mut self) {
        self.0.borrow_mut().push(Effect::DropValue);
    }
}

fn failure(trace: &Trace, fault: Fault) -> Box<dyn Error> {
    Box::new(ObservedError {
        fault,
        trace: trace.clone(),
    })
}

fn value(trace: &Trace) -> Box<DrawValue> {
    Box::new(DrawValue(trace.clone()))
}

fn returned_error<T>(result: GuiResult<T>) -> Box<dyn Error> {
    let Err(error) = result else {
        panic!("the injected failure must propagate");
    };
    error
}

fn assert_trace(trace: &Trace, expected: &[Effect]) {
    assert_eq!(trace.borrow().as_slice(), expected);
}

fn frame(
    trace: &Trace,
    drawn: GuiResult<Box<DrawValue>>,
    presentation: GuiResult<()>,
) -> GuiResult<DrawnFrame<Box<DrawValue>>> {
    let mut gpu = ();
    draw_and_present(
        &mut gpu,
        |_| {
            trace.borrow_mut().push(Effect::Draw);
            drawn
        },
        |_| {
            trace.borrow_mut().push(Effect::Present);
            presentation
        },
    )
}

#[test]
fn successful_gpu_frame_draws_and_presents_once_without_recovery() -> GuiResult<()> {
    let trace = Trace::default();
    let original = value(&trace);
    let identity: *const DrawValue = original.as_ref();
    let frame = frame(&trace, Ok(original), Ok(()))?;
    let mut receiver = ();
    let result = finish_frame(
        &mut receiver,
        frame,
        |_, _| {
            trace.borrow_mut().push(Effect::Recover);
            Ok(())
        },
        |_| trace.borrow_mut().push(Effect::Post),
    )?;
    assert!(ptr::eq(result.as_ref(), identity));
    assert_trace(&trace, &[Effect::Draw, Effect::Present]);
    drop(result);
    assert_trace(&trace, &[Effect::Draw, Effect::Present, Effect::DropValue]);
    Ok(())
}

#[test]
fn drawing_error_skips_presentation_and_preserves_identity() {
    let trace = Trace::default();
    let original = failure(&trace, Fault::Drawing);
    let identity: *const dyn Error = original.as_ref();
    let actual = returned_error(frame(&trace, Err(original), Ok(())));
    assert!(ptr::eq(actual.as_ref(), identity));
    assert_trace(&trace, &[Effect::Draw]);
    drop(actual);
    assert_trace(&trace, &[Effect::Draw, Effect::DropError(Fault::Drawing)]);
}

#[test]
fn presentation_failure_recovers_then_posts_without_replaying_draw() -> GuiResult<()> {
    let trace = Trace::default();
    let original_value = value(&trace);
    let value_identity: *const DrawValue = original_value.as_ref();
    let native_error = failure(&trace, Fault::Presentation);
    let error_identity: *const dyn Error = native_error.as_ref();
    let frame = frame(&trace, Ok(original_value), Err(native_error))?;
    let mut receiver = ();
    let result = finish_frame(
        &mut receiver,
        frame,
        |_, error| {
            assert!(ptr::eq(error, error_identity));
            trace.borrow_mut().push(Effect::Recover);
            Ok(())
        },
        |_| {
            // The native error must still be alive when the retry is posted.
            assert_trace(&trace, &[Effect::Draw, Effect::Present, Effect::Recover]);
            trace.borrow_mut().push(Effect::Post);
        },
    )?;
    assert!(ptr::eq(result.as_ref(), value_identity));

    assert_trace(
        &trace,
        &[
            Effect::Draw,
            Effect::Present,
            Effect::Recover,
            Effect::Post,
            Effect::DropError(Fault::Presentation),
        ],
    );

    drop(result);
    assert_eq!(trace.borrow().last(), Some(&Effect::DropValue));
    Ok(())
}

#[test]
fn recovery_failure_preserves_error_and_drops_native_error_before_drawn_value() -> GuiResult<()> {
    let trace = Trace::default();
    let native_error = failure(&trace, Fault::Presentation);
    let frame = frame(&trace, Ok(value(&trace)), Err(native_error))?;
    let recovery_error = failure(&trace, Fault::Recovery);
    let identity: *const dyn Error = recovery_error.as_ref();
    let mut receiver = ();
    let actual = returned_error(finish_frame(
        &mut receiver,
        frame,
        |_, _| {
            trace.borrow_mut().push(Effect::Recover);
            Err(recovery_error)
        },
        |_| trace.borrow_mut().push(Effect::Post),
    ));
    assert!(ptr::eq(actual.as_ref(), identity));

    assert_trace(
        &trace,
        &[
            Effect::Draw,
            Effect::Present,
            Effect::Recover,
            Effect::DropError(Fault::Presentation),
            Effect::DropValue,
        ],
    );

    drop(actual);

    assert_eq!(
        trace.borrow().last(),
        Some(&Effect::DropError(Fault::Recovery))
    );

    Ok(())
}

#[test]
fn successful_readiness_preserves_both_outcomes_without_recovery() -> GuiResult<()> {
    let trace = Trace::default();
    let mut receiver = ();

    for ready in [false, true] {
        assert_eq!(
            recover_readiness(&mut receiver, Ok(ready), |_, _| {
                trace.borrow_mut().push(Effect::Recover);
                Ok(())
            })?,
            Some(ready)
        );
    }

    assert_trace(&trace, &[]);
    Ok(())
}

#[test]
fn readiness_failure_recovers_before_continuing_in_software() -> GuiResult<()> {
    let trace = Trace::default();
    let native_error = failure(&trace, Fault::Readiness);
    let identity: *const dyn Error = native_error.as_ref();
    let mut receiver = ();

    assert_eq!(
        recover_readiness(&mut receiver, Err(native_error), |_, error| {
            assert!(ptr::eq(error, identity));
            trace.borrow_mut().push(Effect::Recover);
            Ok(())
        })?,
        None
    );

    assert_trace(
        &trace,
        &[Effect::Recover, Effect::DropError(Fault::Readiness)],
    );

    Ok(())
}

#[test]
fn readiness_recovery_failure_propagates_identity() {
    let trace = Trace::default();
    let native_error = failure(&trace, Fault::Readiness);
    let recovery_error = failure(&trace, Fault::Recovery);
    let identity: *const dyn Error = recovery_error.as_ref();
    let mut receiver = ();
    let actual = returned_error(recover_readiness(
        &mut receiver,
        Err(native_error),
        |_, _| {
            trace.borrow_mut().push(Effect::Recover);
            Err(recovery_error)
        },
    ));
    assert!(ptr::eq(actual.as_ref(), identity));

    assert_trace(
        &trace,
        &[Effect::Recover, Effect::DropError(Fault::Readiness)],
    );

    drop(actual);

    assert_eq!(
        trace.borrow().last(),
        Some(&Effect::DropError(Fault::Recovery))
    );
}

#[test]
fn successful_resize_does_not_recover_or_post() -> GuiResult<()> {
    let trace = Trace::default();
    let mut receiver = ();
    recover_resize(&mut receiver, Ok(()), |_, _| {
        trace.borrow_mut().push(Effect::Recover);
        Ok(())
    })?;
    assert_trace(&trace, &[]);
    Ok(())
}

#[test]
fn resize_failure_recovers_without_posting() -> GuiResult<()> {
    let trace = Trace::default();
    let native_error = failure(&trace, Fault::Resize);
    let identity: *const dyn Error = native_error.as_ref();
    let mut receiver = ();
    recover_resize(&mut receiver, Err(native_error), |_, error| {
        assert!(ptr::eq(error, identity));
        trace.borrow_mut().push(Effect::Recover);
        Ok(())
    })?;
    assert_trace(&trace, &[Effect::Recover, Effect::DropError(Fault::Resize)]);
    Ok(())
}

#[test]
fn resize_recovery_failure_propagates_identity() {
    let trace = Trace::default();
    let native_error = failure(&trace, Fault::Resize);
    let recovery_error = failure(&trace, Fault::Recovery);
    let identity: *const dyn Error = recovery_error.as_ref();
    let mut receiver = ();
    let actual = returned_error(recover_resize(&mut receiver, Err(native_error), |_, _| {
        trace.borrow_mut().push(Effect::Recover);
        Err(recovery_error)
    }));
    assert!(ptr::eq(actual.as_ref(), identity));
    assert_trace(&trace, &[Effect::Recover, Effect::DropError(Fault::Resize)]);
    drop(actual);

    assert_eq!(
        trace.borrow().last(),
        Some(&Effect::DropError(Fault::Recovery))
    );
}
