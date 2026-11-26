//! Local WebAssembly and a private command sink for preparation and editor
//! tests. The caller owns the timer and decides when a candidate may drive it.

use crate::timer::commands::{
    MainWindowCommandBlocker, MainWindowCommandSink, PendingMainWindowCommandQueue,
};
use livesplit_core::{Run, Segment, SharedTimer, Timer};

// A mutable global records a single game-start edge. Retrying timer_start on
// every update would conceal losing the first update. Each tick also publishes
// a checkbox, so a preview can prove it actually ran without starting the timer.
pub const START_TIMER_WASM: &[u8] =
    b"\0asm\x01\0\0\0\x01\x0d\x02\x60\0\0\x60\x05\x7f\x7f\x7f\x7f\x7f\x01\x7f\
    \x02\x30\x02\x03env\x0btimer_start\0\0\x03env\x16user_settings_add_bool\0\x01\
    \x03\x02\x01\0\x05\x03\x01\0\x01\x06\x06\x01\x7f\x01A\0\x0b\
    \x07\x13\x02\x06memory\x02\0\x06update\0\x02\x0a\x1d\x01\x1b\0#\0E\x04@A\x01$\0\x10\0\x0b\
    A\0A\x05A\0A\x05A\x01\x10\x01\x1a\x0b\x0b\x0b\x01\0A\0\x0b\x05start";

#[track_caller]
pub fn sink() -> (MainWindowCommandSink, SharedTimer) {
    let mut run = Run::new();
    run.push_segment(Segment::new("Test"));
    let timer = Timer::new(run).unwrap().into_shared();
    (
        MainWindowCommandSink::new(
            timer.clone(),
            PendingMainWindowCommandQueue::default(),
            MainWindowCommandBlocker::default(),
            |_, _| {},
        ),
        timer,
    )
}
