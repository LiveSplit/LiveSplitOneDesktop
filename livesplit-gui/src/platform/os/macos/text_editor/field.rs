//! One AppKit text system for a retained field's value and editing.
//!
//! The view keeps the same text storage and container through focus changes.
//! Callbacks publish committed changes and commands on the owning UI thread.

use crate::{
    WakeHandle,
    text::{
        editing::bindings::standard_edit_command,
        editor::{
            EditCommand,
            editing::Token,
            native::{Command, Edit, EditTarget, Keys, Value, completion_movement},
            normalize_paste_text,
        },
    },
};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSAttributedStringNSStringDrawing, NSDragOperation,
    NSDraggingContext, NSDraggingInfo, NSDraggingSession, NSEventType, NSMenuItem,
    NSMenuItemValidation, NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSPasteboard,
    NSPasteboardTypeString, NSTextDelegate, NSTextInputClient, NSTextView, NSTextViewDelegate,
    NSWritingDirection,
};
use objc2_foundation::{
    NSArray, NSNotFound, NSNotification, NSObjectProtocol, NSRange, NSRect, NSSize, NSString,
    NSUndoManager, NSValue,
};
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::VecDeque,
    ops::Range,
};

/// The editing lease and pending output of one native field, independent of
/// which AppKit control edits it. The NSTextView body and the secure password
/// field share it, so focus tokens, commands and wake-ups behave identically.
pub(crate) struct Binding {
    wake: WakeHandle,
    target: RefCell<Option<Token>>,
    dirty: Cell<bool>,
    commands: RefCell<VecDeque<Command>>,
    keys: Cell<Keys>,
    multiline: Cell<bool>,
    history: OnceCell<Retained<NSUndoManager>>,
    // The single-line body's visible extent, for fitting the text container
    // to the native text (see `Field::fit_line`). None for a multi-line body
    // and for the secure field, which lays itself out.
    line: Cell<Option<LineExtent>>,
}

/// The visible size of a single-line native body and the room the caret
/// needs past its last glyph, in AppKit points.
#[derive(Clone, Copy)]
pub(crate) struct LineExtent {
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) caret: f64,
}

define_class!(
    #[unsafe(super(NSTextView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LiveSplitGuiPersistentTextView"]
    #[ivars = Binding]
    pub(crate) struct Field;

    // SAFETY: NSTextView implements these inherited protocols on the main thread.
    unsafe impl NSObjectProtocol for Field {}
    unsafe impl NSTextDelegate for Field {}

    // SAFETY: The view is its own delegate. The weak link is cleared on removal.
    unsafe impl NSTextViewDelegate for Field {
        #[unsafe(method(textViewDidChangeSelection:))]
        fn selection_changed(&self, _notification: &NSNotification) {
            self.publish();
        }
    }

    // SAFETY: AppKit's validation signature and retained receiver match the
    // superclass contract. The field owns its own AppKit undo manager.
    unsafe impl NSMenuItemValidation for Field {
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            let field: Retained<Self> = self.into();
            let item: Retained<NSMenuItem> = item.into();
            match item.action() {
                Some(selector) if selector == sel!(undo:) => field.can_restore(false),
                Some(selector) if selector == sel!(redo:) => field.can_restore(true),
                // SAFETY: AppKit validates standard text actions on NSTextView.
                _ => unsafe { msg_send![super(&*field), validateMenuItem: &*item] },
            }
        }
    }

    impl Field {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn drag_operations(
            &self,
            session: &NSDraggingSession,
            context: NSDraggingContext,
        ) -> NSDragOperation {
            // SAFETY: Forward AppKit's live session and context to NSTextView.
            let native: NSDragOperation = unsafe {
                msg_send![
                    super(self),
                    draggingSession: session,
                    sourceOperationMaskForDraggingContext: context
                ]
            };
            if context == NSDraggingContext::OutsideApplication {
                native & NSDragOperation::Copy
            } else {
                native
            }
        }

        #[unsafe(method(dragOperationForDraggingInfo:type:))]
        fn drop_operation(
            &self,
            sender: &ProtocolObject<dyn NSDraggingInfo>,
            kind: &NSString,
        ) -> NSDragOperation {
            // SAFETY: Preserve NSTextView's validation, including rejection
            // inside its own selection and the native Option-copy modifier.
            let native: NSDragOperation = unsafe {
                msg_send![super(self), dragOperationForDraggingInfo: sender, type: kind]
            };
            if !native.is_empty()
                && let Some(source) = sender
                    .draggingSource()
                    .and_then(|view| view.downcast::<Field>().ok())
                && source.window() != self.window()
            {
                return sender.draggingSourceOperationMask() & NSDragOperation::Copy;
            }
            native
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_focus(&self) -> bool {
            self.target().is_some()
        }

        #[unsafe(method_id(undoManager))]
        fn native_undo_manager(&self) -> Retained<NSUndoManager> {
            self.ivars().history.get_or_init(|| NSUndoManager::new(self.mtm())).clone()
        }

        #[unsafe(method(undo:))]
        fn undo(&self, _sender: Option<&AnyObject>) {
            self.restore(false);
        }

        #[unsafe(method(redo:))]
        fn redo(&self, _sender: Option<&AnyObject>) {
            self.restore(true);
        }

        #[unsafe(method(doCommandBySelector:))]
        fn command(&self, selector: Sel) {
            let receiver: Retained<Self> = self.into();
            if receiver.target().is_none() {
                return;
            }
            if !receiver.hasMarkedText() && receiver.forward(selector) {
                return;
            }
            // SAFETY: The responder is retained through AppKit's normal text
            // interpretation. The IME gets its selectors during composition.
            unsafe { let _: () = msg_send![super(&*receiver), doCommandBySelector: selector]; }
        }

        #[unsafe(method(didChangeText))]
        fn did_change(&self) {
            let receiver: Retained<Self> = self.into();
            // SAFETY: Preserve native editing notifications and accessibility.
            unsafe { let _: () = msg_send![super(&*receiver), didChangeText]; }
            receiver.fit_line();
            receiver.publish();
        }

        // Marked text is in the text storage but never in the model, so the
        // line is refitted to it here as well.
        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
        fn set_marked_text(&self, text: &AnyObject, selected: NSRange, replacement: NSRange) {
            let receiver: Retained<Self> = self.into();
            // SAFETY: Forward to NSTextView's input client implementation with
            // the protocol's signature; the arguments are AppKit's own.
            unsafe {
                let _: () = msg_send![
                    super(&*receiver),
                    setMarkedText: text,
                    selectedRange: selected,
                    replacementRange: replacement
                ];
            }
            receiver.fit_line();
            // Starting, changing or clearing a composition changes what the
            // widget presents (placeholder, suggestion preview) even when
            // AppKit reports no text change for it.
            receiver.publish();
        }

        #[unsafe(method(readSelectionFromPasteboard:type:))]
        fn read_pasteboard(&self, pasteboard: &NSPasteboard, _kind: &NSString) -> bool {
            let receiver: Retained<Self> = self.into();
            if receiver.target().is_none() {
                return false.into();
            }
            // SAFETY: AppKit exports this immutable pasteboard identifier.
            let Some(text) = pasteboard.stringForType(unsafe { NSPasteboardTypeString }) else {
                return false.into();
            };
            let text = normalize_paste_text(&text.to_string(), receiver.ivars().multiline.get());
            if text.is_empty() {
                return false.into();
            }
            // NSServices and drag import use the field's own line policy, as Paste.
            receiver.replace(&text, NSRange::new(NSNotFound as usize, 0));
            true
        }
    }
);

impl Binding {
    pub(crate) fn new(wake: WakeHandle) -> Self {
        Self {
            wake,
            target: RefCell::default(),
            dirty: Cell::new(false),
            commands: RefCell::default(),
            keys: Cell::new(Keys::default()),
            multiline: Cell::new(false),
            history: OnceCell::new(),
            line: Cell::new(None),
        }
    }

    pub(crate) fn set_keys(&self, keys: Keys) {
        self.keys.set(keys);
    }

    pub(crate) fn target(&self) -> Option<Token> {
        self.target.borrow().clone().filter(Token::is_live)
    }

    pub(crate) fn begin(&self, target: &Token) {
        self.target.replace(Some(target.clone()));
    }

    pub(crate) fn end(&self) {
        self.target.take();
        self.dirty.set(false);
        self.commands.borrow_mut().clear();
    }

    pub(crate) fn pending(&self) -> bool {
        self.dirty.get() || !self.commands.borrow().is_empty()
    }

    pub(crate) fn has_uncommitted_value(&self) -> bool {
        self.dirty.get()
    }

    /// Mark the value changed and wake the runner once until it drains.
    pub(crate) fn publish(&self) {
        if self.target().is_some() && !self.dirty.replace(true) {
            self.wake.wake();
        }
    }

    /// The next pending output: whether the value changed, and one command.
    /// `value` reads the control's current text and selection when needed.
    pub(crate) fn drain(&self, marked: bool, value: impl FnOnce() -> Value) -> Option<Edit> {
        let dirty = self.dirty.replace(false);
        let command = self.commands.borrow_mut().pop_front();
        if !dirty && command.is_none() {
            return None;
        }
        let target = self.target()?;
        Some(Edit {
            target: EditTarget::Focus(target),
            value: (dirty && !marked).then(value),
            command,
            composing: dirty && marked,
            composition_changed: false,
        })
    }

    /// Hand a standard editing selector to the widget when it owns that
    /// command (focus traversal, submission, suggestion navigation). Returns
    /// whether it was consumed; otherwise AppKit performs it natively.
    /// `at_end` reports whether the caret sits at the end of the text, the only
    /// place where completion movement may enter an inline preview.
    pub(crate) fn forward(
        &self,
        mtm: MainThreadMarker,
        selector: Sel,
        at_end: impl FnOnce() -> bool,
    ) -> bool {
        let Some(command) = selector
            .name()
            .to_str()
            .ok()
            .and_then(standard_edit_command)
        else {
            return false;
        };
        if matches!(
            command,
            EditCommand::InsertLineBreak | EditCommand::InsertNewline
        ) && self.multiline.get()
        {
            // A multi-line field inserts its own line breaks natively.
            return false;
        }
        if matches!(command, EditCommand::InsertLineBreak) {
            return true;
        }
        if !self.keys.get().widget_command(command) {
            return false;
        }

        // Completion may only enter the preview at the real end.
        if completion_movement(command).is_some() && !at_end() {
            return false;
        }
        let repeat = NSApplication::sharedApplication(mtm)
            .currentEvent()
            .is_some_and(|event| event.r#type() == NSEventType::KeyDown && event.isARepeat());
        self.commands.borrow_mut().push_back(Command {
            edit: command,
            repeat,
        });
        self.publish();
        true
    }
}

impl Field {
    /// Complete a move after the destination has inserted and taken focus.
    /// Using the source's own text system keeps deletion in its undo history.
    pub(crate) fn remove_dragged_text(
        &self,
        before: &str,
        ranges: &NSArray<NSValue>,
    ) -> Option<Value> {
        if self.target().is_some() || self.string().to_string() != before {
            return None;
        }
        // The range snapshot and the verified source string come from the
        // same native editor before the destination took focus. Let TextKit
        // delete all visual fragments as one undoable user action.
        self.setEditable(true);
        self.setSelectedRanges(ranges);
        self.breakUndoCoalescing();
        // SAFETY: A nil sender is valid for NSText's standard Delete action.
        unsafe { self.delete(None) };
        self.breakUndoCoalescing();
        let value = self.value();
        self.setEditable(false);
        self.setSelectable(false);
        (value.text != before).then_some(value)
    }

    /// Revalidate the drag payload before transferring focus. For a natural
    /// bidi selection, AppKit defines how the pieces are serialized. Ask it
    /// only on release and use a private pasteboard so Copy stays untouched.
    pub(crate) fn dragged_ranges(&self, dragged: &NSString) -> Option<Retained<NSArray<NSValue>>> {
        let ranges = self.selectedRanges();
        let range = self.selectedRange();
        if ranges.len() == 1 {
            let value = self.string();
            return (range.length > 0
                && range.end() <= value.length()
                && *value.substringWithRange(range) == *dragged)
                .then_some(ranges);
        }
        if ranges.is_empty() {
            return None;
        }
        let board = NSPasteboard::pasteboardWithUniqueName();
        // SAFETY: AppKit exports the plain text type. releaseGlobally ends
        // only this private board's registration after its contents are read.
        let matches = unsafe {
            let kind = NSPasteboardTypeString;
            // TextKit's natural selection can span disjoint ranges. It
            // exports their combined string using the view's advertised
            // types; requesting only NSPasteboardTypeString can fail.
            let matches = self
                .writeSelectionToPasteboard_types(&board, &self.writablePasteboardTypes())
                && board.stringForType(kind).as_deref() == Some(dragged);
            let _: () = msg_send![&*board, releaseGlobally];
            matches
        };
        matches.then_some(ranges)
    }

    pub(crate) fn new(mtm: MainThreadMarker, wake: WakeHandle) -> Retained<Self> {
        let binding = Binding::new(wake);
        // SAFETY: Initialize ivars before constructing the AppKit text system.
        let field: Retained<Self> = unsafe {
            msg_send![super(Self::alloc(mtm).set_ivars(binding)), initWithFrame: NSRect::ZERO]
        };
        field.setRichText(false);
        field.setImportsGraphics(false);
        field.setFieldEditor(true);
        field.setDrawsBackground(false);
        field.setHorizontallyResizable(true);
        field.setVerticallyResizable(false);
        field.setTextContainerInset(NSSize::ZERO);
        field.setEditable(false);
        field.setSelectable(false);
        field.setAccessibilityElement(false);
        // These fields hold literal names, paths and times.
        field.setSmartInsertDeleteEnabled(false);
        field.setAutomaticQuoteSubstitutionEnabled(false);
        field.setAutomaticDashSubstitutionEnabled(false);
        field.setAutomaticTextReplacementEnabled(false);
        field.setAutomaticSpellingCorrectionEnabled(false);
        field.setContinuousSpellCheckingEnabled(false);
        field.setGrammarCheckingEnabled(false);
        field.setAutomaticLinkDetectionEnabled(false);
        field.setAutomaticDataDetectionEnabled(false);
        field.setAutomaticTextCompletionEnabled(false);
        // SAFETY: The detached view exclusively owns its text container and
        // remains alive while its delegate points to itself.
        unsafe {
            if let Some(container) = field.textContainer() {
                container.setWidthTracksTextView(false);
                container.setLineFragmentPadding(0.0);
            }
            field.setDelegate(Some(ProtocolObject::from_ref(&*field)));
        }
        field
    }

    pub(crate) fn set_keys(&self, keys: Keys) {
        self.ivars().set_keys(keys);
    }

    /// Size a single-line body: `extent` is its visible size, or None for a
    /// wrapping body that the caller sizes itself.
    pub(crate) fn set_line_extent(&self, extent: Option<LineExtent>) {
        self.ivars().line.set(extent);
        self.fit_line();
    }

    /// Fit the single-line container to the native text, including marked
    /// text, so composing past the committed text never wraps into a line the
    /// clip hides. The container stays exactly as wide as the text plus the
    /// caret, and at least the visible width, rather than unbounded: an
    /// unbounded container would put right-aligned text at an endless edge.
    fn fit_line(&self) {
        let Some(line) = self.ivars().line.get() else {
            return;
        };
        // SAFETY: The view exclusively owns its text storage and container.
        let text_width = unsafe { self.textStorage() }.map_or(0.0, |storage| storage.size().width);
        let extent = line.width.max(text_width + line.caret);
        self.setMinSize(NSSize::new(line.width, line.height));
        self.setMaxSize(NSSize::new(extent, line.height));
        // SAFETY: The view exclusively owns this TextKit container.
        if let Some(container) = unsafe { self.textContainer() } {
            container.setContainerSize(NSSize::new(extent, f64::MAX));
        }
        self.setFrameSize(NSSize::new(extent, line.height));
    }

    /// Switch between one unwrapped line and wrapping paragraphs.
    ///
    /// A single-line field is a field editor: Return ends editing and the text
    /// grows horizontally. A multi-line field inserts newlines itself and wraps
    /// at its width. Its lines use the retained layout's fixed line height, so
    /// the field the retained layout sized holds exactly as many native lines.
    pub(crate) fn set_multiline(
        &self,
        multiline: bool,
        line_height: f32,
        direction: NSWritingDirection,
    ) {
        self.ivars().multiline.set(multiline);
        self.setFieldEditor(!multiline);
        self.setHorizontallyResizable(!multiline);
        self.setVerticallyResizable(multiline);
        // SAFETY: The view exclusively owns its text container and storage.
        unsafe {
            if let Some(container) = self.textContainer() {
                container.setWidthTracksTextView(multiline);
            }
        }

        let style = NSMutableParagraphStyle::new();
        // The style replaces every paragraph's attributes, including the
        // field's alignment (centered color channels, right-aligned times).
        style.setAlignment(self.alignment());
        style.setBaseWritingDirection(direction);
        if multiline {
            let line_height = f64::from(line_height);
            style.setMinimumLineHeight(line_height);
            style.setMaximumLineHeight(line_height);
        }
        self.setDefaultParagraphStyle(Some(&style));
        // SAFETY: The attribute name is AppKit's exported constant, the range
        // spans the current storage, and the storage belongs to this view.
        unsafe {
            if let Some(storage) = self.textStorage() {
                storage.addAttribute_value_range(
                    NSParagraphStyleAttributeName,
                    &style,
                    NSRange::new(0, storage.length()),
                );
            }
        }
    }

    /// NSTextView retains its native selection affinity. Keep all its ranges
    /// when projecting the value so the same selection survives remounting.
    pub(crate) fn additional_ranges(&self) -> Vec<Range<usize>> {
        self.selectedRanges()
            .iter()
            .skip(1)
            .map(|value| {
                // SAFETY: NSTextView documents selectedRanges as NSValues containing NSRange.
                let range = unsafe { value.rangeValue() };
                range.location..range.location.saturating_add(range.length)
            })
            .collect()
    }

    fn value(&self) -> Value {
        let mut value = value_of(&self.string(), self.selectedRange());
        value.additional = self.additional_ranges();
        value
    }

    pub(crate) fn target(&self) -> Option<Token> {
        self.ivars().target()
    }

    pub(crate) fn begin(&self, target: &Token) {
        self.ivars().begin(target);
        self.setSelectable(true);
        self.setEditable(true);
        self.setAllowsUndo(true);
    }

    pub(crate) fn end(&self) {
        self.ivars().end();
        self.breakUndoCoalescing();
        self.setSelectedRange(NSRange::new(0, 0));
        self.setEditable(false);
        self.setSelectable(false);
    }

    pub(crate) fn retire(&self) {
        self.clear_history();
        self.setDelegate(None);
    }

    /// Discard this field's own undo history.
    pub(crate) fn clear_history(&self) {
        if let Some(manager) = self.ivars().history.get() {
            manager.removeAllActions();
        }
        self.breakUndoCoalescing();
    }

    pub(crate) fn pending(&self) -> bool {
        self.ivars().pending()
    }

    pub(crate) fn has_uncommitted_value(&self) -> bool {
        self.ivars().has_uncommitted_value()
    }

    pub(crate) fn publish(&self) {
        self.ivars().publish();
    }

    pub(crate) fn drain(&self) -> Option<Edit> {
        self.ivars().drain(self.hasMarkedText(), || self.value())
    }

    /// Replace the whole text without editing it. `setString:` sends no text
    /// change notification, so the single-line container is refitted here;
    /// otherwise a longer value in an unfocused field would wrap into lines
    /// the clip hides until the next edit.
    pub(crate) fn set_text(&self, text: &NSString) {
        self.setString(text);
        self.fit_line();
    }

    /// Abandon a composition: the input context discards its state first, so
    /// the input method does not continue composing into replaced text.
    pub(crate) fn cancel_composition(&self) {
        if !self.hasMarkedText() {
            return;
        }
        if let Some(context) = self.inputContext() {
            context.discardMarkedText();
        }
        self.unmarkText();
        self.publish();
    }

    pub(crate) fn replace(&self, text: &str, range: NSRange) {
        self.breakUndoCoalescing();
        // SAFETY: NSString is a supported value. Callers use either the native
        // selection sentinel or the UTF-16 range of the current buffer.
        unsafe { self.insertText_replacementRange(&NSString::from_str(text), range) };
        self.breakUndoCoalescing();
    }

    fn forward(&self, selector: Sel) -> bool {
        self.ivars().forward(self.mtm(), selector, || {
            self.selectedRange() == NSRange::new(self.string().length(), 0)
        })
    }

    fn can_restore(&self, redo: bool) -> bool {
        self.target().is_some()
            && !self.hasMarkedText()
            && self
                .ivars()
                .history
                .get()
                .is_some_and(|undo| if redo { undo.canRedo() } else { undo.canUndo() })
    }

    fn restore(&self, redo: bool) {
        let field: Retained<Self> = self.into();
        if !field.can_restore(redo) {
            return;
        }
        if let Some(undo) = field.ivars().history.get().cloned() {
            if redo {
                undo.redo();
            } else {
                undo.undo();
            }
            field.publish();
        }
    }
}

/// A control's committed text and its UTF-16 selection.
pub(crate) fn value_of(text: &NSString, range: NSRange) -> Value {
    Value {
        text: text.to_string(),
        selection: range.location..range.location.saturating_add(range.length),
        additional: Vec::new(),
    }
}
