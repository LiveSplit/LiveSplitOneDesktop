//! Native animation regression for Windows' modal move and size loops. Only
//! the fixture HWND receives input. The observer counts real draws without
//! waking the event loop, so it cannot keep a stalled scheduler alive.

use super::*;
use std::{mem::size_of, ptr};
use windows_sys::Win32::{
    Foundation::HWND,
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::{VK_RETURN, VK_RIGHT},
        WindowsAndMessaging::{
            GUI_INMOVESIZE, GUITHREADINFO, GetGUIThreadInfo, PostMessageW, PostThreadMessageW,
            SC_MOVE, SC_SIZE, WM_KEYDOWN, WM_QUIT, WM_SYSCOMMAND,
        },
    },
};

// Wait out paints from the keyboard movement, then observe long enough for
// several refreshes even on a slow debug build. The observer posts no wakes.
const SETTLE: Duration = Duration::from_millis(100);
const OBSERVE: Duration = Duration::from_millis(350);

#[test]
#[ignore = "moves and resizes a visible Windows software-rendered fixture"]
fn software_animation_continues_during_native_drag() {
    assert_drag_frames(false);
}

#[test]
#[ignore = "moves and resizes a visible Windows fixture with hardware acceleration"]
fn gpu_animation_continues_during_native_drag() {
    assert_drag_frames(true);
}

#[track_caller]
fn assert_drag_frames(gpu: bool) {
    let (first_frame, ready) = mpsc::channel();
    let frames = Arc::new(AtomicUsize::new(0));
    let animate = Arc::new(AtomicBool::new(true));
    // SAFETY: This is the calling thread, which runs the private event loop.
    let ui_thread = unsafe { GetCurrentThreadId() };
    let observed = frames.clone();
    let running = animate.clone();
    let worker = thread::spawn(move || {
        let result = panic::catch_unwind(|| {
            let hwnd = ready.recv_timeout(Duration::from_secs(10)).unwrap() as HWND;
            [SC_MOVE, SC_SIZE].map(|command| {
                // These are the system menu's keyboard equivalents of dragging
                // the caption and border. The first arrow selects a resize
                // edge. Subsequent input goes only to this fixture.
                post(hwnd, WM_SYSCOMMAND, command as usize);
                post(hwnd, WM_KEYDOWN, usize::from(VK_RIGHT));
                wait_for_drag(ui_thread, hwnd, true);
                post(hwnd, WM_KEYDOWN, usize::from(VK_RIGHT));
                let count = stationary_frames(&observed);
                let idle = (command == SC_SIZE).then(|| {
                    running.store(false, Ordering::Relaxed);
                    stationary_frames(&observed)
                });
                wait_for_drag(ui_thread, hwnd, true);
                post(hwnd, WM_KEYDOWN, usize::from(VK_RETURN));
                wait_for_drag(ui_thread, hwnd, false);
                (count, idle)
            })
        });
        // SAFETY: End only our test's UI thread loop, even on a failed
        // assertion. No data pointer crosses the thread boundary.
        assert_ne!(unsafe { PostThreadMessageW(ui_thread, WM_QUIT, 0, 0) }, 0);
        result
    });

    let run = backend::run_on_test_thread(|startup| {
        let wake = startup.wake;
        Runner::new(
            RenderContext::new(startup.display, gpu, wake.clone()),
            MenuApp {
                animate,
                timer_surface: true,
                frames,
                first_frame: Some(first_frame),
                ..MenuApp::default()
            },
            FrameWakeScheduler::new(wake.clone()),
            text_input::test_context_menu_labels(),
            LiveAppearance::new(Appearance::Dark).reader(),
            PopupCommandQueue::new(),
            NativeApplication::new(wake.clone())?,
            PreferencesMonitor::new(wake),
            crate::BackgroundExecutor::idle_for_tests()?.0,
        )
    });
    let observation = worker.join();
    run.unwrap();
    let counts = observation
        .unwrap()
        .unwrap_or_else(|e| panic::resume_unwind(e));
    let [(moving, _), (resizing, idle)] = counts;
    eprintln!("Frames in {OBSERVE:?}: move {moving}, resize {resizing}, idle {idle:?}");
    assert!(
        moving >= 3 && resizing >= 3,
        "rendered frames during stationary move and resize: {counts:?}"
    );
    assert_eq!(idle, Some(0), "an idle resize requested repeated frames");
}

fn stationary_frames(frames: &AtomicUsize) -> usize {
    thread::sleep(SETTLE);
    let before = frames.load(Ordering::Relaxed);
    thread::sleep(OBSERVE);
    frames.load(Ordering::Relaxed) - before
}

#[track_caller]
fn post(hwnd: HWND, message: u32, wparam: usize) {
    // SAFETY: The fixture HWND stays alive until this worker ends its loop.
    assert_ne!(unsafe { PostMessageW(hwnd, message, wparam, 0) }, 0);
}

#[track_caller]
fn wait_for_drag(thread_id: u32, hwnd: HWND, active: bool) {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: Writes one size-tagged stack record about the fixture thread.
        assert_ne!(unsafe { GetGUIThreadInfo(thread_id, &mut info) }, 0);
        if (info.flags & GUI_INMOVESIZE != 0 && ptr::eq(info.hwndMoveSize, hwnd)) == active {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "expected native drag active={active} for {hwnd:p}, flags={}, move/size={:p}, focus={:p}",
            info.flags,
            info.hwndMoveSize,
            info.hwndFocus
        );
        thread::sleep(Duration::from_millis(5));
    }
}
