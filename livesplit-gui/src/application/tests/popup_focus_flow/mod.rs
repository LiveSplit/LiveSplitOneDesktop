//! Opt-in Windows integration of real popup opening, focus and owner input.
//!
//! Controlled inputs enter Runner directly; native focus, presentation and
//! lifecycle events are forwarded unchanged. Unscripted input is excluded to
//! isolate the script from incidental cursor motion. This does not verify OS
//! pointer/keyboard/IME delivery or pointer-based hierarchy retention. Each exact
//! case owns its process/event loop. Cleanup uses normal owner removal, not bulk
//! teardown or implicit Runner Drop, so it cannot establish native parent lifetime
//! safety during those shutdown paths.

pub(crate) mod app;
mod scenarios;

use crate::{
    PopupCommandQueue, WindowId,
    application::{FrameWakeScheduler, GuiResult, Runner},
    platform::{
        application::Session as NativeApplication,
        backend::{self, EventLoop as RunnerEventLoop},
        preferences::Monitor as PreferencesMonitor,
        windowing::{EventHandler, EventLoopOps, NativeWindowOps, WindowEvent},
    },
    rendering::RenderContext,
    text_input,
    theme::{Appearance, LiveAppearance},
};
use app::TraceApp;
use dpi::PhysicalSize;
use scenarios::{ColorSession, ExternalSession, MenuSession, require};
use std::{
    cell::RefCell,
    io,
    rc::Rc,
    time::{Duration, Instant},
};

// Bound only this fixture's asynchronous focus observations. The test cannot
// interrupt a blocked native function/destructor; production pacing is untouched.
const FOCUS_TIMEOUT: Duration = Duration::from_secs(5);
const OBSERVATION_INTERVAL: Duration = Duration::from_millis(10);

enum ExternalFocus {
    Waiting,
    Observed,
}

enum Phase {
    Initial,
    Child {
        session: MenuSession,
        deadline: Instant,
    },
    Color {
        session: ColorSession,
        deadline: Instant,
    },
    External {
        session: ExternalSession,
        focus: ExternalFocus,
        deadline: Instant,
    },
    Complete,
}

struct Harness {
    runner: Runner<TraceApp>,
    phase: Phase,
    /// The platform took the surfaces away. The notification has no event
    /// loop to finish with, so the next callback fails the fixture.
    surfaces_lost: bool,
    // UI-thread result publication has no back-reference to the harness.
    result: Rc<RefCell<Option<GuiResult<()>>>>,
}

fn include_cleanup(outcome: GuiResult<()>, cleanup: GuiResult<()>) -> GuiResult<()> {
    match (outcome, cleanup) {
        (Err(original), Err(cleanup)) => {
            eprintln!("[popup-flow] cleanup also failed: {cleanup}");
            Err(original)
        }
        (outcome, Ok(())) => outcome,
        (Ok(()), Err(cleanup)) => Err(cleanup),
    }
}

impl Harness {
    fn finish(&mut self, event_loop: &RunnerEventLoop, outcome: GuiResult<()>) {
        // Drain while the owner is alive even after a failed scenario. A drain
        // failure must not bypass the normal child-before-owner removal attempt.
        let outcome = include_cleanup(outcome, self.runner.sync_popup(event_loop));
        self.runner.app.close_owner();
        self.runner.about_to_wait(event_loop);

        let outcome = include_cleanup(
            outcome,
            require(
                self.runner.windows.is_empty()
                    && self.runner.popups.is_empty()
                    && self.runner.popups.pending_focus_is_empty(),
                "normal fixture cleanup left runner windows, popups or pending closes",
            ),
        );

        // Any unrelated external window is released after runner cleanup. Weak
        // observations never keep removed popup windows or their parents alive.
        self.phase = Phase::Complete;
        *self.result.borrow_mut() = Some(outcome);
        event_loop.exit();
    }

    fn check_exit(&mut self, event_loop: &RunnerEventLoop) -> bool {
        if self.surfaces_lost && !matches!(self.phase, Phase::Complete) {
            // Bulk teardown has separate, unresolved native-parent lifetime
            // constraints. An interrupted desktop fixture fails through its
            // normal-close cleanup.
            self.finish(
                event_loop,
                Err(io::Error::other(
                    "desktop surfaces became unavailable during popup-flow observations",
                )
                .into()),
            );

            return true;
        }

        if event_loop.exiting() && !matches!(self.phase, Phase::Complete) {
            self.finish(
                event_loop,
                Err(
                    io::Error::other("Runner exited before completing popup-flow observations")
                        .into(),
                ),
            );

            return true;
        }

        false
    }

    fn advance(&mut self, event_loop: &RunnerEventLoop) -> GuiResult<()> {
        let next = match &self.phase {
            Phase::Child { session, deadline } => {
                require(
                    Instant::now() < *deadline,
                    "timed out awaiting native submenu focus",
                )?;

                if scenarios::child_has_focus(&self.runner, session)? {
                    let session = scenarios::complete_menu_and_open_color(
                        &mut self.runner,
                        event_loop,
                        session,
                    )?;
                    Some(Phase::Color {
                        session,
                        deadline: Instant::now() + FOCUS_TIMEOUT,
                    })
                } else {
                    None
                }
            }
            Phase::Color { session, deadline } => {
                require(
                    Instant::now() < *deadline,
                    "timed out awaiting native color-popup focus",
                )?;

                if scenarios::color_has_focus(&self.runner, session)? {
                    let session = scenarios::focus_external(&mut self.runner, event_loop, session)?;
                    Some(Phase::External {
                        session,
                        focus: ExternalFocus::Waiting,
                        deadline: Instant::now() + FOCUS_TIMEOUT,
                    })
                } else {
                    None
                }
            }

            Phase::External {
                session,
                focus,
                deadline,
            } => {
                require(
                    Instant::now() < *deadline,
                    "timed out awaiting native external focus and popup dismissal",
                )?;

                if matches!(focus, ExternalFocus::Observed)
                    && session.window.has_focus()
                    && self.runner.popups.is_empty()
                {
                    require(
                        self.runner.popups.pending_focus_is_empty(),
                        "external dismissal retained queued closes",
                    )?;
                    require(
                        session.popup.upgrade().is_none(),
                        "external dismissal retained the popup Rc",
                    )?;
                    eprintln!(
                        "[popup-flow] native external focus, normal dismissal and popup Rc release observed"
                    );
                    self.finish(event_loop, Ok(()));
                    return Ok(());
                }

                None
            }
            Phase::Initial => {
                return Err(io::Error::other(
                    "event loop waited before initializing fixture surfaces",
                )
                .into());
            }
            Phase::Complete => return Ok(()),
        };

        if let Some(next) = next {
            self.phase = next;
        }

        let deadline = match &self.phase {
            Phase::Child { deadline, .. }
            | Phase::Color { deadline, .. }
            | Phase::External { deadline, .. } => *deadline,
            Phase::Initial | Phase::Complete => return Ok(()),
        };

        // Runner selects its normal scheduling first; bounded polling is confined
        // to this ignored observation fixture and never changes production cadence.
        event_loop.wait_until(Some(deadline.min(Instant::now() + OBSERVATION_INTERVAL)));
        Ok(())
    }
}

fn unscripted_input(event: &WindowEvent) -> bool {
    // Keep this exclusion list explicit: in particular never filter focus,
    // redraw, resize, occlusion or lifecycle events to make a scenario pass.
    matches!(
        event,
        WindowEvent::PointerLeft
            | WindowEvent::PointerMoved(_)
            | WindowEvent::MouseInput { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::Keyboard(_)
            | WindowEvent::ModifiersChanged(_)
            | WindowEvent::Ime(_)
    )
}

impl EventHandler for Harness {
    fn surfaces_lost(&mut self) {
        self.surfaces_lost = true;
    }

    fn key_binding(&mut self, event_loop: &RunnerEventLoop, window: WindowId, action: &str) {
        self.runner.key_binding(event_loop, window, action);
    }

    fn resumed(&mut self, event_loop: &RunnerEventLoop) {
        if matches!(self.phase, Phase::Complete) {
            return;
        }

        self.runner.resumed(event_loop);
        self.check_exit(event_loop);
    }

    fn surfaces_ready(&mut self, event_loop: &RunnerEventLoop) {
        if !matches!(self.phase, Phase::Initial) {
            return;
        }

        self.runner.surfaces_ready(event_loop);

        if self.check_exit(event_loop) {
            return;
        }

        match scenarios::open_menu(&mut self.runner, event_loop) {
            Ok(session) => {
                self.phase = Phase::Child {
                    session,
                    deadline: Instant::now() + FOCUS_TIMEOUT,
                }
            }
            Err(error) => self.finish(event_loop, Err(error)),
        }
    }

    fn window_event(&mut self, event_loop: &RunnerEventLoop, id: WindowId, event: WindowEvent) {
        if matches!(self.phase, Phase::Complete) || unscripted_input(&event) {
            return;
        }

        if let WindowEvent::Focused(focused) = &event {
            eprintln!("[popup-flow] native focus {id:?}: {focused}");

            if *focused
                && let Phase::External { session, focus, .. } = &mut self.phase
                && session.window.id() == id
            {
                *focus = ExternalFocus::Observed;
            }
        }

        self.runner.window_event(event_loop, id, event);
        self.check_exit(event_loop);
    }

    fn wake(&mut self, event_loop: &RunnerEventLoop) {
        if matches!(self.phase, Phase::Complete) {
            return;
        }

        self.runner.wake(event_loop);
        self.check_exit(event_loop);
    }

    fn about_to_wait(&mut self, event_loop: &RunnerEventLoop) {
        if matches!(self.phase, Phase::Complete) {
            return;
        }

        self.runner.about_to_wait(event_loop);

        if self.check_exit(event_loop) {
            return;
        }

        if let Err(error) = self.advance(event_loop) {
            self.finish(event_loop, Err(error));
        }
    }
}

#[test]
#[ignore = "requires a Windows desktop; run exactly this case alone in its process"]
fn windows_popup_opening_focus_and_owner_input() -> GuiResult<()> {
    let result = Rc::new(RefCell::new(None));

    backend::run_on_test_thread(|startup| {
        let wake = startup.wake;
        let runner = Runner::new(
            RenderContext::new(startup.display, false, wake.clone()),
            TraceApp::new(false),
            FrameWakeScheduler::new(wake.clone()),
            text_input::test_context_menu_labels(),
            LiveAppearance::new(Appearance::Dark).reader(),
            PopupCommandQueue::new(),
            NativeApplication::new(wake.clone())?,
            PreferencesMonitor::new(wake),
        )?;

        Ok(Harness {
            runner,
            phase: Phase::Initial,
            surfaces_lost: false,
            result: result.clone(),
        })
    })?;
    result.borrow_mut().take().ok_or_else(|| {
        io::Error::other("popup-flow event loop exited without publishing observations")
    })?
}
