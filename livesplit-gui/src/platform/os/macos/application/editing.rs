//! Per-view AppKit responder for editing, closing and Back/Forward commands.
//! Menu selections and discrete page swipes target the originating window.
//!
//! Winit keeps its view as first responder/IME client. An instance-owned responder
//! immediately after that view handles standard actions using cached field state,
//! without application borrows. Close uses the same application policy as the
//! title-bar button, including borderless windows that lack a native close button.
//! Native file-dialog fields keep their own responder
//! chains and validation. The runner exclusively owns this insertion until Drop,
//! which restores the original link before releasing the adapter or native view.

use crate::{
    GuiResult, WindowId,
    host::menu::Shortcut,
    input::{Navigation, NavigationAvailability},
    interaction::bindings::macos::swipe_navigation,
    platform::{
        backend::NativeWindow,
        desktop::application::{
            editing::{self, State},
            queue::Producer,
            window_target,
        },
        os::macos::window::configure_view,
        windowing::NativeWindowOps,
    },
    text::editor::editing::Action,
};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Sel},
    sel,
};
use objc2_app_kit::{
    NSEvent, NSMenuItem, NSMenuItemValidation, NSPasteboard, NSPasteboardTypeString, NSResponder,
    NSView,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSString};
use std::{
    cell::{Cell, RefCell},
    io,
    rc::Rc,
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

struct Actions {
    source: WindowId,
    state: Rc<RefCell<State>>,
    producer: Producer,
    target: window_target::Request,
    navigation: Cell<NavigationAvailability>,
    pasteboard: Retained<NSPasteboard>,
    // Construct once per window, not during validation or on timer frames.
    text_types: Retained<NSArray<NSString>>,
}

impl Actions {
    fn allows_navigation(&self, direction: Navigation) -> bool {
        self.target.is_live() && self.navigation.get().allows(direction)
    }

    fn allows(&self, action: Action) -> bool {
        let allowed = self.state.borrow().allows(self.source, action);
        // Release the snapshot borrow before calling AppKit. Availability only
        // inspects supported types; no pasteboard text is copied or retained.
        allowed && self.pasteboard_allows(action)
    }

    fn pasteboard_allows(&self, action: Action) -> bool {
        action != Action::Paste
            || self
                .pasteboard
                .availableTypeFromArray(&self.text_types)
                .is_some()
    }

    fn perform(&self, action: Action) {
        let request = editing::select(&self.state, self.source, action, || {
            self.pasteboard_allows(action)
        });

        if let Some(request) = request {
            self.producer.edit(request);
        }
    }
}

define_class!(
    #[unsafe(super(NSResponder))]
    #[thread_kind = MainThreadOnly]
    #[name = "LiveSplitGuiEditingResponder"]
    #[ivars = Actions]
    struct Responder;

    // SAFETY: NSResponder supplies the inherited NSObject protocol.
    unsafe impl NSObjectProtocol for Responder {}

    // SAFETY: The selector signature matches AppKit's validation protocol. The
    // cache is UI-thread confined; native calls happen after its borrow ends.
    unsafe impl NSMenuItemValidation for Responder {
        #[unsafe(method(validateMenuItem:))]
        fn validate(&self, item: &NSMenuItem) -> bool {
            // Native availability calls may reenter and release the window or
            // menu publication. Keep both borrowed callback objects alive until
            // validation returns, independently of those outer Rust owners.
            let receiver: Retained<Self> = self.into();
            let item: Retained<NSMenuItem> = item.into();

            match item.action() {
                Some(selector) if selector == sel!(performClose:) => {
                    receiver.ivars().target.is_live()
                }
                Some(selector) if selector == sel!(goBack:) => receiver.ivars().allows_navigation(Navigation::Back),
                Some(selector) if selector == sel!(goForward:) => receiver.ivars().allows_navigation(Navigation::Forward),
                selector => selector
                    .and_then(action)
                    .is_some_and(|action| receiver.ivars().allows(action)),
            }
        }
    }

    impl Responder {
        #[unsafe(method(performClose:))]
        fn close(&self, _sender: Option<&AnyObject>) {
            // Queue rather than closing NSWindow directly: the app may need a
            // save confirmation or editor discard, and winit owns native removal.
            let receiver: Retained<Self> = self.into();
            let actions = receiver.ivars();

            if actions.target.is_live() {
                actions.producer.close_window(actions.target.clone());
            }
        }

        #[unsafe(method(goBack:))]
        fn back(&self, _sender: Option<&AnyObject>) { self.navigate(Navigation::Back); }

        #[unsafe(method(goForward:))]
        fn forward(&self, _sender: Option<&AnyObject>) { self.navigate(Navigation::Forward); }

        // AppKit sends a discrete swipe when the configured gesture owns the
        // motion. Two-finger scrolling (including momentum) stays with the
        // scroll view, particularly the splits editor's comparison columns.
        #[unsafe(method(swipeWithEvent:))]
        fn swipe(&self, event: &NSEvent) {
            if !swipe_navigation(event.deltaX(), event.deltaY()).is_some_and(|direction| self.navigate(direction)) {
                // SAFETY: Forward the original AppKit event to NSResponder,
                // which continues its normal responder-chain handling.
                unsafe { let _: () = msg_send![super(self), swipeWithEvent: event]; }
            }
        }

        #[unsafe(method(undo:))]
        fn undo(&self, _sender: Option<&AnyObject>) { self.dispatch(Action::Undo); }

        #[unsafe(method(redo:))]
        fn redo(&self, _sender: Option<&AnyObject>) { self.dispatch(Action::Redo); }

        #[unsafe(method(cut:))]
        fn cut(&self, _sender: Option<&AnyObject>) { self.dispatch(Action::Cut); }

        #[unsafe(method(copy:))]
        fn copy(&self, _sender: Option<&AnyObject>) { self.dispatch(Action::Copy); }

        #[unsafe(method(paste:))]
        fn paste(&self, _sender: Option<&AnyObject>) { self.dispatch(Action::Paste); }

        #[unsafe(method(delete:))]
        fn delete(&self, _sender: Option<&AnyObject>) { self.dispatch(Action::Delete); }

        #[unsafe(method(selectAll:))]
        fn select_all(&self, _sender: Option<&AnyObject>) { self.dispatch(Action::SelectAll); }
    }
);

impl Responder {
    fn navigate(&self, direction: Navigation) -> bool {
        let receiver: Retained<Self> = self.into();
        let actions = receiver.ivars();
        if actions.allows_navigation(direction) {
            actions.producer.navigate(actions.target.clone(), direction);
            true
        } else {
            false
        }
    }

    fn dispatch(&self, action: Action) {
        // The observer may be removed during a reentrant AppKit call. Retaining
        // this receiver keeps its Rust ivars valid through check and publication;
        // a closed queue/focus lease still makes the owned request inert.
        let receiver: Retained<Self> = self.into();
        receiver.ivars().perform(action);
    }

    fn new(mtm: MainThreadMarker, actions: Actions) -> Retained<Self> {
        // SAFETY: Initialize declared UI-thread ivars before NSResponder init.
        unsafe { msg_send![super(Self::alloc(mtm).set_ivars(actions)), init] }
    }
}

/// Main-thread guard for one winit view's responder link. It retains both ends
/// of the inserted non-owning links. Drop while the owning native window lives;
/// no other subsystem may mutate this view's nextResponder during the guard.
pub struct WindowObserver {
    // The adapter holds only a weak lease, so even a retained callback expires
    // when this guard is removed. Drop it before releasing native responder objects.
    _window_source: window_target::Source,
    view: Retained<NSView>,
    responder: Retained<Responder>,
    previous: Option<Retained<NSResponder>>,
}

impl WindowObserver {
    /// AppKit validates its key equivalents synchronously, including while a
    /// native text field is first responder. Read this per-window snapshot
    /// without borrowing application content in a native callback.
    pub(crate) fn set_navigation(&self, availability: NavigationAvailability) {
        self.responder.ivars().navigation.set(availability);
    }

    /// Retain the live AppKit view and install its UI-thread action responder.
    /// A wrong/unavailable native handle fails without altering the old chain.
    /// Keep the owning window alive and its view hierarchy unchanged until Drop.
    pub fn new(
        window: &NativeWindow,
        state: Rc<RefCell<State>>,
        producer: Producer,
        mtm: MainThreadMarker,
    ) -> GuiResult<Self> {
        let RawWindowHandle::AppKit(handle) = window.window_handle()?.as_raw() else {
            return Err(io::Error::other("AppKit editing requires an AppKit window handle").into());
        };
        // SAFETY: Winit's borrowed handle identifies its live NSView, on the UI
        // thread. Retain it before the borrowed handle or window reference ends.
        let view = unsafe { Retained::retain(handle.ns_view.cast::<NSView>().as_ptr()) }
            .ok_or_else(|| io::Error::other("Cannot retain the AppKit input view"))?;
        configure_view(&view)?;
        // Requests name windows by the GUI's identifier, as the runner does.
        let source = window.id();
        let window_source = window_target::Source::new(source);

        let responder = Responder::new(
            mtm,
            Actions {
                source,
                state,
                producer,
                target: window_source.request(),
                navigation: Cell::default(),
                pasteboard: NSPasteboard::generalPasteboard(),
                // SAFETY: AppKit exports this immutable NSString constant; copying
                // its reference into an owning NSArray preserves its native lifetime.
                text_types: NSArray::from_slice(&[unsafe { NSPasteboardTypeString }]),
            },
        );

        // SAFETY: The winit view's original chain is valid while its native
        // window lives. Retain the old link; this guard exclusively owns the
        // insertion and retains the new responder until restoring that link.
        let previous = unsafe {
            let previous = view.nextResponder();
            responder.setNextResponder(previous.as_deref());
            view.setNextResponder(Some(&responder));
            previous
        };

        Ok(Self {
            _window_source: window_source,
            view,
            responder,
            previous,
        })
    }
}

impl Drop for WindowObserver {
    fn drop(&mut self) {
        // SAFETY: Runner-owned views are not reparented or have their responder
        // links modified by another subsystem. The view, original link and
        // adapter are retained here, and WindowState releases this guard before
        // its window. Remove both non-owning links before releasing either end.
        unsafe {
            self.view.setNextResponder(self.previous.as_deref());
            self.responder.setNextResponder(None);
        }
    }
}

/// Standard selectors and Command equivalents. A nil item target lets AppKit
/// find this view's adapter or a native field editor, including file dialogs.
/// https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/MenuList/Articles/EnablingMenuItems.html
pub fn binding(action: Action) -> (Sel, Option<Shortcut>) {
    let (selector, key, shifted) = match action {
        Action::Undo => (sel!(undo:), Some('z'), false),
        Action::Redo => (sel!(redo:), Some('z'), true),
        Action::Cut => (sel!(cut:), Some('x'), false),
        Action::Copy => (sel!(copy:), Some('c'), false),
        Action::Paste => (sel!(paste:), Some('v'), false),
        Action::Delete => (sel!(delete:), None, false),
        Action::SelectAll => (sel!(selectAll:), Some('a'), false),
    };

    (selector, key.map(|key| Shortcut { key, shifted }))
}

fn action(selector: Sel) -> Option<Action> {
    Action::ALL
        .into_iter()
        .find(|action| binding(*action).0 == selector)
}

#[cfg(test)]
mod tests {
    use crate::{
        platform::os::macos::application::editing::{action, binding},
        text::editor::editing::Action,
    };

    use objc2::sel;

    #[test]
    fn standard_edit_selectors_are_distinct_and_undo_redo_share_the_native_key() {
        for expected in Action::ALL {
            assert_eq!(action(binding(expected).0), Some(expected));
        }

        assert_eq!(action(sel!(unrelatedAction:)), None);
        let undo = binding(Action::Undo).1.unwrap();
        let redo = binding(Action::Redo).1.unwrap();
        assert_eq!(undo.key, 'z');
        assert_eq!(redo.key, undo.key);
        assert!(!undo.shifted);
        assert!(redo.shifted);
        assert!(binding(Action::Delete).1.is_none());
    }
}
