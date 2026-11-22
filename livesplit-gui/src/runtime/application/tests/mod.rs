//! Existing Windows desktop harnesses for application and presentation behavior.
//!
//! Each ignored test keeps its own event loop/process requirement. These harnesses
//! inspect UI-thread runner state directly and exercise native interaction sequences.
//! The opt-in popup_focus_flow module additionally composes real runner opening,
//! controlled input and native focus observations in its own isolated process.
//!
//! The harnesses drive the runner through the windowing contract
//! (`platform::backend`), so they test whichever backend the build selects:
//! they implement `EventHandler`, create helper windows with `WindowSpec`s and
//! deliver the contract's window events. Native state the contract does not
//! expose (visibility, styles, pixels) is read through the window's HWND.

mod dropdown_scroll;
mod popup_acrylic;
pub(crate) mod popup_focus_flow;
mod size_move;
mod title_bar;

use crate::{
    ClickSettings, FrameRequest, PopupCommandQueue, WindowLevel,
    appearance::theme::{Appearance, LiveAppearance},
    graphics::{Color, Paint, Point, Rect, surfaces, text::FontMgr},
    interaction::events::{CursorIcon, ElementState, MouseButton},
    platform::{
        backend::{self, EventLoop as RunnerEventLoop},
        controls::scroll_regions as scroll,
        desktop::{
            application::Session as NativeApplication, preferences::Monitor as PreferencesMonitor,
        },
        os::windows::present::window_hwnd,
        window::center_owned_window,
        windowing::{
            EventHandler, EventLoopOps, NativeWindowOps, SurfaceRequirements,
            WindowEvent as GuiWindowEvent, WindowSpec, handles::WindowHandle,
        },
    },
    runtime::application::{frame_clock::SOFTWARE_FRAME_INTERVAL, *},
    text::editor as text_input,
    widgets::{self, DropdownHandle, Update},
};
use dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize};
use std::{
    cell::Cell,
    panic,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{self, WM_MOUSEMOVE};

/// The key of helper windows the harnesses create beside the fixture
/// application's own windows (whose keys are small), so the two never meet.
const HELPER_WINDOW: WindowKey = WindowKey::new(u64::MAX);

/// A hidden helper window of `size`, owned by `owner` if given.
#[track_caller]
pub(crate) fn helper_window(
    event_loop: &RunnerEventLoop,
    size: PhysicalSize<u32>,
    owner: Option<&NativeWindow>,
    surface: SurfaceRequirements,
) -> NativeWindow {
    let definition = WindowDefinition::new(HELPER_WINDOW, "")
        .surface_size(size)
        .show_in_taskbar(owner.is_none());

    event_loop
        .create_window(&WindowSpec {
            definition: &definition,
            owner,
            transparent: false,
            surface,
        })
        .expect("the desktop creates helper windows")
}

/// Run `test` once inside an event loop on this thread, as soon as windows
/// can be created, then end the loop. Panics in `test` fail the caller; a
/// loop that ends without running `test` fails it too.
#[track_caller]
pub(crate) fn with_event_loop(test: impl FnOnce(&RunnerEventLoop) + 'static) {
    type Test = Box<dyn FnOnce(&RunnerEventLoop)>;

    struct Once {
        test: Option<Test>,
        ran: Rc<Cell<bool>>,
    }

    impl EventHandler for Once {
        fn resumed(&mut self, _: &RunnerEventLoop) {}

        fn surfaces_ready(&mut self, event_loop: &RunnerEventLoop) {
            if let Some(test) = self.test.take() {
                test(event_loop);
                self.ran.set(true);
            }

            event_loop.exit();
        }

        fn surfaces_lost(&mut self) {}

        fn about_to_wait(&mut self, _: &RunnerEventLoop) {}

        fn window_event(&mut self, _: &RunnerEventLoop, _: WindowId, _: GuiWindowEvent) {}

        fn wake(&mut self, _: &RunnerEventLoop) {}

        fn key_binding(&mut self, _: &RunnerEventLoop, _: WindowId, _: &str) {}
    }

    let ran = Rc::new(Cell::new(false));
    let handler = Once {
        test: Some(Box::new(test)),
        ran: ran.clone(),
    };

    backend::run_on_test_thread(|_| Ok(handler)).expect("the desktop runs an event loop");
    assert!(ran.get(), "the event loop ended before running the test");
}

/// Whether `window` is visible on the desktop, read from its HWND.
#[track_caller]
pub(crate) fn native_visible(window: &NativeWindow) -> bool {
    let hwnd = window_hwnd(window).expect("desktop windows have an HWND");

    // SAFETY: Queries a live window of this thread.
    unsafe { WindowsAndMessaging::IsWindowVisible(hwnd) != 0 }
}

#[test]
#[ignore = "creates hidden Win32 owner and dialog windows"]
fn owned_dialogs_survive_owner_first_release_until_the_last_dialog_drops() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GW_OWNER, GetWindow, IsWindow};

    with_event_loop(|event_loop| {
        let size = PhysicalSize::new(64, 48);
        let surface = SurfaceRequirements::default();
        for owner_first in [false, true] {
            let owner = helper_window(event_loop, size, None, surface);
            let dialog = helper_window(event_loop, size, Some(&owner), surface);
            let prompt = helper_window(event_loop, size, Some(&dialog), surface);
            let [owner_hwnd, dialog_hwnd, prompt_hwnd] =
                [&owner, &dialog, &prompt].map(|window| window_hwnd(window).unwrap());
            // SAFETY: These hidden windows belong to this thread. The test
            // creates no more windows between releasing and probing them.
            let exists = |hwnd| unsafe { IsWindow(hwnd) != 0 };
            // SAFETY: Both dialogs are live and we only query their owners.
            unsafe {
                assert_eq!(GetWindow(dialog_hwnd, GW_OWNER), owner_hwnd);
                assert_eq!(GetWindow(prompt_hwnd, GW_OWNER), dialog_hwnd);
            }

            if owner_first {
                drop(owner);
                drop(dialog);
                assert!(
                    exists(prompt_hwnd),
                    "the retained dialog was destroyed with its owner"
                );
                assert!(exists(dialog_hwnd) && exists(owner_hwnd));
                drop(prompt);
            } else {
                drop(prompt);
                assert!(!exists(prompt_hwnd) && exists(dialog_hwnd));
                drop(dialog);
                assert!(!exists(dialog_hwnd) && exists(owner_hwnd));
                drop(owner);
            }
            assert!(
                ![prompt_hwnd, dialog_hwnd, owner_hwnd]
                    .into_iter()
                    .any(exists)
            );
        }
    });
}

// Called by the hardware lifecycle test, inside its existing event loop. Winit
// allows only one event loop per process, so a separate native #[test] could
// fail depending on test ordering rather than on presentation behavior.
#[track_caller]
pub(crate) fn assert_frame_pacing(
    context: &RenderContext,
    event_loop: &RunnerEventLoop,
    gpu: bool,
) {
    let window = helper_window(
        event_loop,
        PhysicalSize::new(64, 48),
        None,
        context.surface_requirements(),
    );
    let preferences = PreferencesMonitor::new(event_loop.waker());
    let mut state = WindowState::for_popup(
        context,
        WindowHandle::new(window),
        None,
        false,
        &preferences,
        &scroll::Input::new(),
        event_loop.waker(),
    )
    .unwrap();
    assert_eq!(state.presenter.is_gpu(), gpu);
    let now = Instant::now();

    assert_eq!(
        state.animation_deadline(true, now),
        (!state.presenter.is_frame_paced()).then_some(now)
    );

    assert_eq!(state.animation_deadline(false, now), None);

    for _ in 0..3 {
        state.request_redraw();
        // Pending timer-paced redraws must disarm the timer to avoid repeatedly
        // posting a past deadline and starving WM_PAINT. Native pacing never
        // acquires a synthetic deadline in the first place.
        assert_eq!(state.animation_deadline(true, Instant::now()), None);
        let timeout = Instant::now() + Duration::from_secs(2);

        while !state.begin_redraw().unwrap() {
            assert!(Instant::now() < timeout, "window frame admission stalled");
            thread::sleep(Duration::from_millis(1));
        }

        // A permit remains available until actually drawn, including if the
        // backend coalesces several readiness/input events before
        // RedrawRequested.
        assert!(state.begin_redraw().unwrap());
        state
            .render(|frame, _, _, _| {
                frame.cleared().clear(Color::RED);
                Ok(None)
            })
            .unwrap();
        assert!(!state.redraw_pending.get());
        let deadline = state.animation_deadline(true, Instant::now());

        assert_eq!(
            deadline,
            if state.presenter.is_frame_paced() {
                None
            } else {
                Some(state.frame_clock.last_presented_at().unwrap() + SOFTWARE_FRAME_INTERVAL)
            }
        );
    }

    state.occluded = true;
    assert!(!state.begin_redraw().unwrap());
    assert_eq!(state.animation_deadline(true, Instant::now()), None);
    state.occluded = false;
    state.resize_render_targets(0, 0).unwrap();
    assert!(!state.begin_redraw().unwrap());
    assert_eq!(state.animation_deadline(true, Instant::now()), None);
}

// Run separately from the presentation lifecycle test: the winit backend
// permits one event loop per process. This exercises the real popup runner and native WM_PAINT,
// rather than manually calling render() as the bitmap lifecycle test does.
#[test]
#[ignore = "requires a Windows desktop; run this test separately"]
fn software_popup_shows_immediately_and_renders_on_redraw() {
    assert_popup_shows_immediately_and_renders_on_redraw(false, PopupFixture::Menu);
}

#[test]
#[ignore = "requires a Windows desktop and D3D12; run this test separately"]
fn gpu_popup_shows_immediately_and_renders_on_redraw() {
    assert_popup_shows_immediately_and_renders_on_redraw(true, PopupFixture::Menu);
}

#[test]
#[ignore = "requires a Windows desktop; run this test separately"]
fn dropdown_keeps_its_owner_active_and_closes_on_external_focus() {
    assert_popup_shows_immediately_and_renders_on_redraw(false, PopupFixture::Dropdown);
}

#[test]
#[ignore = "requires a Windows desktop; run this test separately"]
fn scrolling_the_owner_dismisses_the_dropdown_while_list_scrolling_keeps_it_open() {
    assert_popup_shows_immediately_and_renders_on_redraw(false, PopupFixture::ScrollingDropdown);
}

#[test]
#[ignore = "requires a Windows 11 SDR desktop with transparency effects on; run separately"]
fn software_menu_acrylic_matches_explorer_in_both_themes() {
    assert_popup_shows_immediately_and_renders_on_redraw(false, PopupFixture::MenuTints);
}

#[test]
#[ignore = "requires a Windows 11 SDR desktop, a GPU and transparency effects; run separately"]
fn gpu_menu_acrylic_matches_explorer_in_both_themes() {
    assert_popup_shows_immediately_and_renders_on_redraw(true, PopupFixture::MenuTints);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PopupFixture {
    Menu,
    Dropdown,
    ScrollingDropdown,
    MenuTints,
}

#[track_caller]
fn assert_popup_shows_immediately_and_renders_on_redraw(
    hardware_acceleration: bool,
    fixture: PopupFixture,
) {
    use crate::widgets::{
        ContextMenuTrigger, PopupMenuEntry, PopupMenuHandle, overlays::source::PopupSourceId,
    };

    /// How long setup may take: opening and painting the popup, and the
    /// first frames of its owner. A debug build spends about two seconds on
    /// its first text (creating Skia's font manager and shaping), before or
    /// after the popup's first frame depending on the backend's frame order,
    /// which says nothing about popups.
    const SETUP_TIMEOUT: Duration = Duration::from_secs(5);
    /// How long the dropdown may take to close once an external window took
    /// focus.
    const DISMISSAL_TIMEOUT: Duration = Duration::from_secs(1);
    /// How often the watchdog wakes the loop, so timeouts are noticed even
    /// when nothing else happens.
    const WATCHDOG_INTERVAL: Duration = Duration::from_millis(50);

    struct Harness {
        runner: Runner<MenuApp>,
        appearance: LiveAppearance,
        /// When the fixture gives up: after setup, and once an external window
        /// took focus, shortly after that.
        deadline: Instant,
        rendered: Rc<Cell<bool>>,
        hardware_acceleration: bool,
        fixture: PopupFixture,
        external: Option<NativeWindow>,
        dismissed: Rc<Cell<bool>>,
    }
    impl EventHandler for Harness {
        fn resumed(&mut self, event_loop: &RunnerEventLoop) {
            self.runner.resumed(event_loop);
        }

        fn surfaces_ready(&mut self, event_loop: &RunnerEventLoop) {
            self.runner.surfaces_ready(event_loop);
            if self.fixture == PopupFixture::ScrollingDropdown {
                // Its opening click needs the real panel layout from the
                // first admitted owner frame.
                return;
            }

            let owner = &self
                .runner
                .windows
                .get(&WindowKey::new(1))
                .expect("the desktop fixture opens its owner before interacting")
                .window;
            // The menu is topmost. Keep its test pattern directly behind it
            // even when Windows leaves another application in the foreground.
            if self.fixture == PopupFixture::MenuTints
                || (!self.hardware_acceleration && self.fixture == PopupFixture::Menu)
            {
                owner.native().set_window_level(WindowLevel::AlwaysOnTop);
            }
            // Keep the entire blur kernel over our solid test color. A menu
            // near the owner's edge would also sample its caption or desktop.
            if self.fixture == PopupFixture::MenuTints {
                owner
                    .native()
                    .request_surface_size(LogicalSize::new(400.0, 240.0).into())
                    .expect("the Win32 test owner resizes before opening its menu");
            }

            // Use a nonzero desktop origin: passing screen coordinates to an
            // owner-relative API otherwise appears correct when the owner is at (0, 0).
            owner
                .native()
                .set_outer_position(PhysicalPosition::new(120, 100));
            // Dialog centering uses the same owned-window API as popup creation.
            // Verify the native result, not just the coordinates the backend
            // was given.
            let dialog = helper_window(
                event_loop,
                PhysicalSize::new(60, 40),
                Some(owner.native()),
                SurfaceRequirements::default(),
            );
            center_owned_window(&dialog, owner.native());
            let owner_position = owner.native().outer_position().unwrap();
            let owner_size = owner.native().outer_size();
            let dialog_position = dialog.outer_position().unwrap();
            let dialog_size = dialog.outer_size();
            let dialog_hwnd = window_hwnd(&dialog).unwrap();
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                GWL_STYLE, GetWindowLongPtrW, WS_CAPTION, WS_SYSMENU,
            };

            let dialog_style = unsafe { GetWindowLongPtrW(dialog_hwnd, GWL_STYLE) } as u32;

            assert_eq!(
                dialog_style & (WS_CAPTION | WS_SYSMENU),
                WS_CAPTION | WS_SYSMENU,
                "ordinary owned dialog lost its title bar"
            );

            for (parent_position, parent_size, child_position, child_size) in [
                (
                    owner_position.x,
                    owner_size.width,
                    dialog_position.x,
                    dialog_size.width,
                ),
                (
                    owner_position.y,
                    owner_size.height,
                    dialog_position.y,
                    dialog_size.height,
                ),
            ] {
                assert!(
                    ((2 * child_position + child_size as i32)
                        - (2 * parent_position + parent_size as i32))
                        .abs()
                        <= 1,
                    "owned dialog is not centered on its owner"
                );
            }

            drop(dialog);
            let origin = owner.surface_screen_position();
            let anchor = match self.fixture {
                PopupFixture::Menu => Point::new(5.0, 5.0),
                PopupFixture::Dropdown | PopupFixture::ScrollingDropdown => Point::new(5.0, 35.0),
                PopupFixture::MenuTints => Point::new(96.0, 96.0),
            };
            let offset =
                LogicalPosition::new(anchor.x, anchor.y).to_physical::<i32>(owner.scale_factor());
            let expected_position = PhysicalPosition::new(origin.x + offset.x, origin.y + offset.y);

            if let Some(dropdown) = self.runner.app.dropdown.as_mut() {
                use crate::widgets::{Dropdown, Event, Widget};
                <Dropdown as Widget<()>>::layout(
                    dropdown,
                    &FontContext::new(FontMgr::new()),
                    Rect::from_xywh(5.0, 5.0, 180.0, 30.0),
                )
                .unwrap();
                <Dropdown as Widget<()>>::handle_event(
                    dropdown,
                    Event::PointerPosition {
                        position: Point::new(10.0, 10.0),
                    },
                );

                for state in [ElementState::Pressed, ElementState::Released] {
                    <Dropdown as Widget<()>>::handle_event(
                        dropdown,
                        Event::MouseInput {
                            click_settings: ClickSettings::SINGLE,
                            state,
                            button: MouseButton::Left,
                            position: Some(Point::new(10.0, 10.0)),
                            window: owner,
                        },
                    );
                }
            } else {
                assert!(
                    PopupMenuHandle::new([PopupMenuEntry::action(1, "Test action")])
                        .open_context_menu(
                            owner,
                            PopupSourceId::new(),
                            ContextMenuTrigger::Pointer(anchor),
                            180.0,
                            &self.runner.popup_commands.producer(),
                        )
                );
            }

            self.runner.sync_popup(event_loop).unwrap();
            let popup = &self.runner.popups.entries()[0];
            let actual_position = popup.window_state.window.surface_screen_position();

            assert_eq!(
                actual_position, expected_position,
                "popup anchor shifted on the desktop (owner client origin: {origin:?})"
            );

            assert_eq!(
                popup.window_state.presenter.is_gpu(),
                self.hardware_acceleration
            );

            assert!(native_visible(popup.window_state.window.native()));

            assert!(
                popup.window_state.frame_clock.last_presented_at().is_none(),
                "opening a popup must not draw a hidden frame"
            );

            assert!(popup.window_state.redraw_pending.get());
        }

        fn surfaces_lost(&mut self) {
            self.runner.surfaces_lost();
        }

        fn window_event(
            &mut self,
            event_loop: &RunnerEventLoop,
            id: WindowId,
            event: GuiWindowEvent,
        ) {
            let awaiting_first_frame = self.fixture == PopupFixture::ScrollingDropdown
                && self.runner.app.frames.load(Ordering::Relaxed) == 0;
            self.runner.window_event(event_loop, id, event);
            if awaiting_first_frame && self.runner.app.frames.load(Ordering::Relaxed) != 0 {
                dropdown_scroll::open(&mut self.runner, event_loop);
            }
        }

        fn wake(&mut self, event_loop: &RunnerEventLoop) {
            self.runner.wake(event_loop);
        }

        fn key_binding(&mut self, event_loop: &RunnerEventLoop, window: WindowId, action: &str) {
            self.runner.key_binding(event_loop, window, action);
        }

        fn about_to_wait(&mut self, event_loop: &RunnerEventLoop) {
            self.runner.about_to_wait(event_loop);

            if self.rendered.get() {
                if self.fixture == PopupFixture::ScrollingDropdown {
                    if self.runner.popups.is_empty() {
                        // The dropdown is the first row of a padding-free
                        // panel. The wheel must have advanced that panel.
                        assert!(dropdown_scroll::control_bounds(&self.runner).y0 < 0.0);
                        self.dismissed.set(true);
                        event_loop.exit();
                    }
                } else if self.runner.app.dropdown.is_none() {
                    event_loop.exit();
                } else if self.external.is_none() {
                    // Focus a separate top-level window after the dropdown has
                    // painted. Ignoring all blur would pass the opening check
                    // but leave the dropdown stuck open when leaving its owner.
                    let external = helper_window(
                        event_loop,
                        PhysicalSize::new(80, 60),
                        None,
                        SurfaceRequirements::default(),
                    );
                    external.set_visible(true);
                    external.focus_window();
                    self.external = Some(external);
                    self.deadline = Instant::now() + DISMISSAL_TIMEOUT;
                } else if self.runner.popups.is_empty() {
                    self.dismissed.set(true);
                    event_loop.exit();
                }

                if Instant::now() > self.deadline {
                    event_loop.exit();
                }

                return;
            }

            self.rendered.set(self.runner.popups.iter().any(|popup| {
                popup.window_state.frame_clock.last_presented_at().is_some()
                    && native_visible(popup.window_state.window.native())
            }));

            if self.rendered.get() && self.fixture == PopupFixture::ScrollingDropdown {
                dropdown_scroll::scroll_list_then_owner(&mut self.runner, event_loop);
                self.deadline = Instant::now() + DISMISSAL_TIMEOUT;
                return;
            }

            if self.rendered.get() {
                use windows_sys::Win32::UI::WindowsAndMessaging::{
                    GWL_STYLE, GetWindowLongPtrW, WS_CAPTION,
                };

                let popup = self
                    .runner
                    .popups
                    .iter_mut()
                    .next()
                    .expect("the fixture just observed its painted popup");
                let hwnd = window_hwnd(popup.window_state.window.native()).unwrap();
                // SAFETY: This popup owns its live HWND on the test thread.
                assert_eq!(
                    unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32 & WS_CAPTION,
                    0,
                    "showing the popup restored a native caption"
                );

                if self.fixture == PopupFixture::MenuTints {
                    popup_acrylic::assert_menu_tints(&mut self.runner, &mut self.appearance);
                } else if !popup.window_state.presenter.is_gpu() {
                    if popup.has_material && self.fixture == PopupFixture::Menu {
                        let owner = self
                            .runner
                            .windows
                            .get_mut(&WindowKey::new(1))
                            .expect("the menu fixture keeps its owner open behind the popup");
                        popup_acrylic::assert_blurs_owner(owner, &popup.window_state.window);
                    }
                    assert_activation_preserves_popup_pixels(&mut popup.window_state);
                }
            }

            if (self.rendered.get() && self.runner.app.dropdown.is_none())
                || Instant::now() > self.deadline
            {
                event_loop.exit();
            }
        }
    }

    // The loop owns the handler. Keep the completion result outside it so an
    // early exit still fails the native popup regression.
    let rendered = Rc::new(Cell::new(false));
    let dismissed = Rc::new(Cell::new(false));
    // Dropped after the loop, or while unwinding from a failed assertion or
    // startup error, which stops and joins the watchdog either way.
    let mut _watchdog = None;

    backend::run_on_test_thread(|startup| {
        let wake = startup.wake;
        _watchdog = Some(Watchdog::start(wake.clone(), WATCHDOG_INTERVAL));

        let context = RenderContext::new(startup.display, hardware_acceleration, wake.clone());
        let popup_commands = PopupCommandQueue::new();
        let appearance = LiveAppearance::new(Appearance::Dark);
        let runner = Runner::new(
            context,
            MenuApp {
                scroll_panel: (fixture == PopupFixture::ScrollingDropdown)
                    .then(|| dropdown_scroll::panel(&popup_commands.producer())),
                dropdown: (fixture == PopupFixture::Dropdown).then(|| {
                    widgets::Dropdown::new_with_style(
                        DropdownHandle::new(["One", "Two"], Some(0)),
                        "",
                        Appearance::Dark.dropdown_style(),
                        &popup_commands.producer(),
                    )
                }),
                ..MenuApp::default()
            },
            FrameWakeScheduler::new(wake.clone()),
            text_input::test_context_menu_labels(),
            appearance.reader(),
            popup_commands,
            NativeApplication::new(wake.clone())?,
            PreferencesMonitor::new(wake),
        )?;

        Ok(Harness {
            external: None,
            dismissed: dismissed.clone(),
            runner,
            appearance,
            deadline: Instant::now() + SETUP_TIMEOUT,
            rendered: rendered.clone(),
            hardware_acceleration,
            fixture,
        })
    })
    .unwrap();

    assert!(
        rendered.get(),
        "visible popup never received its first frame"
    );

    assert!(
        fixture != PopupFixture::Dropdown || dismissed.get(),
        "dropdown stayed open after external focus"
    );
    assert!(
        fixture != PopupFixture::ScrollingDropdown || dismissed.get(),
        "dropdown stayed open after scrolling its owner"
    );
}

/// Wakes an event loop every `interval` until dropped, so a loop
/// waiting for events still checks its deadline. Dropping it stops and joins
/// its thread, also while a failed test unwinds.
struct Watchdog {
    finished: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Watchdog {
    #[track_caller]
    fn start(wake: WakeHandle, interval: Duration) -> Self {
        let finished = Arc::new(AtomicBool::new(false));
        let watching = finished.clone();
        let thread = thread::spawn(move || {
            while !watching.load(Ordering::Acquire) {
                thread::sleep(interval);
                wake.wake();
            }
        });

        Self {
            finished,
            thread: Some(thread),
        }
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        self.finished.store(true, Ordering::Release);

        // A panic in the thread (the wake failing) fails the test. While the
        // test already unwinds, its own failure is reported instead: a
        // second panic during unwinding would abort the test process.
        if let Some(thread) = self.thread.take()
            && let Err(panic) = thread.join()
            && !thread::panicking()
        {
            panic::resume_unwind(panic);
        }
    }
}

#[track_caller]
fn assert_activation_preserves_popup_pixels(popup: &mut WindowState) {
    use std::{mem, ptr};
    use windows_sys::Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmFlush, DwmGetWindowAttribute},
            Gdi::{ClientToScreen, GetDC, GetPixel, ReleaseDC},
        },
        UI::WindowsAndMessaging::{
            GW_HWNDPREV, GWL_EXSTYLE, GetWindow, GetWindowLongW, GetWindowRect, IsWindowVisible,
            SendMessageW, WM_NCACTIVATE, WM_NCPAINT, WS_EX_TRANSPARENT,
        },
    };

    /// The first window above `popup` in z-order that shows at `point`.
    ///
    /// The windows above are walked rather than asking `WindowFromPoint`,
    /// which skips disabled windows even though they still draw over the
    /// popup. Hidden and cloaked windows (on another virtual desktop, for
    /// example) show nothing. Click-through overlays (WS_EX_TRANSPARENT),
    /// which `WindowFromPoint` skips too, are trusted not to draw over the
    /// strip: such system overlays often span the whole screen while drawing
    /// little, and counting them would fail the test on those desktops.
    ///
    /// # Safety
    ///
    /// `popup` is a live window of this thread.
    unsafe fn covering_window(popup: HWND, point: POINT) -> Option<HWND> {
        // SAFETY: Walking the z-order only queries window handles, which
        // may be stale by the time they are queried; every query below
        // fails harmlessly for a window that is gone.
        let mut above = unsafe { GetWindow(popup, GW_HWNDPREV) };

        while !above.is_null() {
            // SAFETY: Queries a top-level window into local storage, as above.
            let shows = unsafe {
                let mut cloaked = 0u32;
                let cloaked_read = DwmGetWindowAttribute(
                    above,
                    DWMWA_CLOAKED as u32,
                    (&mut cloaked as *mut u32).cast(),
                    mem::size_of::<u32>() as u32,
                );

                IsWindowVisible(above) != 0
                    && (cloaked_read < 0 || cloaked == 0)
                    && GetWindowLongW(above, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT == 0
            };

            if shows {
                // SAFETY: An all-zero RECT is valid output storage.
                let mut bounds: RECT = unsafe { mem::zeroed() };

                // The visible frame, without the invisible resize borders
                // windows have since Windows 10; the window rectangle if DWM
                // cannot tell.
                // SAFETY: Queries a top-level window into local storage.
                let framed = unsafe {
                    DwmGetWindowAttribute(
                        above,
                        DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                        (&mut bounds as *mut RECT).cast(),
                        mem::size_of::<RECT>() as u32,
                    ) >= 0
                        || GetWindowRect(above, &mut bounds) != 0
                };

                if framed
                    && (bounds.left..bounds.right).contains(&point.x)
                    && (bounds.top..bounds.bottom).contains(&point.y)
                {
                    return Some(above);
                }
            }

            // SAFETY: As above.
            above = unsafe { GetWindow(above, GW_HWNDPREV) };
        }

        None
    }

    /// Rows sampled below the popup's top edge, in physical pixels. Windows
    /// 11 draws a one-pixel border over the edge of rounded popups, and it
    /// still changes color for a moment after the popup appears, without any
    /// message from us; the content below it is what the native frame must
    /// not overwrite.
    const EDGE_INSET: u32 = 2;
    /// How many rows to sample, enough to cover a native caption's height.
    const SAMPLED_ROWS: u32 = 32;

    let hwnd = window_hwnd(popup.window.native()).unwrap();
    let size = popup.window.surface_size();
    let column = size.width / 2;
    // Acrylic can change while DWM updates the pixels behind it, even when
    // the popup never redraws. Paint the sampled column opaque so only a
    // native frame painting over our pixels can change the comparison.
    popup
        .presenter
        .render_frame(|canvas, _age| {
            let mut paint = Paint::default();
            paint.set_color(Color::GREEN);
            canvas.draw_rect(
                Rect::from_xywh(column as f32, 0.0, 1.0, size.height as f32),
                &paint,
            );
            Ok(())
        })
        .unwrap();

    // Read what the desktop shows, not the window's own DC. With transparency
    // effects on, popups have acrylic behind them, so a software popup is a
    // layered window drawn with UpdateLayeredWindow; its window DC has no
    // readable content and GetPixel returns CLR_INVALID for every pixel.
    // The screen shows the composed popup either way. DwmFlush waits for the
    // compositor to apply the message just sent, so a native frame painted
    // over the content would show up in the next sample.
    // SAFETY: `hwnd` is the live popup of this thread, `origin` is local
    // output storage, and the screen DC is released before the closure
    // returns; GetPixel only reads from it.
    let sample = || unsafe {
        let mut origin = POINT { x: 0, y: 0 };
        assert_ne!(ClientToScreen(hwnd, &mut origin), 0);
        // Without the flush, an unchanged sample may only mean the message's
        // effect was not composed yet.
        let flushed = DwmFlush();
        assert!(flushed >= 0, "DwmFlush failed: {flushed:#x}");

        let rows = EDGE_INSET..size.height.min(EDGE_INSET + SAMPLED_ROWS);
        let column = origin.x + column as i32;

        // The screen shows whatever is on top. Another window over the
        // sampled strip (an always-on-top one, for example) would make every
        // sample equal and let a broken frame underneath pass, so the strip
        // must belong to the popup.
        for y in [rows.start, rows.end - 1] {
            let point = POINT {
                x: column,
                y: origin.y + y as i32,
            };
            let covering = covering_window(hwnd, point);
            assert!(
                covering.is_none(),
                "window {covering:?} covers the popup's sampled pixels"
            );
        }

        let screen = GetDC(ptr::null_mut());
        assert!(!screen.is_null());
        let pixels = rows
            .map(|y| GetPixel(screen, column, origin.y + y as i32))
            .collect::<Vec<_>>();
        ReleaseDC(ptr::null_mut(), screen);

        assert!(
            pixels.iter().all(|&pixel| pixel != u32::MAX),
            "GetPixel could not read the screen at the popup"
        );

        pixels
    };

    // Inspect the displayed result, not Skia's source bitmap: the latter
    // remains correct even when DefWindowProc overwrites the displayed menu.
    // Do not render another app frame between samples, since that would hide
    // the transient native caption this regression is intended to catch.
    let deadline = Instant::now() + Duration::from_secs(1);
    let before = loop {
        let pixels = sample();
        if pixels.iter().all(|pixel| {
            let [red, green, blue, _] = pixel.to_le_bytes();
            green > red && green > blue
        }) {
            break pixels;
        }
        assert!(
            Instant::now() < deadline,
            "the opaque test column never appeared"
        );
    };
    unsafe {
        SendMessageW(hwnd, WM_NCPAINT, 1, 0);
    }

    assert_eq!(
        before,
        sample(),
        "native frame repaint overwrote popup content"
    );

    let deactivate = unsafe { SendMessageW(hwnd, WM_NCACTIVATE, 0, 0) };

    assert_ne!(
        deactivate, 0,
        "borderless window must still allow deactivation"
    );

    assert_eq!(before, sample(), "deactivation overwrote popup content");
    unsafe {
        SendMessageW(hwnd, WM_NCACTIVATE, 1, 0);
    }

    assert_eq!(before, sample(), "activation overwrote popup content");
}

#[derive(Default)]
struct MenuApp {
    dropdown: Option<widgets::Dropdown>,
    scroll_panel: Option<widgets::ScrollViewport<()>>,
    animate: Arc<AtomicBool>,
    /// Exercise the main timer's borderless, alpha-capable surface in drag tests.
    timer_surface: bool,
    frames: Arc<AtomicUsize>,
    // The drag fixture starts its native gesture only once the real presenter
    // admits the first frame. Other tests need no cross-thread notification.
    first_frame: Option<mpsc::Sender<isize>>,
}
impl Application for MenuApp {
    type Command = ();
    type Content<'a> = &'a mut Self;

    fn content(&self, _key: WindowKey) -> Option<&dyn crate::WindowPresentation> {
        Some(self)
    }

    fn content_mut(&mut self, _key: WindowKey) -> Option<Self::Content<'_>> {
        Some(self)
    }

    fn apply_window_update(&mut self, update: Update<()>) -> bool {
        update.needs_redraw
    }

    fn hardware_acceleration(&self) -> bool {
        false
    }

    fn windows(&self) -> Vec<WindowDefinition> {
        vec![
            WindowDefinition::new(WindowKey::new(1), "Popup regression test")
                .surface_size(PhysicalSize::new(100, 80))
                .decorations(!self.timer_surface)
                .transparent(self.timer_surface),
        ]
    }

    fn take_global_redraw_request(&mut self) -> bool {
        false
    }

    fn on_window_opened(&mut self, _key: WindowKey, _modal_host: NativeModalHost) -> GuiResult<()> {
        Ok(())
    }

    fn on_window_close_requested(&mut self, _key: WindowKey) -> bool {
        false
    }

    fn on_window_closed(&mut self, _key: WindowKey) {}

    fn on_system_theme_changed(&mut self, _theme: Option<WindowTheme>) {}
}

impl crate::WindowPresentation for MenuApp {
    fn frame_request(&self) -> FrameRequest {
        FrameRequest::new(self.animate.load(Ordering::Relaxed), None)
    }

    fn render(
        &mut self,
        canvas: &crate::graphics::Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        state: widgets::RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        self.frames.fetch_add(1, Ordering::Relaxed);
        canvas.clear(Color::WHITE);
        if let Some(panel) = &mut self.scroll_panel {
            widgets::Widget::render(panel, canvas, fonts, width, height, state)?;
        }
        Ok(None)
    }

    fn ime_allowed(&self) -> bool {
        false
    }

    fn ime_cursor_area(&self) -> Option<crate::ImeCursorArea> {
        None
    }
}

impl crate::WindowContent for MenuApp {
    type Command = ();

    fn handle_event(&mut self, event: widgets::Event<'_>) -> Update<()> {
        if let Some(panel) = &mut self.scroll_panel {
            return widgets::Widget::handle_event(panel, event);
        }
        if let widgets::Event::Frame { window, .. } = &event
            && let Some(first) = self.first_frame.take()
        {
            // Win32's event identity is its HWND. Send only this live fixture's
            // token to the worker, which finishes before its event loop exits.
            first.send(window.id().into_raw() as isize).unwrap();
        }
        // The runner reports the owner window's activation as WindowFocused.
        // Forward it the way containers do (see `child_dispatch`): unchanged,
        // without ending the child's logical focus, which window activation
        // does not end.
        let widgets::Event::WindowFocused(focused) = event else {
            return Update::none();
        };

        let changed = self.dropdown.as_mut().is_some_and(|dropdown| {
            <widgets::Dropdown as widgets::Widget<()>>::handle_event(
                dropdown,
                widgets::Event::WindowFocused(focused),
            )
            .needs_redraw
        });
        Update::redraw_if(changed)
    }

    fn handle_accessibility_action(
        &mut self,
        _path: &[usize],
        _request: &accesskit::ActionRequest,
    ) -> Update<()> {
        Update::none()
    }
}

// A native Window is required by MouseInput (for popup ownership), but no OS
// cursor movement or visible UI is needed. Keep this separate from other
// desktop tests because the winit backend permits only one event loop per
// process.
#[test]
#[ignore = "requires a Windows desktop; run this test separately"]
fn replaced_widgets_accept_stationary_clicks() {
    use crate::widgets::{
        Button, ButtonData, Column, Event, Insets, Padding, RenderState, ScrollViewport, Slot,
        SlotHandle, Widget,
    };

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Action(u8);
    impl ButtonData for Action {
        fn label(&self) -> &str {
            "Test"
        }
    }
    struct Harness {
        complete: Rc<Cell<bool>>,
    }
    impl EventHandler for Harness {
        fn resumed(&mut self, _: &RunnerEventLoop) {}

        fn surfaces_lost(&mut self) {}

        fn about_to_wait(&mut self, _: &RunnerEventLoop) {}

        fn wake(&mut self, _: &RunnerEventLoop) {}

        fn key_binding(&mut self, _: &RunnerEventLoop, _: WindowId, _: &str) {}

        fn surfaces_ready(&mut self, event_loop: &RunnerEventLoop) {
            let window = WindowHandle::new(helper_window(
                event_loop,
                PhysicalSize::new(300, 120),
                None,
                SurfaceRequirements::default(),
            ));
            let fonts = FontContext::new(FontMgr::new());
            let mut surface = surfaces::raster_n32_premul((300, 120)).unwrap();
            let pointer = Some(Point::new(80.0, 25.0));

            let frame = RenderState {
                selection_active: true,
                caret_visible: false,
                pointer_position: pointer,
            };

            let click = |root: &mut dyn Widget<Action>| {
                assert!(
                    root.handle_event(Event::MouseInput {
                        click_settings: ClickSettings::SINGLE,
                        state: ElementState::Pressed,
                        button: MouseButton::Left,
                        position: pointer,
                        window: &window,
                    })
                    .message
                    .is_none()
                );

                root.handle_event(Event::MouseInput {
                    click_settings: ClickSettings::SINGLE,
                    state: ElementState::Released,
                    button: MouseButton::Left,
                    position: pointer,
                    window: &window,
                })
                .message
            };

            let slot = SlotHandle::new(Button::with_style(
                Action(0),
                Appearance::Dark.button_style(),
            ));
            let mut root = Column::new().push(Slot::new(slot.clone()));

            for action in 0..4 {
                slot.set_child(Button::with_style(
                    Action(action),
                    Appearance::Dark.button_style(),
                ));
                root.render(surface.canvas(), &fonts, 300.0, 120.0, frame)
                    .unwrap();
                assert_eq!(root.cursor_icon(), CursorIcon::Pointer);

                assert_eq!(
                    click(&mut root),
                    Some(Action(action)),
                    "replacement lost the stationary pointer"
                );
            }

            // Even without a render/motion between layout and input, buttons
            // must use the position carried by the click, not a cached origin.
            let mut fresh = Button::with_style(Action(9), Appearance::Dark.button_style());
            fresh
                .layout(&fonts, Rect::from_xywh(20.0, 10.0, 150.0, 40.0))
                .unwrap();
            assert_eq!(click(&mut fresh), Some(Action(9)));

            // A new scroll container must also recover its routing state. Its
            // child extends below the viewport; clipped content must not click.
            let mut style = Appearance::Dark.dialog_scroll_style();
            style.content_padding = Insets::default();
            style.viewport_padding = 0.0;
            let mut tall = Appearance::Dark.button_style();
            tall.min_height = 200.0;
            let mut scroll = ScrollViewport::new(style, Button::with_style(Action(5), tall));
            scroll
                .render(surface.canvas(), &fonts, 300.0, 60.0, frame)
                .unwrap();
            assert_eq!(click(&mut scroll), Some(Action(5)));
            scroll
                .render(surface.canvas(), &fonts, 300.0, 10.0, frame)
                .unwrap();
            assert_eq!(scroll.cursor_icon(), CursorIcon::Default);
            assert_eq!(click(&mut scroll), None);

            // Relayout can move the same button away from a stationary cursor.
            slot.set_child(Padding::new(
                Insets {
                    top: 70.0,
                    ..Insets::default()
                },
                Button::with_style(Action(6), Appearance::Dark.button_style()),
            ));
            root.render(surface.canvas(), &fonts, 300.0, 120.0, frame)
                .unwrap();
            assert_eq!(root.cursor_icon(), CursorIcon::Default);
            assert_eq!(click(&mut root), None);
            self.complete.set(true);
            event_loop.exit();
        }

        fn window_event(&mut self, _: &RunnerEventLoop, _: WindowId, _: GuiWindowEvent) {}
    }

    // The loop owns the handler and creates windows in surfaces_ready. Keep
    // completion outside the handler so returning before the assertions
    // execute cannot make this native regression test pass accidentally.
    let complete = Rc::new(Cell::new(false));

    backend::run_on_test_thread(|_| {
        Ok(Harness {
            complete: complete.clone(),
        })
    })
    .unwrap();
    assert!(complete.get());
}

// Use real native messages and compositor wakes: manually calling the frame
// scheduler would hide a missing rearm when the backend returns to its idle
// wait.
#[test]
#[ignore = "requires a Windows desktop; run this test separately"]
fn software_animation_advances_without_input() {
    assert_idle_runtime(false, false);
}

#[test]
#[ignore = "requires a Windows desktop and D3D12; run this test separately"]
fn gpu_animation_advances_without_input() {
    assert_idle_runtime(true, false);
}

#[test]
#[ignore = "requires a Windows desktop; run this test separately"]
fn submenu_keeps_its_native_window_while_hovering() {
    assert_idle_runtime(false, true);
}

fn assert_idle_runtime(gpu: bool, submenu: bool) {
    use crate::widgets::{
        ContextMenuTrigger, PopupMenuEntry, PopupMenuHandle, overlays::source::PopupSourceId,
    };

    struct Harness {
        runner: Runner<MenuApp>,
        finished: Arc<AtomicBool>,
        submenu: bool,
        child: Rc<Cell<Option<WindowId>>>,
        movements: Rc<Cell<usize>>,
    }
    impl EventHandler for Harness {
        fn resumed(&mut self, el: &RunnerEventLoop) {
            self.runner.resumed(el);
        }

        fn surfaces_lost(&mut self) {
            self.runner.surfaces_lost();
        }

        fn key_binding(&mut self, el: &RunnerEventLoop, window: WindowId, action: &str) {
            self.runner.key_binding(el, window, action);
        }

        fn surfaces_ready(&mut self, el: &RunnerEventLoop) {
            self.runner.surfaces_ready(el);

            if self.submenu {
                let owner = &self
                    .runner
                    .windows
                    .get(&WindowKey::new(1))
                    .expect("the desktop fixture opens its owner before interacting")
                    .window;
                assert!(
                    PopupMenuHandle::new([
                        PopupMenuEntry::submenu(
                            "Submenu",
                            vec![PopupMenuEntry::action(1, "Action")]
                        ),
                        PopupMenuEntry::submenu(
                            "Other submenu",
                            vec![PopupMenuEntry::action(2, "Other action")]
                        )
                    ])
                    .open_context_menu(
                        owner,
                        PopupSourceId::new(),
                        ContextMenuTrigger::Pointer(Point::new(5.0, 5.0)),
                        180.0,
                        &self.runner.popup_commands.producer(),
                    )
                );
                self.runner.sync_popup(el).unwrap();
            }
        }

        fn window_event(&mut self, el: &RunnerEventLoop, id: WindowId, event: GuiWindowEvent) {
            self.runner.window_event(el, id, event);
        }

        fn wake(&mut self, el: &RunnerEventLoop) {
            self.runner.wake(el);

            if self.finished.load(Ordering::Acquire) {
                el.exit();
                return;
            }

            if self.submenu && !self.runner.popups.is_empty() {
                if let Some(child) = self.runner.popups.entries().get(1) {
                    if let Some(previous) = self.child.get() {
                        assert_eq!(
                            previous,
                            child.id(),
                            "pointer movement replaced the submenu"
                        );
                    }

                    self.child.set(Some(child.id()));
                }

                let hwnd =
                    window_hwnd(self.runner.popups.entries()[0].window_state.window.native())
                        .unwrap();
                self.movements.set(self.movements.get() + 1);
                // Move inside the same submenu row, without touching the real cursor.
                let x = 20 + (self.movements.get() % 8) as isize;
                // Switch once while the first child owns native focus. Closing
                // it returns focus to the parent, potentially after the second
                // child's open request has already been recorded.
                let y = if self.movements.get() == 1 { 20 } else { 52 };

                if self.movements.get() == 2 {
                    self.child.set(None);
                }

                if self.movements.get() == 6 {
                    // The compositor can dismiss a child without dismissing
                    // its owner (including Wayland popup_done). The same row
                    // must then be able to open a fresh child again.
                    let child = self.runner.popups.entries()[1].id();
                    self.runner
                        .handle_popup_event(el, child, GuiWindowEvent::CloseRequested)
                        .unwrap();
                    self.child.set(None);
                }

                unsafe {
                    WindowsAndMessaging::SendMessageW(hwnd, WM_MOUSEMOVE, 0, x | (y << 16));
                }
            }
        }

        fn about_to_wait(&mut self, el: &RunnerEventLoop) {
            self.runner.about_to_wait(el);
        }
    }

    let finished = Arc::new(AtomicBool::new(false));
    let frames = Arc::new(AtomicUsize::new(0));
    let child = Rc::new(Cell::new(None));
    let movements = Rc::new(Cell::new(0));
    let mut worker = None;

    backend::run_on_test_thread(|startup| {
        let wake = startup.wake;
        let worker_wake = wake.clone();
        let worker_finished = finished.clone();
        worker = Some(thread::spawn(move || {
            for _ in 0..12 {
                thread::sleep(Duration::from_millis(50));

                // Only the menu test synthesizes input. Animation gets one wake
                // at the very end, solely to stop the test if frame scheduling
                // stalls.
                if submenu {
                    worker_wake.wake();
                }
            }

            worker_finished.store(true, Ordering::Release);
            worker_wake.wake();
        }));

        let runner = Runner::new(
            RenderContext::new(startup.display, gpu, wake.clone()),
            MenuApp {
                animate: Arc::new(AtomicBool::new(!submenu)),
                frames: frames.clone(),
                ..MenuApp::default()
            },
            FrameWakeScheduler::new(wake.clone()),
            text_input::test_context_menu_labels(),
            LiveAppearance::new(Appearance::Dark).reader(),
            PopupCommandQueue::new(),
            NativeApplication::new(wake.clone())?,
            PreferencesMonitor::new(wake),
        )?;

        Ok(Harness {
            runner,
            finished: finished.clone(),
            submenu,
            child: child.clone(),
            movements: movements.clone(),
        })
    })
    .unwrap();
    worker
        .expect("the event loop started the worker")
        .join()
        .unwrap();

    if submenu {
        assert!(child.get().is_some() && movements.get() >= 10);
    } else {
        let frames = frames.load(Ordering::Relaxed);
        assert!(
            frames >= 10,
            "animation stalled at {frames} frames without input"
        );
    }
}
