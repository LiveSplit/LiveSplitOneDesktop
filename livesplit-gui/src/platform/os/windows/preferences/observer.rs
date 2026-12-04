//! UI-thread subscriptions to Windows preference broadcasts on existing windows.
//!
//! Each registration retains its window and one native-owned Rc until removal or
//! WM_NCDESTROY. Callbacks only mark a shared dirty bit and wake the owning loop;
//! they never call application code. No hidden window or global registry exists.

use crate::{
    BackgroundExecutor,
    appearance::theme::TextScale,
    diagnostics,
    host::wake::WakeHandle,
    platform::{
        backend::NativeWindow,
        os::windows::{handle::window_hwnd, preferences::text_size::TextSize},
    },
};
use std::{
    cell::Cell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{WM_NCDESTROY, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WM_THEMECHANGED},
    },
};

pub(crate) struct Pending {
    dirty: AtomicBool,
    wake: WakeHandle,
}

impl Pending {
    pub(crate) fn new(wake: WakeHandle) -> Self {
        Self {
            dirty: AtomicBool::new(false),
            wake,
        }
    }

    fn observe(&self, message: u32) {
        if matches!(
            message,
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED
        ) {
            self.invalidate();
        }
    }

    pub(crate) fn invalidate(&self) {
        if !self.dirty.swap(true, Ordering::AcqRel) {
            self.wake.wake();
        }
    }
}

pub(crate) struct Changes {
    pending: Arc<Pending>,
    text_size: Option<TextSize>,
}

impl Changes {
    pub(crate) fn new(wake: WakeHandle) -> Self {
        Self {
            pending: Arc::new(Pending::new(wake)),
            text_size: None,
        }
    }

    pub(crate) fn start(&mut self, _executor: BackgroundExecutor) {
        if self.text_size.is_none() {
            self.text_size = TextSize::new(&self.pending);
        }
    }

    pub(crate) fn text_scale(&self) -> Option<TextScale> {
        self.text_size.as_ref()?.read()
    }

    pub(crate) fn take_changed(&self) -> bool {
        self.pending.dirty.swap(false, Ordering::AcqRel)
    }

    pub(crate) fn observe_window(&self, window: NativeWindow) -> Option<WindowObserver> {
        let Some(hwnd) = window_hwnd(&window) else {
            diagnostics::report(format_args!("Cannot observe Windows preferences: no HWND"));
            return None;
        };

        let registration = Rc::new(Registration {
            pending: self.pending.clone(),
            installed: Cell::new(true),
        });
        let native = Rc::into_raw(registration.clone());

        // SAFETY: this runs on the window's UI thread. The native-owned Rc keeps
        // userdata at a stable address until successful removal or NCDESTROY.
        // Its address also gives each registration an independent subclass ID.
        if unsafe {
            SetWindowSubclass(
                hwnd,
                Some(observe_preferences),
                native as usize,
                native as usize,
            )
        } == 0
        {
            // SAFETY: registration failed, so native code never owned this Rc.
            drop(unsafe { Rc::from_raw(native) });
            diagnostics::report(format_args!("Cannot install Windows preference observer"));
            return None;
        }

        Some(WindowObserver {
            window,
            registration,
        })
    }
}

struct Registration {
    pending: Arc<Pending>,
    installed: Cell<bool>,
}

pub(crate) struct WindowObserver {
    window: NativeWindow,
    registration: Rc<Registration>,
}

impl Drop for WindowObserver {
    fn drop(&mut self) {
        if !self.registration.installed.get() {
            return;
        }

        let native = Rc::as_ptr(&self.registration);
        let removed = window_hwnd(&self.window).is_some_and(|hwnd| {
            // SAFETY: the retained window and registration are still alive on
            // their UI thread. This is the exact procedure/ID used to register.
            unsafe { RemoveWindowSubclass(hwnd, Some(observe_preferences), native as usize) != 0 }
        });

        if removed {
            self.registration.installed.set(false);
            // SAFETY: successful removal transfers the single native Rc back
            // here; WM_NCDESTROY can no longer receive this registration.
            drop(unsafe { Rc::from_raw(native) });
        } else {
            // Leave native ownership intact on failure: freeing userdata here
            // would turn a recoverable subscription failure into a use-after-
            // free. The final NCDESTROY callback can still release its Rc.
            diagnostics::report(format_args!("Cannot remove Windows preference observer"));
        }
    }
}

/// # Safety
/// Windows must supply the live registration installed by Changes on this UI
/// thread. Only removal or the final NCDESTROY callback releases its native Rc.
unsafe extern "system" fn observe_preferences(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass_id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: the installed subclass retains this Rc for the callback's lifetime.
    let registration = unsafe { &*(data as *const Registration) };

    registration.pending.observe(message);

    if message == WM_NCDESTROY {
        registration.installed.set(false);
        // SAFETY: NCDESTROY is this window's final callback. Remove our subclass
        // before forwarding destruction and release its one native-owned Rc.
        unsafe {
            RemoveWindowSubclass(hwnd, Some(observe_preferences), subclass_id);
            drop(Rc::from_raw(data as *const Registration));
        }
    }

    // SAFETY: forward every message unchanged to the remaining native chain.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use windows_sys::Win32::UI::WindowsAndMessaging::WM_MOUSEMOVE;

    #[test]
    fn broadcasts_coalesce_per_runtime_without_waking_for_unrelated_messages() {
        let wakes = Arc::new(AtomicUsize::new(0));
        let counted = wakes.clone();
        let changes = Changes::new(WakeHandle::from_callback(move || {
            counted.fetch_add(1, Ordering::Relaxed);
        }));
        let other = Changes::new(WakeHandle::from_callback(|| {
            panic!("a different runtime must not be notified");
        }));
        changes.pending.observe(WM_MOUSEMOVE);
        assert!(!changes.take_changed());
        assert_eq!(wakes.load(Ordering::Relaxed), 0);

        // WinRT may invalidate on a worker thread while window broadcasts
        // arrive on the UI thread. All notify the same monitor only once.
        std::thread::scope(|scope| {
            let pending = &changes.pending;
            scope.spawn(move || pending.invalidate());
        });
        for message in [WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WM_THEMECHANGED] {
            changes.pending.observe(message);
        }

        assert_eq!(wakes.load(Ordering::Relaxed), 1);
        assert!(changes.take_changed());
        assert!(!changes.take_changed());
        assert!(!other.take_changed());
        changes.pending.observe(WM_SETTINGCHANGE);
        assert!(changes.take_changed());
        assert_eq!(wakes.load(Ordering::Relaxed), 2);
    }

    #[test]
    #[ignore = "requires a Windows desktop; creates hidden native windows in its own process"]
    fn native_subscription_observes_sent_broadcasts_and_detaches() {
        use crate::{
            platform::windowing::SurfaceRequirements,
            platform::windowing::test_support::{helper_window, with_event_loop},
        };
        use dpi::PhysicalSize;
        use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;

        /// Any small size; the window stays hidden.
        const SIZE: PhysicalSize<u32> = PhysicalSize::new(64, 48);

        with_event_loop(|event_loop| {
            let window = helper_window(event_loop, SIZE, None, SurfaceRequirements::default());
            let hwnd = window_hwnd(&window).unwrap();
            let weak = window.downgrade();
            let wakes = Arc::new(AtomicUsize::new(0));
            let counted = wakes.clone();
            let changes = Changes::new(WakeHandle::from_callback(move || {
                counted.fetch_add(1, Ordering::Relaxed);
            }));
            let observer = changes.observe_window(window.clone()).unwrap();

            // SAFETY: hwnd is retained on this UI thread, and these messages
            // carry no pointers. SendMessage deliberately bypasses the event
            // loop's queue, as real preference broadcasts can do.
            unsafe {
                SendMessageW(hwnd, WM_SETTINGCHANGE, 0, 0);
                SendMessageW(hwnd, WM_SYSCOLORCHANGE, 0, 0);
            }

            assert!(changes.take_changed());
            assert_eq!(wakes.load(Ordering::Relaxed), 1);
            drop(observer);

            // SAFETY: the ordinary window remains alive after detachment.
            unsafe { SendMessageW(hwnd, WM_SETTINGCHANGE, 0, 0) };
            assert!(!changes.take_changed());
            assert_eq!(wakes.load(Ordering::Relaxed), 1);
            drop(window);

            assert!(
                weak.upgrade().is_none(),
                "the subscription must not retain its owner"
            );
        });
    }
}
