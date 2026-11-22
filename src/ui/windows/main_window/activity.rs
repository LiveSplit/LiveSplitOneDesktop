//! Read-only background timing policy, independent of layout animation or focus.
//!
//! The UI thread updates the cached auto-splitter attachment on adoption/unload.
//! Active splitters need no timer lock; otherwise one short read observes the
//! timer phase. The runtime calls this only on supporting platform backends.

use crate::ui::windows::main_window::MainWindow;
use livesplit_core::TimerPhase;

impl MainWindow {
    pub fn requires_background_activity(&self) -> bool {
        requires_activity(self.auto_splitter_path.is_some(), || {
            self.timer
                .read()
                .expect("timer lock should not be poisoned")
                .current_phase()
        })
    }
}

fn requires_activity(auto_splitter_attached: bool, phase: impl FnOnce() -> TimerPhase) -> bool {
    auto_splitter_attached || phase() == TimerPhase::Running
}

#[cfg(test)]
mod tests {
    use super::requires_activity;
    use livesplit_core::TimerPhase;

    #[test]
    fn only_running_timing_or_an_attached_splitter_requires_an_assertion() {
        for phase in [
            TimerPhase::NotRunning,
            TimerPhase::Running,
            TimerPhase::Paused,
            TimerPhase::Ended,
        ] {
            assert_eq!(
                requires_activity(false, || phase),
                phase == TimerPhase::Running
            );
        }

        assert!(requires_activity(true, || panic!(
            "an attached splitter does not need a timer read"
        )));
    }
}
