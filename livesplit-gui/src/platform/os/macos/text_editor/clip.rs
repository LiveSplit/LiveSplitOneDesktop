//! The view that hosts one native text body in the retained window, and the
//! pointer handoff between the retained window and that body.
//!
//! The clip bounds what the native view may draw (the visible part of the
//! field's text) and claims presses over the field's whole body, its pointer
//! area, so a press on the padding or the label also reaches the native editor,
//! as in a platform field. Controls inside the field (spin sections, the
//! suggestion button, a trailing button) lie outside that area and stay with
//! the retained window.
//!
//! A press on a field that is not being edited must first reach the retained
//! window: there the field takes logical focus (siblings blur, popups close,
//! a containing row is selected, blur hooks run) and the runner attaches the
//! editing lease. The clip therefore forwards the press to the retained view
//! first. Winit delivers it to the application synchronously, because AppKit's
//! own event dispatch never runs inside a Winit handler, so the lease is either
//! attached or refused by the time the forwarded call returns. With a lease,
//! the clip hands the same press to the native view, which runs AppKit's own
//! caret placement, click counting and selection tracking. That tracking
//! consumes the real release, so the retained view then gets a release rebuilt
//! from the press and its button state stays paired. Without a lease (a field
//! that does not take focus, a window blocked by a modal dialog) the clip
//! forwards the drag and the release as well, as if it were not there.
//!
//! While a field is being edited, every press on its body goes straight to the
//! native view, and the retained window never sees it.
//!
//! Context menus take the same path: a secondary press, or the control-click
//! AppKit asks `menuForEvent:` about, first focuses the field, then the native
//! view supplies the platform's standard text menu for its editor.
//!
//! This module decides no focus and reads no application state. The clip must
//! be a direct subview of the retained (Winit) view, which receives the
//! forwarded events, and the pointer area must be in that view's coordinates.

use crate::{diagnostics, text::editor::native::Activity};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
    rc::{Retained, Weak},
};
use objc2_app_kit::{NSControl, NSEvent, NSEventType, NSMenu, NSView};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSProcessInfo, NSRect};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// The mouse button of a press forwarded to the retained view.
#[derive(Clone, Copy)]
enum Button {
    Primary,
    Secondary,
}

/// A forwarded press whose release the retained view still has to receive.
/// The retained view is kept here because the press may unmount the field
/// (for example by revealing a secret), removing the clip from its superview.
struct Forwarded {
    root: Retained<NSView>,
    button: Button,
}

pub(crate) struct State {
    /// The retained (Winit) view the clip is a subview of. Weak, as that view
    /// owns the clip through its subviews.
    root: Weak<NSView>,
    activity: Rc<Cell<Activity>>,
    /// The control that edits the text: the text view, or the secure field.
    editor: Retained<NSView>,
    /// The field's pointer area in the retained view's coordinates.
    pointer: Cell<NSRect>,
    forwarded: RefCell<Option<Forwarded>>,
}

impl State {
    fn editing(&self) -> bool {
        self.activity.get().is_editing()
    }

    /// The view that interprets a press on the field while it is edited. A
    /// secure field edits through AppKit's shared field editor, which then
    /// has to receive the press itself.
    fn interpreter(&self) -> Retained<NSView> {
        self.editor
            .downcast_ref::<NSControl>()
            .and_then(|control| control.currentEditor())
            .map_or_else(|| self.editor.clone(), Retained::into_super)
    }
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LiveSplitGuiRetainedTextClip"]
    #[ivars = State]
    pub(crate) struct Clip;

    // SAFETY: NSView provides the inherited NSObject protocol.
    unsafe impl NSObjectProtocol for Clip {}

    impl Clip {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }

        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            // AppKit passes the point in the superview's coordinates, the
            // same space as the pointer area.
            if !contains(self.ivars().pointer.get(), point) {
                None
            } else if self.ivars().editing() {
                // The whole body, padding included, belongs to the editor.
                // Its own subviews (such as the insertion indicator) must not
                // take the press instead.
                Some(self.ivars().interpreter())
            } else {
                // Claim the press so the field takes focus first.
                Some(self.retain().into_super())
            }
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, event: Option<&NSEvent>) -> bool {
            // An inactive window's first click must behave as everywhere else
            // in the retained window. Winit also records here that the click
            // activated the window, which the forwarded press then reports.
            self.ivars()
                .root
                .load()
                .is_some_and(|root| root.acceptsFirstMouse(event))
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            // The forwarded press can unmount the field, releasing the host's
            // reference; keep the clip alive until the handoff completes.
            let this = self.retain();
            if this.forward_press(event, Button::Primary) && this.ivars().editing() {
                this.ivars().interpreter().mouseDown(event);
                this.forward_release(event);
            }
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            if let Some(root) = self.forwarded_root() {
                root.mouseDragged(event);
            }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            if let Some(Forwarded { root, .. }) = self.ivars().forwarded.take() {
                root.mouseUp(event);
            }
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            let this = self.retain();
            if this.forward_press(event, Button::Secondary) && this.ivars().editing() {
                this.forward_release(event);
                // The text view shows its own menu for itself, so services
                // and lookups read its selection.
                this.ivars().interpreter().rightMouseDown(event);
            }
        }

        #[unsafe(method(rightMouseUp:))]
        fn right_mouse_up(&self, event: &NSEvent) {
            if let Some(Forwarded { root, .. }) = self.ivars().forwarded.take() {
                root.rightMouseUp(event);
            }
        }

        #[unsafe(method_id(menuForEvent:))]
        fn menu_for_event(&self, event: &NSEvent) -> Option<Retained<NSMenu>> {
            // AppKit asks for a control-click's menu before any mouseDown:
            // reaches the clip. Focus the field the same way first; the
            // window's button translation turns the control-click into a
            // secondary press, which only focuses.
            let this = self.retain();
            if !this.ivars().editing()
                && event.r#type() == NSEventType::LeftMouseDown
                && this.forward_press(event, Button::Primary)
            {
                this.forward_release(event);
            }

            if this.ivars().editing() {
                this.ivars().interpreter().menuForEvent(event)
            } else {
                None
            }
        }
    }
);

impl Clip {
    /// A clip for `editor`, to be added to `root` by the caller.
    pub(crate) fn new(
        mtm: MainThreadMarker,
        root: &NSView,
        activity: Rc<Cell<Activity>>,
        editor: Retained<NSView>,
    ) -> Retained<Self> {
        let state = State {
            root: Weak::new(root),
            activity,
            editor,
            pointer: Cell::new(NSRect::ZERO),
            forwarded: RefCell::new(None),
        };
        // SAFETY: Install the state before the UI-thread initializer.
        let clip: Retained<Self> = unsafe {
            msg_send![super(Self::alloc(mtm).set_ivars(state)), initWithFrame: NSRect::ZERO]
        };
        clip.setClipsToBounds(true);
        clip
    }

    /// Where presses belong to the field, in the superview's coordinates.
    pub(crate) fn set_pointer(&self, pointer: NSRect) {
        self.ivars().pointer.set(pointer);
    }

    /// Deliver a press to the retained view, which focuses the field and
    /// attaches the lease before returning. Returns false without a retained
    /// view to deliver it to.
    fn forward_press(&self, event: &NSEvent, button: Button) -> bool {
        let Some(root) = self.ivars().root.load() else {
            return false;
        };

        // Record the press before delivering it: the application may reenter
        // AppKit, and a release must always find its press.
        *self.ivars().forwarded.borrow_mut() = Some(Forwarded {
            root: root.clone(),
            button,
        });
        match button {
            Button::Primary => root.mouseDown(event),
            Button::Secondary => root.rightMouseDown(event),
        }
        true
    }

    fn forwarded_root(&self) -> Option<Retained<NSView>> {
        self.ivars()
            .forwarded
            .borrow()
            .as_ref()
            .map(|forwarded| forwarded.root.clone())
    }

    /// Complete a forwarded press whose real release AppKit's own tracking
    /// consumed, with a release where the pointer is now.
    fn forward_release(&self, press: &NSEvent) {
        let Some(Forwarded { root, button }) = self.ivars().forwarded.take() else {
            return;
        };

        let kind = match button {
            Button::Primary => NSEventType::LeftMouseUp,
            Button::Secondary => NSEventType::RightMouseUp,
        };
        let location = root.window().map_or_else(
            || press.locationInWindow(),
            |window| window.mouseLocationOutsideOfEventStream(),
        );
        let Some(release) =
            NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind,
                location,
                NSEvent::modifierFlags_class(),
                NSProcessInfo::processInfo().systemUptime(),
                press.windowNumber(),
                None,
                press.eventNumber(),
                press.clickCount(),
                0.0,
            )
        else {
            diagnostics::report(format_args!(
                "Could not rebuild the release of a native text field press"
            ));
            return;
        };

        match button {
            Button::Primary => root.mouseUp(&release),
            Button::Secondary => root.rightMouseUp(&release),
        }
    }
}

fn contains(rect: NSRect, point: NSPoint) -> bool {
    point.x >= rect.origin.x
        && point.x < rect.origin.x + rect.size.width
        && point.y >= rect.origin.y
        && point.y < rect.origin.y + rect.size.height
}
