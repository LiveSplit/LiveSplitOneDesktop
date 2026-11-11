//! Existing Windows desktop harnesses for application and presentation behavior.
//!
//! Each ignored test keeps its own event loop/process requirement. These harnesses
//! inspect UI-thread runner state directly and exercise native interaction sequences.
//! The opt-in popup_focus_flow module additionally composes real runner opening,
//! controlled input and native focus observations in its own isolated process.

pub(crate) mod popup_focus_flow;

use crate::{
    ClickSettings, FrameRequest, PopupCommandQueue, Window,
    application::{frame_clock::SOFTWARE_FRAME_INTERVAL, *},
    graphics::{Color, Point, Rect, surfaces, text::FontMgr},
    input::{CursorIcon, ElementState, MouseButton},
    platform::{
        application::Session as NativeApplication,
        backend::EventLoop as RunnerEventLoop,
        preferences::Monitor as PreferencesMonitor,
        scroll,
        window::{apply_platform_window_attributes, center_owned_window, native_owner_window},
        windowing::{EventHandler, NativeWindowOps, WindowEvent as GuiWindowEvent},
        windows::present::window_hwnd,
        winit::{
            definition::with_surface_requirements, event_loop::wake_handle,
            handler as winit_handler,
        },
    },
    text_input,
    theme::{Appearance, LiveAppearance},
    widgets::{self, DropdownHandle, Update},
};
use dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize};
use std::{
    cell::Cell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{self, WM_MOUSEMOVE};
// The harnesses drive winit directly; the alias keeps its windows apart from
// the handle content receives.
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::{Window as WinitWindow, WindowAttributes, WindowId as NativeWindowId},
};

// Called by the hardware lifecycle test, inside its existing event loop. Winit
// allows only one event loop per process, so a separate native #[test] could
// fail depending on test ordering rather than on presentation behavior.
#[track_caller]
pub(crate) fn assert_frame_pacing(
    context: &RenderContext,
    event_loop: &dyn ActiveEventLoop,
    gpu: bool,
) {
    let window = NativeWindow::new(
        event_loop
            .create_window(with_surface_requirements(
                WindowAttributes::default()
                    .with_visible(false)
                    .with_surface_size(PhysicalSize::new(64, 48)),
                context.surface_requirements(),
            ))
            .unwrap()
            .into(),
    );
    let preferences = PreferencesMonitor::new(wake_handle(event_loop.create_proxy()));
    let mut state = WindowState::for_popup(
        context,
        window,
        false,
        &preferences,
        &scroll::Input::new(),
        wake_handle(event_loop.create_proxy()),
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

        // A permit remains available until actually drawn, including if winit
        // coalesces several readiness/input events before RedrawRequested.
        assert!(state.begin_redraw().unwrap());
        state
            .render(|canvas, _, _, _| {
                canvas.clear(Color::RED);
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

// Run separately from the presentation lifecycle test: winit permits one event
// loop per process. This exercises the real popup runner and native WM_PAINT,
// rather than manually calling render() as the bitmap lifecycle test does.
#[test]
#[ignore = "requires a Windows desktop; run this test separately"]
fn software_popup_shows_immediately_and_renders_on_redraw() {
    assert_popup_shows_immediately_and_renders_on_redraw(false, false);
}

#[test]
#[ignore = "requires a Windows desktop and D3D12; run this test separately"]
fn gpu_popup_shows_immediately_and_renders_on_redraw() {
    assert_popup_shows_immediately_and_renders_on_redraw(true, false);
}

#[test]
#[ignore = "requires a Windows desktop; run this test separately"]
fn dropdown_survives_internal_focus_transfer_and_closes_on_external_focus() {
    assert_popup_shows_immediately_and_renders_on_redraw(false, true);
}

fn assert_popup_shows_immediately_and_renders_on_redraw(
    hardware_acceleration: bool,
    dropdown: bool,
) {
    use crate::{
        popup_runtime::PopupSourceId,
        widgets::{PopupMenuEntry, PopupMenuHandle, open_popup_menu},
    };

    use winit::platform::windows::EventLoopBuilderExtWindows;

    struct Harness {
        runner: Runner<MenuApp>,
        started: Instant,
        rendered: Rc<Cell<bool>>,
        hardware_acceleration: bool,
        external: Option<Box<dyn WinitWindow>>,
        dismissed: Rc<Cell<bool>>,
    }
    impl ApplicationHandler for Harness {
        fn resumed(&mut self, event_loop: &dyn ActiveEventLoop) {
            self.runner.resumed(RunnerEventLoop::from_winit(event_loop));
        }

        fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
            self.runner
                .surfaces_ready(RunnerEventLoop::from_winit(event_loop));
            let owner = &self
                .runner
                .windows
                .get(&WindowKey::new(1))
                .expect("the desktop fixture opens its owner before interacting")
                .window;
            // Use a nonzero desktop origin: passing screen coordinates to an
            // owner-relative API otherwise appears correct when the owner is at (0, 0).
            owner
                .native()
                .set_outer_position(PhysicalPosition::new(120, 100));
            // Dialog centering uses the same owned-window API as popup creation.
            // Verify the native result, not just the coordinates we pass to winit.
            let dialog = event_loop
                .create_window(apply_platform_window_attributes(
                    WindowAttributes::default()
                        .with_visible(false)
                        .with_surface_size(PhysicalSize::new(60, 40)),
                    native_owner_window(owner.native()),
                    false,
                ))
                .unwrap();
            let dialog = NativeWindow::new(dialog.into());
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
            let is_dropdown = self.runner.app.dropdown.is_some();
            let offset = LogicalPosition::new(5.0, if is_dropdown { 35.0 } else { 5.0 })
                .to_physical::<i32>(owner.scale_factor());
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
                assert!(open_popup_menu(
                    owner,
                    PopupSourceId::new(),
                    PopupMenuHandle::new([PopupMenuEntry::action(1, "Test action")]),
                    Point::new(5.0, 5.0),
                    180.0,
                    &self.runner.popup_commands.producer(),
                ));
            }

            self.runner
                .sync_popup(RunnerEventLoop::from_winit(event_loop))
                .unwrap();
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

            assert_eq!(
                popup.window_state.window.native().winit().is_visible(),
                Some(true)
            );

            assert!(
                popup.window_state.frame_clock.last_presented_at().is_none(),
                "opening a popup must not draw a hidden frame"
            );

            assert!(popup.window_state.redraw_pending.get());
        }

        fn window_event(
            &mut self,
            event_loop: &dyn ActiveEventLoop,
            id: NativeWindowId,
            event: WindowEvent,
        ) {
            winit_handler::window_event(&mut self.runner, event_loop, id, event);
        }

        fn proxy_wake_up(&mut self, event_loop: &dyn ActiveEventLoop) {
            self.runner.wake(RunnerEventLoop::from_winit(event_loop));
        }

        fn about_to_wait(&mut self, event_loop: &dyn ActiveEventLoop) {
            self.runner
                .about_to_wait(RunnerEventLoop::from_winit(event_loop));

            if self.rendered.get() {
                if self.runner.app.dropdown.is_none() {
                    event_loop.exit();
                } else if self.external.is_none() {
                    // Focus a separate top-level window after the dropdown has
                    // painted. Ignoring all blur would pass the opening check
                    // but leave the dropdown stuck open when leaving its owner.
                    let external = event_loop
                        .create_window(
                            WindowAttributes::default()
                                .with_surface_size(PhysicalSize::new(80, 60)),
                        )
                        .unwrap();
                    external.focus_window();
                    self.external = Some(external);
                } else if self.runner.popups.is_empty() {
                    self.dismissed.set(true);
                    event_loop.exit();
                }

                if self.started.elapsed() > Duration::from_secs(1) {
                    event_loop.exit();
                }

                return;
            }

            self.rendered.set(self.runner.popups.iter().any(|popup| {
                popup.window_state.frame_clock.last_presented_at().is_some()
                    && popup.window_state.window.native().winit().is_visible() == Some(true)
            }));

            if self.rendered.get() {
                use windows_sys::Win32::UI::WindowsAndMessaging::{
                    GWL_STYLE, GetWindowLongPtrW, WS_CAPTION,
                };

                let hwnd =
                    window_hwnd(self.runner.popups.entries()[0].window_state.window.native())
                        .unwrap();

                assert_eq!(
                    unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32 & WS_CAPTION,
                    0,
                    "showing the popup restored a native caption"
                );

                if !self.runner.popups.entries()[0]
                    .window_state
                    .presenter
                    .is_gpu()
                {
                    assert_activation_preserves_popup_pixels(
                        self.runner.popups.entries()[0]
                            .window_state
                            .window
                            .native()
                            .winit()
                            .as_ref(),
                    );
                }
            }

            if (self.rendered.get() && self.runner.app.dropdown.is_none())
                || self.started.elapsed() > Duration::from_secs(1)
            {
                event_loop.exit();
            }
        }
    }

    let event_loop = EventLoop::builder().with_any_thread(true).build().unwrap();
    let proxy = event_loop.create_proxy();
    let watchdog = thread::spawn(move || {
        thread::sleep(Duration::from_millis(1100));
        proxy.wake_up();
    });

    let context = RenderContext::new(
        event_loop.owned_display_handle(),
        hardware_acceleration,
        wake_handle(event_loop.create_proxy()),
    );

    let popup_commands = PopupCommandQueue::new();
    let runner = Runner::new(
        context,
        MenuApp {
            dropdown: dropdown.then(|| {
                widgets::Dropdown::new_with_style(
                    DropdownHandle::new(["One", "Two"], Some(0)),
                    "",
                    Appearance::Dark.dropdown_style(),
                    &popup_commands.producer(),
                )
            }),
            ..MenuApp::default()
        },
        FrameWakeScheduler::new(wake_handle(event_loop.create_proxy())),
        text_input::test_context_menu_labels(),
        LiveAppearance::new(Appearance::Dark).reader(),
        popup_commands,
        NativeApplication::new(wake_handle(event_loop.create_proxy())).unwrap(),
        PreferencesMonitor::new(wake_handle(event_loop.create_proxy())),
    )
    .unwrap();
    // run_app owns the handler in winit 0.31. Keep the completion result
    // outside it so an early exit still fails the native popup regression.
    let rendered = Rc::new(Cell::new(false));
    let dismissed = Rc::new(Cell::new(false));

    let harness = Harness {
        external: None,
        dismissed: dismissed.clone(),
        runner,
        started: Instant::now(),
        rendered: rendered.clone(),
        hardware_acceleration,
    };

    event_loop.run_app(harness).unwrap();
    watchdog.join().unwrap();

    assert!(
        rendered.get(),
        "visible popup never received its first frame"
    );

    assert!(
        !dropdown || dismissed.get(),
        "dropdown stayed open after external focus"
    );
}

fn assert_activation_preserves_popup_pixels(window: &dyn WinitWindow) {
    use windows_sys::Win32::{
        Graphics::Gdi::{GetDC, GetPixel, ReleaseDC},
        UI::WindowsAndMessaging::{SendMessageW, WM_NCACTIVATE, WM_NCPAINT},
    };

    let hwnd = window_hwnd(window).unwrap();
    let size = window.surface_size();

    let sample = || unsafe {
        let dc = GetDC(hwnd);
        assert!(!dc.is_null());
        let pixels = (0..size.height.min(32))
            .map(|y| GetPixel(dc, (size.width / 2) as i32, y as i32))
            .collect::<Vec<_>>();
        ReleaseDC(hwnd, dc);

        assert!(
            pixels.iter().all(|&pixel| pixel != u32::MAX),
            "GetPixel could not read popup content"
        );

        pixels
    };

    // Inspect the real GDI destination, not Skia's source bitmap: the latter
    // remains correct even when DefWindowProc overwrites the displayed menu.
    // Do not render another app frame between samples, since that would hide
    // the transient native caption this regression is intended to catch.
    let before = sample();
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
    animate: bool,
    frames: Rc<Cell<usize>>,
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
                .surface_size(PhysicalSize::new(100, 80)),
        ]
    }

    fn take_global_redraw_request(&mut self) -> bool {
        false
    }

    fn on_window_opened(&mut self, _key: WindowKey) -> GuiResult<()> {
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
        FrameRequest::new(self.animate, None)
    }

    fn render(
        &mut self,
        canvas: &crate::graphics::Canvas,
        _fonts: &FontContext,
        _width: f32,
        _height: f32,
        _state: widgets::RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        self.frames.set(self.frames.get() + 1);
        canvas.clear(Color::WHITE);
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
        let widgets::Event::Focused(focused) = event else {
            return Update::none();
        };

        let changed = self.dropdown.as_mut().is_some_and(|dropdown| {
            let update = <widgets::Dropdown as widgets::Widget<()>>::handle_event(
                dropdown,
                widgets::Event::Focused(focused),
            );

            if !focused {
                // Containers clear their focused child as part of native blur.
                <widgets::Dropdown as widgets::Widget<()>>::clear_focus(dropdown);
            }

            update.needs_redraw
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
// cursor movement or visible UI is needed. Keep this separate from other winit
// tests because winit permits only one event loop per process.
#[test]
#[ignore = "requires a Windows desktop; run this test separately"]
fn replaced_widgets_accept_stationary_clicks() {
    use crate::widgets::{
        Button, ButtonData, Column, Event, Insets, Padding, RenderState, ScrollViewport, Slot,
        SlotHandle, Widget,
    };

    use winit::platform::windows::EventLoopBuilderExtWindows;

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
    impl ApplicationHandler for Harness {
        fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
            let window = Window::new(NativeWindow::new(
                event_loop
                    .create_window(WindowAttributes::default().with_visible(false))
                    .unwrap()
                    .into(),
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

        fn window_event(&mut self, _: &dyn ActiveEventLoop, _: NativeWindowId, _: WindowEvent) {}
    }

    let event_loop = EventLoop::builder().with_any_thread(true).build().unwrap();
    // Winit 0.31 owns the handler and creates windows in can_create_surfaces.
    // Keep completion outside the handler so returning before the assertions
    // execute cannot make this native regression test pass accidentally.
    let complete = Rc::new(Cell::new(false));
    let harness = Harness {
        complete: complete.clone(),
    };

    event_loop.run_app(harness).unwrap();
    assert!(complete.get());
}

// Use real native messages and compositor wakes: manually calling the frame
// scheduler would hide a missing rearm when winit returns to its idle wait.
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
    use crate::{
        popup_runtime::PopupSourceId,
        widgets::{PopupMenuEntry, PopupMenuHandle, open_popup_menu},
    };

    use winit::platform::windows::EventLoopBuilderExtWindows;
    struct Harness {
        runner: Runner<MenuApp>,
        finished: Arc<AtomicBool>,
        submenu: bool,
        child: Rc<Cell<Option<WindowId>>>,
        movements: Rc<Cell<usize>>,
    }
    impl ApplicationHandler for Harness {
        fn resumed(&mut self, el: &dyn ActiveEventLoop) {
            self.runner.resumed(RunnerEventLoop::from_winit(el));
        }

        fn can_create_surfaces(&mut self, el: &dyn ActiveEventLoop) {
            self.runner.surfaces_ready(RunnerEventLoop::from_winit(el));

            if self.submenu {
                let owner = &self
                    .runner
                    .windows
                    .get(&WindowKey::new(1))
                    .expect("the desktop fixture opens its owner before interacting")
                    .window;
                assert!(open_popup_menu(
                    owner,
                    PopupSourceId::new(),
                    PopupMenuHandle::new([
                        PopupMenuEntry::submenu(
                            "Submenu",
                            vec![PopupMenuEntry::action(1, "Action")]
                        ),
                        PopupMenuEntry::submenu(
                            "Other submenu",
                            vec![PopupMenuEntry::action(2, "Other action")]
                        )
                    ]),
                    Point::new(5.0, 5.0),
                    180.0,
                    &self.runner.popup_commands.producer(),
                ));
                self.runner
                    .sync_popup(RunnerEventLoop::from_winit(el))
                    .unwrap();
            }
        }

        fn window_event(
            &mut self,
            el: &dyn ActiveEventLoop,
            id: NativeWindowId,
            event: WindowEvent,
        ) {
            winit_handler::window_event(&mut self.runner, el, id, event);
        }

        fn proxy_wake_up(&mut self, el: &dyn ActiveEventLoop) {
            self.runner.wake(RunnerEventLoop::from_winit(el));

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
                        .handle_popup_event(
                            RunnerEventLoop::from_winit(el),
                            child,
                            GuiWindowEvent::CloseRequested,
                        )
                        .unwrap();
                    self.child.set(None);
                }

                unsafe {
                    WindowsAndMessaging::SendMessageW(hwnd, WM_MOUSEMOVE, 0, x | (y << 16));
                }
            }
        }

        fn about_to_wait(&mut self, el: &dyn ActiveEventLoop) {
            self.runner.about_to_wait(RunnerEventLoop::from_winit(el));
        }
    }

    let el = EventLoop::builder().with_any_thread(true).build().unwrap();
    let proxy = el.create_proxy();
    let finished = Arc::new(AtomicBool::new(false));
    let worker_finished = finished.clone();
    let worker = thread::spawn(move || {
        for _ in 0..12 {
            thread::sleep(Duration::from_millis(50));

            // Only the menu test synthesizes input. Animation gets one wake at
            // the very end, solely to stop the test if frame scheduling stalls.
            if submenu {
                proxy.wake_up();
            }
        }

        worker_finished.store(true, Ordering::Release);
        proxy.wake_up();
    });
    let frames = Rc::new(Cell::new(0));
    let child = Rc::new(Cell::new(None));
    let movements = Rc::new(Cell::new(0));
    let popup_commands = PopupCommandQueue::new();
    let runner = Runner::new(
        RenderContext::new(
            el.owned_display_handle(),
            gpu,
            wake_handle(el.create_proxy()),
        ),
        MenuApp {
            animate: !submenu,
            frames: frames.clone(),
            ..MenuApp::default()
        },
        FrameWakeScheduler::new(wake_handle(el.create_proxy())),
        text_input::test_context_menu_labels(),
        LiveAppearance::new(Appearance::Dark).reader(),
        popup_commands,
        NativeApplication::new(wake_handle(el.create_proxy())).unwrap(),
        PreferencesMonitor::new(wake_handle(el.create_proxy())),
    )
    .unwrap();
    el.run_app(Harness {
        runner,
        finished,
        submenu,
        child: child.clone(),
        movements: movements.clone(),
    })
    .unwrap();
    worker.join().unwrap();

    if submenu {
        assert!(child.get().is_some() && movements.get() >= 10);
    } else {
        assert!(
            frames.get() >= 10,
            "animation stalled at {} frames without input",
            frames.get()
        );
    }
}
