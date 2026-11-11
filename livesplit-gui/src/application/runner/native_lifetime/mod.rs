//! Opt-in real-window coverage of popup ownership and native teardown boundaries.
//!
//! Each case owns one event loop/process. The runner creates and presents a real
//! owner/root/child chain; native Destroyed events are observed after release.
//! Controlled lifecycle calls are scripted, not OS input injection. The final
//! scenario exits with live windows so actual runner Drop happens after pumping;
//! Wayland protocol tracing must additionally inspect that backend shutdown path.

// Reuse the platform-independent application fixture in both native harnesses.
// Windows already includes it through the focus harness; Linux selects that same
// source here. Each target loads it once, without another wide Application impl.
#[cfg(target_os = "linux")]
#[path = "../../tests/popup_focus_flow/app.rs"]
mod app;

#[cfg(target_os = "windows")]
use crate::application::tests::popup_focus_flow::app;
use crate::{
    PopupCommandQueue, WindowId,
    application::{GuiResult, PopupUpdate, Runner},
    graphics::Point,
    platform::{
        application::Session as NativeApplication,
        backend::EventLoop as RunnerEventLoop,
        pacing::start_frame_wake_scheduler,
        preferences::Monitor as PreferencesMonitor,
        windowing::EventHandler,
        winit::{event_loop::wake_handle, handler as winit_handler, window as winit_window},
    },
    popup_runtime::{PopupSourceId, PopupWindow},
    rendering::RenderContext,
    text_input,
    theme::{Appearance, LiveAppearance},
    wake::WakeHandle,
    widgets::TooltipPopupRequest,
};
use app::{OWNER_KEY, TraceApp};
use dpi::PhysicalPosition;
use std::{
    array::IntoIter,
    cell::RefCell,
    io, mem,
    rc::{Rc, Weak},
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    raw_window_handle::HasWindowHandle,
    window::{Window, WindowId as NativeWindowId},
};

// Bounds asynchronous configure/presentation/destruction observations only. A
// blocked native call is outside this deadline; production pacing does not use it.
const OBSERVATION_TIMEOUT: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(10);
// Logical pixels: a small visible surface with an inset anchor, independent of
// any user content or monitor geometry. Only lifecycle ordering is under test.
const POPUP_SIZE: f64 = 40.0;
const POPUP_OFFSET: f32 = 5.0;

#[derive(Clone, Copy, Debug)]
enum Mode {
    OwnerClose,
    Suspended,
    DestroySurfaces,
    RunnerDrop,
    RetainedParent,
    ExitWithLiveWindows,
}

const MODES: [Mode; 6] = [
    Mode::OwnerClose,
    Mode::Suspended,
    Mode::DestroySurfaces,
    Mode::RunnerDrop,
    Mode::RetainedParent,
    Mode::ExitWithLiveWindows,
];

struct Session {
    runner: Runner<TraceApp>,
    // Native identity order is owner, root, child; Weak observations retain none.
    ids: [WindowId; 3],
    windows: [Weak<dyn Window>; 3],
    mode: Mode,
    deadline: Instant,
    _retained_scheduler_wake: Option<WakeHandle>,
}

struct Opening {
    runner: Runner<TraceApp>,
    owner: WindowId,
    owner_window: Weak<dyn Window>,
    mode: Mode,
    deadline: Instant,
    retained_scheduler_wake: Option<WakeHandle>,
}

enum Phase {
    Initial,
    // xdg-shell requires a mapped parent. Present ordinary windows before
    // creating a root popup, and present that root before creating its child.
    PresentingOwners(Box<Opening>),
    PresentingRoot {
        opening: Box<Opening>,
        root: WindowId,
    },
    Painting(Box<Session>),
    Released {
        ids: [WindowId; 3],
        destroyed: Vec<WindowId>,
        deadline: Instant,
    },
    // Keep the session owned until winit drops the application after loop exit.
    ExitWithLiveWindows {
        _session: Box<Session>,
    },
    Complete,
}

struct Harness {
    gpu: bool,
    modes: IntoIter<Mode, 6>,
    phase: Phase,
    result: Rc<RefCell<Option<GuiResult<()>>>>,
    exit_windows: Rc<RefCell<Vec<Weak<dyn Window>>>>,
}

fn require(condition: bool, message: &str) -> GuiResult<()> {
    if condition {
        Ok(())
    } else {
        Err(io::Error::other(message).into())
    }
}

fn queue_popup(runner: &Runner<TraceApp>, owner: WindowId) -> GuiResult<()> {
    runner
        .popup_commands
        .producer()
        .request_popup_open(PopupWindow::tooltip(
            PopupSourceId::new(),
            owner,
            TooltipPopupRequest {
                text: String::new(),
                style: Appearance::Dark.tooltip_style(),
                logical_position: Point::new(POPUP_OFFSET, POPUP_OFFSET),
                screen_position: PhysicalPosition::new(0, 0),
                logical_width: POPUP_SIZE,
                logical_height: POPUP_SIZE,
                native_owner: None,
            },
        ))?;
    Ok(())
}

fn open_popup(
    runner: &mut Runner<TraceApp>,
    event_loop: &dyn ActiveEventLoop,
    owner: WindowId,
) -> GuiResult<WindowId> {
    queue_popup(runner, owner)?;
    runner.sync_popup(RunnerEventLoop::from_winit(event_loop))?;
    runner
        .popups
        .iter()
        .find(|entry| entry.popup.owner_window_id() == owner)
        .map(|entry| entry.id())
        .ok_or_else(|| io::Error::other("native fixture popup was not created").into())
}

impl Harness {
    fn finish(&mut self, event_loop: &dyn ActiveEventLoop, outcome: GuiResult<()>) {
        // Release live runner state before publishing the result, including after
        // a failed observation. No RefCell borrow crosses native destruction.
        self.phase = Phase::Complete;
        *self.result.borrow_mut() = Some(outcome);
        event_loop.exit();
    }

    fn start(&mut self, event_loop: &dyn ActiveEventLoop) -> GuiResult<()> {
        let Some(mode) = self.modes.next() else {
            return Err(io::Error::other(
                "native fixture exhausted its modes without exit coverage",
            )
            .into());
        };

        eprintln!("[popup-lifetime] starting {mode:?}, GPU={}", self.gpu);

        let context = RenderContext::new(
            event_loop.owned_display_handle(),
            self.gpu,
            wake_handle(event_loop.create_proxy()),
        );

        let (scheduler, retained_wake) =
            start_frame_wake_scheduler(wake_handle(event_loop.create_proxy()));
        let mut runner = Runner::new(
            context,
            TraceApp::new(true),
            scheduler,
            text_input::test_context_menu_labels(),
            LiveAppearance::new(Appearance::Dark).reader(),
            PopupCommandQueue::new(),
            NativeApplication::new(wake_handle(event_loop.create_proxy()))?,
            PreferencesMonitor::new(wake_handle(event_loop.create_proxy())),
        )?;
        runner.sync_windows(RunnerEventLoop::from_winit(event_loop))?;
        let owner = runner
            .windows
            .get(&OWNER_KEY)
            .ok_or_else(|| io::Error::other("native fixture owner missing"))?;
        let owner_id = owner.id();
        let owner_window = Rc::downgrade(owner.window.native().winit());
        self.phase = Phase::PresentingOwners(Box::new(Opening {
            runner,
            owner: owner_id,
            owner_window,
            mode,
            deadline: Instant::now() + OBSERVATION_TIMEOUT,
            retained_scheduler_wake: retained_wake,
        }));
        Ok(())
    }

    fn open_child(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        mut opening: Opening,
        root: WindowId,
    ) -> GuiResult<()> {
        let child = open_popup(&mut opening.runner, event_loop, root)?;

        let popup_window = |id| {
            opening
                .runner
                .popups
                .iter()
                .find(|entry| entry.id() == id)
                .map(|entry| Rc::downgrade(entry.window_state.window.native().winit()))
                .ok_or_else(|| io::Error::other("native fixture popup missing"))
        };

        let windows = [
            opening.owner_window.clone(),
            popup_window(root)?,
            popup_window(child)?,
        ];
        #[cfg(target_os = "windows")]
        require(
            opening
                .runner
                .popups
                .iter()
                .all(|entry| entry.window_state.presenter.is_gpu() == self.gpu),
            "native fixture selected the wrong presentation backend",
        )?;
        self.phase = Phase::Painting(Box::new(Session {
            runner: opening.runner,
            ids: [opening.owner, root, child],
            windows,
            mode: opening.mode,
            deadline: opening.deadline,
            _retained_scheduler_wake: opening.retained_scheduler_wake,
        }));
        Ok(())
    }

    fn release(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        mut session: Box<Session>,
    ) -> GuiResult<()> {
        let ids = session.ids;
        session
            .runner
            .defer_popup_focus_update(ids[1], PopupUpdate::close_hierarchy());
        session
            .runner
            .defer_popup_focus_update(ids[2], PopupUpdate::close());
        require(
            session.runner.popups.pending_focus().count() == 2,
            "native fixture did not stage both blur decisions",
        )?;

        if matches!(session.mode, Mode::ExitWithLiveWindows) {
            self.exit_windows
                .borrow_mut()
                .extend(session.windows.iter().cloned());
            self.phase = Phase::ExitWithLiveWindows { _session: session };
            *self.result.borrow_mut() = Some(Ok(()));
            event_loop.exit();
            return Ok(());
        }

        session.runner.app.close_owner();

        match session.mode {
            Mode::OwnerClose => {
                winit_handler::window_event(
                    &mut session.runner,
                    event_loop,
                    winit_window::native_window_id(ids[0]),
                    WindowEvent::CloseRequested,
                );
                // A deferred open that outlives its owner must not create an
                // orphan window or use the request's cached native ownership.
                queue_popup(&session.runner, ids[0])?;
                session
                    .runner
                    .sync_popup(RunnerEventLoop::from_winit(event_loop))?;
            }
            Mode::Suspended => session.runner.surfaces_lost(),
            Mode::DestroySurfaces => session.runner.surfaces_lost(),
            Mode::RetainedParent => {
                // Deliberately bypass normal owner removal to exercise the owning
                // guard itself. Dropping the owner state must leave its native
                // window valid until the live popup descendants release.
                drop(session.runner.windows.remove(&OWNER_KEY, |_| {}));
                let owner = session.windows[0]
                    .upgrade()
                    .ok_or_else(|| io::Error::other("popup did not retain its parent"))?;
                require(
                    owner.window_handle().is_ok(),
                    "retained parent lost its native handle",
                )?;
            }
            Mode::RunnerDrop => {}
            Mode::ExitWithLiveWindows => unreachable!("live-exit mode returned above"),
        }

        if matches!(
            session.mode,
            Mode::OwnerClose | Mode::Suspended | Mode::DestroySurfaces
        ) {
            require(
                session.runner.popups.is_empty() && session.runner.popups.pending_focus_is_empty(),
                "native lifecycle left popup entries or stale blur decisions",
            )?;
        }

        let windows = session.windows.clone();
        // This also releases the fixture's independent keepalive window.
        drop(session);
        require(
            windows.iter().all(|window| window.upgrade().is_none()),
            "native lifecycle retained a released window",
        )?;
        require(
            !event_loop.exiting(),
            "native fixture exited before observing destruction",
        )?;

        self.phase = Phase::Released {
            ids,
            destroyed: Vec::new(),
            deadline: Instant::now() + OBSERVATION_TIMEOUT,
        };

        Ok(())
    }

    fn advance(&mut self, event_loop: &dyn ActiveEventLoop) -> GuiResult<()> {
        match &mut self.phase {
            Phase::PresentingOwners(opening) => {
                require(
                    Instant::now() < opening.deadline,
                    "native owner presentation timed out",
                )?;
                let keys: Vec<_> = opening.runner.windows.keys().copied().collect();

                for key in keys {
                    opening.runner.render_window(key)?;
                }

                if opening
                    .runner
                    .windows
                    .values()
                    .any(|state| state.frame_clock.last_presented_at().is_none())
                {
                    return Ok(());
                }
            }
            Phase::PresentingRoot { opening, root } => {
                require(
                    Instant::now() < opening.deadline,
                    "native root presentation timed out",
                )?;
                opening.runner.render_popup(*root)?;

                if opening
                    .runner
                    .popups
                    .iter()
                    .any(|entry| entry.window_state.frame_clock.last_presented_at().is_none())
                {
                    return Ok(());
                }
            }
            Phase::Painting(session) => {
                require(
                    Instant::now() < session.deadline,
                    "native popup presentation timed out",
                )?;

                for id in &session.ids[1..] {
                    session.runner.render_popup(*id)?;
                }

                if session
                    .runner
                    .popups
                    .entries()
                    .iter()
                    .any(|entry| entry.window_state.frame_clock.last_presented_at().is_none())
                {
                    return Ok(());
                }
            }

            Phase::Released {
                ids,
                destroyed,
                deadline,
            } => {
                require(
                    Instant::now() < *deadline,
                    "native window destruction timed out",
                )?;

                if destroyed.len() != ids.len() {
                    return Ok(());
                }

                require(
                    destroyed.iter().position(|id| *id == ids[2])
                        < destroyed.iter().position(|id| *id == ids[1])
                        && destroyed.iter().position(|id| *id == ids[1])
                            < destroyed.iter().position(|id| *id == ids[0]),
                    "native destruction did not release descendants before parents",
                )?;
                return self.start(event_loop);
            }
            Phase::Initial | Phase::ExitWithLiveWindows { .. } | Phase::Complete => return Ok(()),
        }

        match mem::replace(&mut self.phase, Phase::Complete) {
            Phase::PresentingOwners(mut opening) => {
                let root = open_popup(&mut opening.runner, event_loop, opening.owner)?;
                self.phase = Phase::PresentingRoot { opening, root };
            }
            Phase::PresentingRoot { opening, root } => {
                self.open_child(event_loop, *opening, root)?
            }
            Phase::Painting(session) => self.release(event_loop, session)?,
            Phase::Initial
            | Phase::Released { .. }
            | Phase::ExitWithLiveWindows { .. }
            | Phase::Complete => {
                unreachable!("only a ready presentation phase advances to its next stage");
            }
        }

        Ok(())
    }
}

impl ApplicationHandler for Harness {
    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        if let Err(error) = self.start(event_loop) {
            self.finish(event_loop, Err(error));
        }
    }

    fn window_event(&mut self, _: &dyn ActiveEventLoop, id: NativeWindowId, event: WindowEvent) {
        let id = winit_window::window_id(id);
        // No native focus/input callback may alter the scripted lifetime scenario.
        if matches!(event, WindowEvent::Destroyed)
            && let Phase::Released { ids, destroyed, .. } = &mut self.phase
            && ids.contains(&id)
            && !destroyed.contains(&id)
        {
            destroyed.push(id);
        }
    }

    fn about_to_wait(&mut self, event_loop: &dyn ActiveEventLoop) {
        if let Err(error) = self.advance(event_loop) {
            self.finish(event_loop, Err(error));
        }

        if !event_loop.exiting() {
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + POLL_INTERVAL));
        }
    }
}

fn run(gpu: bool) -> GuiResult<()> {
    #[cfg(target_os = "windows")]
    use winit::platform::windows::EventLoopBuilderExtWindows;

    let mut builder = EventLoop::builder();

    #[cfg(target_os = "windows")]
    EventLoopBuilderExtWindows::with_any_thread(&mut builder, true);
    #[cfg(target_os = "linux")]
    {
        use winit::platform::{wayland::EventLoopBuilderExtWayland, x11::EventLoopBuilderExtX11};

        EventLoopBuilderExtWayland::with_any_thread(&mut builder, true);
        EventLoopBuilderExtX11::with_any_thread(&mut builder, true);
    }

    let event_loop = builder.build()?;
    let result = Rc::new(RefCell::new(None));
    let exit_windows = Rc::new(RefCell::new(Vec::new()));
    event_loop.run_app(Harness {
        gpu,
        modes: MODES.into_iter(),
        phase: Phase::Initial,
        result: result.clone(),
        exit_windows: exit_windows.clone(),
    })?;
    result
        .borrow_mut()
        .take()
        .ok_or_else(|| io::Error::other("native fixture exited without a result"))??;
    require(
        exit_windows.borrow().len() == 3
            && exit_windows
                .borrow()
                .iter()
                .all(|window| window.upgrade().is_none()),
        "implicit exit did not release the live owner/root/child chain",
    )
}

#[test]
#[ignore = "requires a desktop and native software surfaces; run alone in its process"]
fn software_popup_lifetime_paths() -> GuiResult<()> {
    run(false)
}

#[cfg(target_os = "windows")]
#[test]
#[ignore = "requires a Windows desktop and D3D12; run alone in its process"]
fn gpu_popup_lifetime_paths() -> GuiResult<()> {
    run(true)
}
