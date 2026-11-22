//! Local WebAssembly and a private command sink for preparation and editor
//! tests. The caller owns the timer and decides when a candidate may drive it.

use crate::timer_command_sink::{
    MainWindowCommandBlocker, MainWindowCommandSink, PendingMainWindowCommandQueue,
};
use livesplit_core::{Run, Segment, SharedTimer, Timer};

// (module (import "env" "timer_start" (func))
//   (memory (export "memory") 1) (func (export "update") call 0))
// Real Wasm exercises compilation and command admission without network or
// process attachment, using only a private timer and temporary directory.
pub const START_TIMER_WASM: &[u8] = b"\0asm\x01\0\0\0\x01\x04\x01\x60\0\0\x02\x13\x01\x03env\x0btimer_start\0\0\x03\x02\x01\0\x05\x03\x01\0\x01\x07\x13\x02\x06memory\x02\0\x06update\0\x01\x0a\x06\x01\x04\0\x10\0\x0b";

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
