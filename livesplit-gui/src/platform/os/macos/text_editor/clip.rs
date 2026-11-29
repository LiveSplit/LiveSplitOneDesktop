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

use crate::{
    diagnostics,
    platform::os::macos::text_editor::field::Field,
    text::editor::native::{Activity, Edit, EditTarget},
};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
    rc::{Retained, Weak},
    runtime::ProtocolObject,
};
use objc2_app_kit::{
    NSBezierPath, NSControl, NSDragOperation, NSDraggingDestination, NSDraggingInfo, NSEvent,
    NSEventModifierFlags, NSEventType, NSMenu, NSPasteboardTypeString, NSTextInputClient,
    NSTextView, NSView,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSPoint, NSProcessInfo, NSRange, NSRect};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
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
    status: Cell<Option<NSRect>>,
    forwarded: RefCell<Option<Forwarded>>,
    drop_caret: Cell<Option<NSRect>>,
    drag_edits: Rc<RefCell<VecDeque<Edit>>>,
}

impl State {
    fn accepts_pointer(&self, point: NSPoint) -> bool {
        contains(self.pointer.get(), point)
            && !self.status.get().is_some_and(|rect| contains(rect, point))
    }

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

    // SAFETY: AppKit calls destinations on the main thread. Only an idle
    // field registers the clip; a focused NSTextView handles its own drags,
    // including moving its selection and Option-dragging to copy.
    unsafe impl NSDraggingDestination for Clip {
        #[unsafe(method(draggingEntered:))]
        fn drag_entered(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            self.track_drop(sender)
        }

        #[unsafe(method(draggingUpdated:))]
        fn drag_updated(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            self.track_drop(sender)
        }

        #[unsafe(method(prepareForDragOperation:))]
        fn prepare_drop(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            !self.drop_operation(sender).is_empty()
        }

        #[unsafe(method(performDragOperation:))]
        fn perform_drop(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            self.retain().insert_drop(sender)
        }

        #[unsafe(method(draggingExited:))]
        fn drag_exited(&self, _sender: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            self.set_drop_caret(None);
        }
    }

    impl Clip {
        #[unsafe(method(drawRect:))]
        fn draw_clip(&self, _dirty: NSRect) {
            if let Some(caret) = self.ivars().drop_caret.get()
                && let Some(editor) = self.ivars().editor.downcast_ref::<NSTextView>()
            {
                editor.insertionPointColor().setFill();
                NSBezierPath::fillRect(caret);
            }
        }

        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }

        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            // AppKit passes the point in the superview's coordinates, the
            // same space as the pointer area.
            if !self.ivars().accepts_pointer(point) {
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
        drag_edits: Rc<RefCell<VecDeque<Edit>>>,
    ) -> Retained<Self> {
        let state = State {
            root: Weak::new(root),
            activity,
            editor,
            pointer: Cell::new(NSRect::ZERO),
            status: Cell::new(None),
            forwarded: RefCell::new(None),
            drop_caret: Cell::default(),
            drag_edits,
        };
        // SAFETY: Install the state before the UI-thread initializer.
        let clip: Retained<Self> = unsafe {
            msg_send![super(Self::alloc(mtm).set_ivars(state)), initWithFrame: NSRect::ZERO]
        };
        clip.setClipsToBounds(true);
        clip.accept_idle_drops(true);
        clip
    }

    /// The native editor registers itself while focused. The clip accepts a
    /// plain-text drop when the field is still idle and has no editing lease.
    pub(crate) fn accept_idle_drops(&self, idle: bool) {
        if idle {
            // SAFETY: AppKit exports this immutable pasteboard type.
            self.registerForDraggedTypes(&NSArray::from_slice(&[unsafe {
                NSPasteboardTypeString
            }]));
        } else {
            self.set_drop_caret(None);
            self.unregisterDraggedTypes();
        }
    }

    fn drop_operation(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
        let Some(root) = self.ivars().root.load() else {
            return NSDragOperation::None;
        };
        let point = root.convertPoint_fromView(sender.draggingLocation(), None);
        if !self.ivars().accepts_pointer(point) {
            return NSDragOperation::None;
        }
        let allowed = sender.draggingSourceOperationMask();
        // NSTextView offers Generic for an edit it delegates to the local
        // destination. Option explicitly exports a copy even within the editor.
        if allowed.contains(NSDragOperation::Generic)
            && !NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Option)
            && self.local_source(sender).is_some()
        {
            return NSDragOperation::Generic;
        }
        [NSDragOperation::Copy, NSDragOperation::Move]
            .into_iter()
            .find(|op| allowed.contains(*op))
            .unwrap_or(NSDragOperation::None)
    }

    fn local_source(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> Option<Retained<Field>> {
        let field = sender.draggingSource()?.downcast::<Field>().ok()?;
        (field.window()? == self.window()? && field.target().is_some() && !field.hasMarkedText())
            .then_some(field)
    }

    fn set_drop_caret(&self, caret: Option<NSRect>) {
        let previous = self.ivars().drop_caret.replace(caret);
        if previous != caret {
            for rect in [previous, caret].into_iter().flatten() {
                self.setNeedsDisplayInRect(rect);
            }
        }
    }

    fn track_drop(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
        let operation = self.drop_operation(sender);
        let caret = self
            .ivars()
            .editor
            .downcast_ref::<NSTextView>()
            .and_then(|editor| {
                if operation.is_empty() {
                    return None;
                }
                let location = editor.convertPoint_fromView(sender.draggingLocation(), None);
                let index = editor.characterIndexForInsertionAtPoint(location);
                // SAFETY: AppKit accepts null when the caller does not need the actual range.
                let screen = unsafe {
                    editor.firstRectForCharacterRange_actualRange(
                        NSRange::new(index, 0),
                        std::ptr::null_mut(),
                    )
                };
                let mut rect =
                    self.convertRect_fromView(self.window()?.convertRectFromScreen(screen), None);
                // A collapsed text range can have zero width. The caret occupies
                // one AppKit point, just like NSTextView's insertion indicator.
                rect.size.width = 1.;
                Some(rect)
            });
        self.set_drop_caret(caret);
        operation
    }

    fn insert_drop(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
        self.set_drop_caret(None);

        let location = sender.draggingLocation();
        let Some(window) = self.window() else {
            return false;
        };
        let operation = self.drop_operation(sender);
        if operation.is_empty() {
            return false;
        }
        // Taking focus clears the source view's lease and selection. Keep an
        // owned snapshot only for the release, and recheck it after insertion.
        let moving = if operation == NSDragOperation::Generic {
            let Some(field) = self.local_source(sender) else {
                return false;
            };
            let Some(parent) = field
                .enclosingScrollView()
                // SAFETY: Both the live field and its containing scroll view
                // are retained on AppKit's main thread during this lookup.
                .and_then(|scroll| unsafe { scroll.superview() })
                .and_then(|view| view.downcast::<Clip>().ok())
            else {
                return false;
            };
            let range = field.selectedRange();
            let value = field.string();
            // SAFETY: AppKit exports this immutable pasteboard type.
            let dragged = sender
                .draggingPasteboard()
                .stringForType(unsafe { NSPasteboardTypeString });
            if range.length == 0
                || range.end() > value.length()
                || dragged.as_deref() != Some(&*value.substringWithRange(range))
            {
                return false;
            }
            Some((
                field,
                Rc::downgrade(&parent.ivars().activity),
                value.to_string(),
                range,
            ))
        } else {
            None
        };
        // Route the drop through the ordinary hit test so a blocked field
        // cannot receive text. AppKit may call us in a background application.
        // Its window can select a first responder without becoming key.
        let Some(press) =
            NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                NSEventType::LeftMouseDown,
                location,
                NSEvent::modifierFlags_class(),
                NSProcessInfo::processInfo().systemUptime(),
                window.windowNumber(),
                None,
                0,
                1,
                0.0,
            )
        else {
            return false;
        };
        Activity::request_drop(&self.ivars().activity, || {
            if self.forward_press(&press, Button::Primary) {
                self.forward_release(&press);
            }
        });
        if !self.ivars().editing() {
            return false;
        }
        let interpreter = self.ivars().interpreter();
        let Some(editor) = interpreter.downcast_ref::<NSTextView>() else {
            return false;
        };
        let point = editor.convertPoint_fromView(location, None);
        let index = editor.characterIndexForInsertionAtPoint(point);
        editor.setSelectedRange(NSRange::new(index, 0));
        // The real editor owns normalization, undo registration, selection
        // and publication of the edit, just as it does for a focused drop.
        // SAFETY: AppKit exports this immutable pasteboard type.
        let inserted = editor
            .readSelectionFromPasteboard_type(&sender.draggingPasteboard(), unsafe {
                NSPasteboardTypeString
            });
        if inserted
            && let Some((source, body, before, range)) = moving
            && let Some(value) = source.remove_dragged_text(&before, range)
        {
            self.ivars().drag_edits.borrow_mut().push_back(Edit {
                target: EditTarget::DragSource { body, before },
                value: Some(value),
                command: None,
                composing: false,
                composition_changed: false,
            });
        }
        inserted
    }

    /// Where presses belong to the field, in the superview's coordinates.
    pub(crate) fn set_pointer(&self, pointer: NSRect, status: Option<NSRect>) {
        self.ivars().pointer.set(pointer);
        self.ivars().status.set(status);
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
