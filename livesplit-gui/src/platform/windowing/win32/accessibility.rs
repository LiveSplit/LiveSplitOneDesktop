//! UI Automation for Win32 windows, including popups that never activate.
//!
//! The runner supplies logical focus, trees and action callbacks. The window
//! procedure serves native provider requests through a weak UI-thread reference.
//! Never hold a provider borrow while raising events or returning a UIA object:
//! either operation can synchronously send another WM_GETOBJECT.

use crate::platform::windowing::win32::NativeWindow;
use accesskit::{ActionHandler, ActionRequest, ActivationHandler, Rect, TreeUpdate};
use accesskit_windows::{Adapter as WindowsAdapter, HWND, LPARAM, WPARAM};
use accesskit_xplat::{EventHandler, WindowEvent};
use raw_window_handle::HandleError;
use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::{Rc, Weak},
    sync::Arc,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    WM_ENTERMENULOOP, WM_ENTERSIZEMOVE, WM_EXITMENULOOP, WM_EXITSIZEMOVE, WM_GETOBJECT,
};

pub(crate) type Adapter = Rc<Provider>;

#[derive(Clone)]
struct Handler(Arc<dyn EventHandler>);

impl ActivationHandler for Handler {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.0
            .handle_accesskit_event(WindowEvent::InitialTreeRequested);
        None
    }
}

impl ActionHandler for Handler {
    fn do_action(&mut self, request: ActionRequest) {
        self.0
            .handle_accesskit_event(WindowEvent::ActionRequested(request));
    }
}

pub(crate) struct Provider {
    adapter: RefCell<WindowsAdapter>,
    handler: Handler,
    focused: Cell<bool>,
    system_loops: Cell<u32>,
}

/// Attach before showing the HWND so the first UIA query finds the provider.
pub(crate) fn attach(
    window: &NativeWindow,
    handler: Arc<dyn EventHandler>,
) -> Result<Adapter, HandleError> {
    let handler = Handler(handler);
    let provider = Rc::new(Provider {
        adapter: RefCell::new(WindowsAdapter::new(
            HWND(window.hwnd()),
            false,
            handler.clone(),
        )),
        handler,
        focused: Cell::new(false),
        system_loops: Cell::new(0),
    });
    window.attach_accessibility(Rc::downgrade(&provider));
    Ok(provider)
}

impl Provider {
    pub(crate) fn update_if_active(&self, update: impl FnOnce() -> TreeUpdate) {
        let events = self.adapter.borrow_mut().update_if_active(update);
        if let Some(events) = events {
            events.raise();
        }
    }

    pub(crate) fn set_focus(&self, focused: bool) {
        self.focused.set(focused);
        self.publish_focus();
    }

    // UIA obtains physical bounds directly from the live HWND.
    pub(crate) fn set_window_bounds(&self, _outer: Rect, _inner: Rect) {}

    fn publish_focus(&self) {
        let focused = self.focused.get() && self.system_loops.get() == 0;
        let events = self.adapter.borrow_mut().update_window_focus_state(focused);
        if let Some(events) = events {
            events.raise();
        }
    }

    pub(crate) fn window_message(
        slot: &OnceCell<Weak<Self>>,
        message: u32,
        wparam: usize,
        lparam: isize,
    ) -> Option<isize> {
        match message {
            WM_GETOBJECT => {
                let provider = slot.get()?.upgrade()?;
                let result = provider.adapter.borrow_mut().handle_wm_getobject(
                    WPARAM(wparam),
                    LPARAM(lparam),
                    &mut provider.handler.clone(),
                );
                result.map(|result| result.into().0)
            }
            // AccessKit yields focus to native menus and interactive move/size
            // loops. Restore the current logical target when the system is done.
            WM_ENTERMENULOOP | WM_ENTERSIZEMOVE | WM_EXITMENULOOP | WM_EXITSIZEMOVE => {
                let provider = slot.get()?.upgrade()?;
                let depth = provider.system_loops.get();
                provider.system_loops.set(
                    if matches!(message, WM_ENTERMENULOOP | WM_ENTERSIZEMOVE) {
                        depth + 1
                    } else {
                        depth.saturating_sub(1)
                    },
                );
                provider.publish_focus();
                None
            }
            _ => None,
        }
    }
}
