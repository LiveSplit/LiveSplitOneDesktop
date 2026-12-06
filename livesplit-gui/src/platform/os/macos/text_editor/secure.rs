//! The native password body: an `NSSecureTextField` for masked secret fields.
//!
//! AppKit's secure field gives passwords the platform behavior an NSTextView
//! cannot: bullet masking by the system, Secure Event Input while editing (no
//! other process can observe the keystrokes), and copy and cut disabled. It
//! edits through AppKit's shared secure field editor, so selection and marked
//! text are read from `currentEditor()` rather than from the control.
//!
//! The editing lease, pending value and widget commands are the same
//! [`Binding`] the NSTextView body uses; only the control differs. Revealed
//! secrets (the eye button) are plain text and use the NSTextView body.

use crate::{
    WakeHandle,
    platform::os::macos::text_editor::field::{Binding, value_of},
    text::editor::{
        editing::Token,
        native::{Edit, Keys},
    },
};
use objc2::{
    ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::{
    NSAccessibility, NSControl, NSControlTextEditingDelegate, NSFocusRingType, NSLineBreakMode,
    NSResponder, NSSecureTextField, NSTextField, NSTextFieldDelegate, NSTextInputClient,
    NSTextView, NSView,
};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSRange, NSRect, NSString};

define_class!(
    #[unsafe(super(NSSecureTextField, NSTextField, NSControl, NSView, NSResponder))]
    #[thread_kind = MainThreadOnly]
    #[name = "LiveSplitGuiPersistentSecureField"]
    #[ivars = Binding]
    pub(crate) struct SecureField;

    // SAFETY: NSSecureTextField implements the inherited protocol.
    unsafe impl NSObjectProtocol for SecureField {}

    // SAFETY: The field is its own delegate. The link is cleared on removal,
    // and AppKit calls these on the main thread with live arguments.
    unsafe impl NSControlTextEditingDelegate for SecureField {
        #[unsafe(method(controlTextDidChange:))]
        fn text_changed(&self, _notification: &NSNotification) {
            self.ivars().publish();
        }

        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn command(&self, _control: &NSControl, editor: &NSTextView, selector: Sel) -> bool {
            self.ivars().target().is_some()
                && !editor.hasMarkedText()
                && self.ivars().forward(self.mtm(), selector, || {
                    editor.selectedRange() == NSRange::new(editor.string().length(), 0)
                })
        }
    }

    // SAFETY: Only the inherited control-editing methods above are provided.
    unsafe impl NSTextFieldDelegate for SecureField {}

    impl SecureField {
        /// The field is its field editor's delegate, so selection changes in
        /// the masked text arrive here. Selection-only changes must reach the
        /// model too: revealing the secret swaps in an NSTextView seeded with
        /// the model's selection, and typing would otherwise replace a stale
        /// range.
        #[unsafe(method(textViewDidChangeSelection:))]
        fn selection_changed(&self, notification: &NSNotification) {
            if NSSecureTextField::class().responds_to(sel!(textViewDidChangeSelection:)) {
                // SAFETY: Forward to AppKit's own handling, with its signature,
                // where the superclass implements this delegate method.
                unsafe {
                    let _: () =
                        msg_send![super(self), textViewDidChangeSelection: notification];
                }
            }
            self.ivars().publish();
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_focus(&self) -> bool {
            // As for the NSTextView body: only a field with an editing lease
            // may take keyboard focus from the retained window.
            self.ivars().target().is_some()
        }
    }
);

impl SecureField {
    pub(crate) fn new(mtm: MainThreadMarker, wake: WakeHandle) -> Retained<Self> {
        // SAFETY: Initialize ivars before constructing the AppKit control.
        let field: Retained<Self> = unsafe {
            msg_send![
                super(Self::alloc(mtm).set_ivars(Binding::new(wake))),
                initWithFrame: NSRect::ZERO
            ]
        };
        // The retained chrome draws the box, border and focus outline.
        field.setBezeled(false);
        field.setBordered(false);
        field.setDrawsBackground(false);
        field.setFocusRingType(NSFocusRingType::None);
        field.setUsesSingleLineMode(true);
        field.setLineBreakMode(NSLineBreakMode::ByClipping);
        field.setEditable(false);
        field.setSelectable(false);
        // The retained widget publishes the accessible text field node.
        field.setAccessibilityElement(false);
        // SAFETY: AppKit keeps the delegate unretained. The field is its own
        // delegate, so it outlives every callback; `retire` clears the link.
        unsafe { field.setDelegate(Some(ProtocolObject::from_ref(&*field))) };
        field
    }

    /// AppKit's secure field editor while this field is being edited.
    fn editor(&self) -> Option<Retained<NSTextView>> {
        self.currentEditor()?.downcast::<NSTextView>().ok()
    }

    pub(crate) fn set_keys(&self, keys: Keys) {
        self.ivars().set_keys(keys);
    }

    pub(crate) fn target(&self) -> Option<Token> {
        self.ivars().target()
    }

    pub(crate) fn begin(&self, target: &Token) {
        self.ivars().begin(target);
        self.setSelectable(true);
        self.setEditable(true);
    }

    pub(crate) fn end(&self) {
        self.ivars().end();
        self.setEditable(false);
        self.setSelectable(false);
    }

    pub(crate) fn retire(&self) {
        // SAFETY: Clearing the unretained self-delegate before release.
        unsafe { self.setDelegate(None) };
    }

    /// Discard the undo history of the field editor that edits this field.
    pub(crate) fn clear_history(&self) {
        if let Some(manager) = self.editor().and_then(|editor| editor.undoManager()) {
            manager.removeAllActions();
        }
    }

    pub(crate) fn is_editing(&self) -> bool {
        self.currentEditor().is_some()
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

    pub(crate) fn has_marked_text(&self) -> bool {
        self.editor().is_some_and(|editor| editor.hasMarkedText())
    }

    pub(crate) fn unmark_text(&self) {
        if let Some(editor) = self.editor() {
            editor.unmarkText();
        }
    }

    /// Abandon a composition in the field editor; see
    /// `Field::cancel_composition`.
    pub(crate) fn cancel_composition(&self) {
        let Some(editor) = self.editor().filter(|editor| editor.hasMarkedText()) else {
            return;
        };
        if let Some(context) = editor.inputContext() {
            context.discardMarkedText();
        }
        editor.unmarkText();
        self.publish();
    }

    pub(crate) fn drain(&self) -> Option<Edit> {
        let text = self.stringValue();
        let selection = self
            .editor()
            .map_or(NSRange::new(text.length(), 0), |editor| {
                editor.selectedRange()
            });
        self.ivars()
            .drain(self.has_marked_text(), || value_of(&text, selection))
    }

    pub(crate) fn text(&self) -> Retained<NSString> {
        self.stringValue()
    }

    pub(crate) fn set_text(&self, text: &NSString) {
        self.setStringValue(text);
    }

    /// Replace `range` through the field editor while editing, so AppKit keeps
    /// its own undo and selection; otherwise set the control's value.
    pub(crate) fn replace(&self, text: &str, range: NSRange) {
        match self.editor() {
            // SAFETY: NSString is a supported value. The range is the UTF-16
            // range of the current buffer.
            Some(editor) => unsafe {
                editor.insertText_replacementRange(&NSString::from_str(text), range);
            },
            None => self.setStringValue(&NSString::from_str(text)),
        }
    }

    pub(crate) fn selected_range(&self) -> Option<NSRange> {
        self.editor().map(|editor| editor.selectedRange())
    }

    pub(crate) fn select(&self, range: NSRange) {
        if let Some(editor) = self.editor() {
            editor.setSelectedRange(range);
            editor.scrollRangeToVisible(range);
        }
    }
}
