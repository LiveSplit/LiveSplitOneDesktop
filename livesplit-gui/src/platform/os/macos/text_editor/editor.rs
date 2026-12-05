//! The AppKit control that shows and edits one field's text.
//!
//! Plain text (single-line and multi-line) uses the persistent NSTextView body
//! in a scroll view. Masked secrets use an `NSSecureTextField`. The host never
//! needs to know which: it mounts, lays out, leases and drains an `Editor`.
//! Revealing a secret changes the kind, which the host handles by remounting.

use crate::{
    WakeHandle,
    graphics::{Color, Rect, text::TextDirection},
    platform::os::macos::{
        text_editor::{
            field::{Field, LineExtent},
            secure::SecureField,
        },
        view::color,
    },
    text::editor::{
        TextInputCaret, TextInputSingleLineAlign,
        editing::Token,
        native::{Edit, Geometry, Keys, Value},
    },
};
use objc2::{MainThreadMarker, MainThreadOnly, Message, rc::Retained};
use objc2_app_kit::{
    NSBorderType, NSColor, NSFont, NSScrollView, NSTextAlignment, NSTextInputClient, NSView,
    NSWindow, NSWritingDirection,
};
use objc2_foundation::{NSArray, NSPoint, NSRange, NSRect, NSSize, NSString, NSValue};

/// Logical points between an `NSTextField`'s frame and its text. A borderless
/// text field cell draws (and its field editor edits) text inset by the line
/// fragment padding, so the frame starts this far before the retained text.
const SECURE_TEXT_INSET: f64 = 2.0;

pub(crate) enum Editor {
    Text {
        scroll: Retained<NSScrollView>,
        field: Retained<Field>,
        /// AppKit's own insertion indicator color (the accent-tinted system
        /// caret), restored whenever the field leaves its error state.
        caret: Retained<NSColor>,
    },
    Secure(Retained<SecureField>),
}

impl Editor {
    pub(crate) fn new(
        mtm: MainThreadMarker,
        wake: WakeHandle,
        secret: bool,
        keys: Keys,
        text: &str,
    ) -> Self {
        let text = NSString::from_str(text);
        if secret {
            let field = SecureField::new(mtm, wake);
            field.set_keys(keys);
            field.set_text(&text);
            return Self::Secure(field);
        }

        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), NSRect::ZERO);
        scroll.setBorderType(NSBorderType::NoBorder);
        scroll.setDrawsBackground(false);
        scroll.setAutomaticallyAdjustsContentInsets(false);
        scroll.setHasHorizontalScroller(false);
        scroll.setHasVerticalScroller(false);
        let field = Field::new(mtm, wake);
        field.set_keys(keys);
        field.setString(&text);
        scroll.setDocumentView(Some(&field));
        let caret = field.insertionPointColor();
        Self::Text {
            scroll,
            field,
            caret,
        }
    }

    /// The view to place in the clip.
    pub(crate) fn view(&self) -> &NSView {
        match self {
            Self::Text { scroll, .. } => scroll,
            Self::Secure(field) => field,
        }
    }

    /// The control that edits the text and interprets presses on the field.
    pub(crate) fn control(&self) -> Retained<NSView> {
        let control: &NSView = match self {
            Self::Text { field, .. } => field,
            Self::Secure(field) => field,
        };
        control.retain()
    }

    pub(crate) fn is_secure(&self) -> bool {
        matches!(self, Self::Secure(_))
    }

    pub(crate) fn set_keys(&self, keys: Keys) {
        match self {
            Self::Text { field, .. } => field.set_keys(keys),
            Self::Secure(field) => field.set_keys(keys),
        }
    }

    pub(crate) fn target(&self) -> Option<Token> {
        match self {
            Self::Text { field, .. } => field.target(),
            Self::Secure(field) => field.target(),
        }
    }

    pub(crate) fn begin(&self, target: &Token) {
        match self {
            Self::Text { field, .. } => field.begin(target),
            Self::Secure(field) => field.begin(target),
        }
    }

    pub(crate) fn end(&self) {
        match self {
            Self::Text { scroll, field, .. } => {
                field.end();
                let clip = scroll.contentView();
                clip.scrollToPoint(NSPoint::ZERO);
                scroll.reflectScrolledClipView(&clip);
            }
            Self::Secure(field) => field.end(),
        }
    }

    pub(crate) fn make_first_responder(&self, window: &NSWindow) -> bool {
        match self {
            Self::Text { field, .. } => window.makeFirstResponder(Some(field)),
            Self::Secure(field) => window.makeFirstResponder(Some(field)),
        }
    }

    /// Whether this control currently receives the window's key input. A
    /// secure field edits through AppKit's field editor, which is then the
    /// first responder in its place.
    pub(crate) fn is_first_responder(&self, window: &NSWindow) -> bool {
        match self {
            Self::Text { field, .. } => window.firstResponder().as_deref() == Some(&***field),
            Self::Secure(field) => field.is_editing(),
        }
    }

    pub(crate) fn has_marked_text(&self) -> bool {
        match self {
            Self::Text { field, .. } => field.hasMarkedText(),
            Self::Secure(field) => field.has_marked_text(),
        }
    }

    /// Commit an input-method composition and publish the result.
    pub(crate) fn finish_composition(&self) {
        match self {
            Self::Text { field, .. } => {
                field.unmarkText();
                field.publish();
            }
            Self::Secure(field) => {
                field.unmark_text();
                field.publish();
            }
        }
    }

    /// Abandon an input-method composition, for a value the application
    /// replaces: the input method forgets its state, the marked text is left
    /// for the caller to overwrite, and the change is published so the next
    /// drain reports the ended composition.
    pub(crate) fn cancel_composition(&self) {
        match self {
            Self::Text { field, .. } => field.cancel_composition(),
            Self::Secure(field) => field.cancel_composition(),
        }
    }

    pub(crate) fn pending(&self) -> bool {
        match self {
            Self::Text { field, .. } => field.pending(),
            Self::Secure(field) => field.pending(),
        }
    }

    /// Discard the native undo history, after the application replaced the
    /// field's value deliberately.
    pub(crate) fn clear_history(&self) {
        match self {
            Self::Text { field, .. } => field.clear_history(),
            Self::Secure(field) => field.clear_history(),
        }
    }

    pub(crate) fn has_uncommitted_value(&self) -> bool {
        match self {
            Self::Text { field, .. } => field.has_uncommitted_value(),
            Self::Secure(field) => field.has_uncommitted_value(),
        }
    }

    pub(crate) fn drain(&self) -> Option<Edit> {
        match self {
            Self::Text { field, .. } => field.drain(),
            Self::Secure(field) => field.drain(),
        }
    }

    pub(crate) fn retire(&self) {
        match self {
            Self::Text { field, .. } => field.retire(),
            Self::Secure(field) => field.retire(),
        }
    }

    pub(crate) fn text(&self) -> Retained<NSString> {
        match self {
            Self::Text { field, .. } => field.string(),
            Self::Secure(field) => field.text(),
        }
    }

    pub(crate) fn set_text(&self, text: &NSString) {
        match self {
            Self::Text { field, .. } => field.set_text(text),
            Self::Secure(field) => field.set_text(text),
        }
    }

    pub(crate) fn replace(&self, text: &str, range: NSRange) {
        match self {
            Self::Text { field, .. } => field.replace(text, range),
            Self::Secure(field) => field.replace(text, range),
        }
    }

    /// Avoid reapplying a projected selection unchanged: AppKit retains the
    /// active end, affinity and natural selection of the live control.
    pub(crate) fn select(&self, value: &Value) {
        let range = NSRange::new(value.selection.start, value.selection.len());
        match self {
            Self::Text { field, .. } => {
                if field.selectedRange() == range && field.additional_ranges() == value.additional {
                    return;
                }
                if value.additional.is_empty() {
                    field.setSelectedRange(range);
                } else {
                    let ranges: Vec<_> = std::iter::once(range)
                        .chain(
                            value
                                .additional
                                .iter()
                                .map(|r| NSRange::new(r.start, r.len())),
                        )
                        .map(|range| {
                            // SAFETY: NSValue copies the UTF-16 range; every range
                            // belongs to the text being seeded in this same update.
                            unsafe { NSValue::valueWithRange(range) }
                        })
                        .collect();
                    field.setSelectedRanges(&NSArray::from_retained_slice(&ranges));
                }
                field.scrollRangeToVisible(range);
            }
            Self::Secure(field) => {
                if field.selected_range().is_some_and(|old| old != range) {
                    field.select(range);
                }
            }
        }
    }

    pub(crate) fn set_font(&self, font: &NSFont) {
        match self {
            Self::Text { field, .. } => field.setFont(Some(font)),
            // A masked field shows only bullets, never the user's glyphs. The
            // bundled face's bullet is small and sits at mid x-height, which
            // looked shrunken and raised next to every other macOS password
            // field. The system font at the same size draws the standard
            // bullets and caret; layout reads its baseline back, so it still
            // sits on the retained baseline.
            Self::Secure(field) => {
                field.setFont(Some(&NSFont::systemFontOfSize(font.pointSize())));
            }
        }
    }

    /// Text in the caller's color. The caret stays AppKit's system caret, as
    /// in every other macOS text field, unless the caller asks for it in the
    /// text color (an error state, or a background the accent-tinted caret
    /// would vanish into).
    pub(crate) fn set_color(&self, value: Color, caret: TextInputCaret) {
        let foreground = color(value);
        match self {
            Self::Text {
                field,
                caret: system,
                ..
            } => {
                field.setTextColor(Some(&foreground));
                field.setInsertionPointColor(Some(match caret {
                    TextInputCaret::Platform => system,
                    TextInputCaret::Text => &foreground,
                }));
            }
            Self::Secure(field) => field.setTextColor(Some(&foreground)),
        }
    }

    pub(crate) fn set_alignment(&self, alignment: TextInputSingleLineAlign) {
        let alignment = match alignment {
            TextInputSingleLineAlign::Start => NSTextAlignment::Natural,
            TextInputSingleLineAlign::Center => NSTextAlignment::Center,
            TextInputSingleLineAlign::End => NSTextAlignment::Right,
        };
        match self {
            Self::Text { field, .. } => field.setAlignment(alignment),
            Self::Secure(field) => field.setAlignment(alignment),
        }
    }

    pub(crate) fn set_multiline(
        &self,
        multiline: bool,
        line_height: f32,
        direction: Option<TextDirection>,
    ) {
        // Secrets are always one line.
        if let Self::Text { field, .. } = self {
            field.set_multiline(
                multiline,
                line_height,
                match direction {
                    Some(TextDirection::RTL) => NSWritingDirection::RightToLeft,
                    Some(TextDirection::LTR) => NSWritingDirection::LeftToRight,
                    None => NSWritingDirection::Natural,
                },
            );
        }
    }

    /// Place the control inside the clip, whose origin is `visible`'s top-left.
    pub(crate) fn layout(&self, geometry: Geometry, visible: Rect, font: &NSFont) {
        match self {
            Self::Text { scroll, field, .. } if geometry.multiline => {
                layout_wrapping(scroll, field, geometry, visible);
            }
            Self::Text { scroll, field, .. } => {
                layout_line(scroll, field, geometry, visible, font);
            }
            Self::Secure(field) => layout_secure(field, geometry, visible),
        }
    }
}

/// One unwrapped line on the retained layout's baseline. The container may
/// extend with the draft without moving right-aligned text off its edge.
fn layout_line(
    scroll: &NSScrollView,
    field: &Field,
    geometry: Geometry,
    visible: Rect,
    font: &NSFont,
) {
    // Use the same geometry before and after focus, including native
    // glyph layout. Only the caret and selection depend on the lease.
    let width = f64::from(geometry.text.width());
    let height = f64::from(geometry.text.height());
    let baseline = f64::from(geometry.baseline - visible.top);
    // SAFETY: The NSTextView exclusively owns its TextKit layout manager.
    let native_baseline = unsafe { field.layoutManager() }.map_or_else(
        || font.ascender(),
        |layout| layout.defaultBaselineOffsetForFont(font),
    );
    scroll.setFrame(NSRect::new(
        NSPoint::new(
            f64::from(geometry.text.left - visible.left),
            baseline - native_baseline,
        ),
        NSSize::new(width, height),
    ));

    // The container follows the native text, composition included, as it
    // changes (see `Field::fit_line`).
    field.set_line_extent(Some(LineExtent {
        width,
        height,
        caret: f64::from(geometry.caret_width),
    }));
}

/// Wrapping paragraphs filling the field's text area from its top. The field
/// grows with its content, so the native view never needs to scroll.
///
/// Keep the view's native TextKit 2 layout here. Asking for an NSLayoutManager,
/// even just to read a metric, switches the view into TextKit 1 compatibility.
/// On a Mac with a left-to-right locale that can left-align every paragraph
/// in a mixed-direction field despite its natural alignment.
fn layout_wrapping(scroll: &NSScrollView, field: &Field, geometry: Geometry, visible: Rect) {
    field.set_line_extent(None);
    let width = f64::from(geometry.text.width());
    let height = f64::from(geometry.text.height());
    scroll.setFrame(NSRect::new(
        NSPoint::new(
            f64::from(geometry.text.left - visible.left),
            f64::from(geometry.text.top - visible.top),
        ),
        NSSize::new(width, height),
    ));
    field.setMinSize(NSSize::new(width, height));
    field.setMaxSize(NSSize::new(width, f64::MAX));
    // SAFETY: The NSTextView exclusively owns this TextKit container.
    if let Some(container) = unsafe { field.textContainer() } {
        container.setContainerSize(NSSize::new(width, f64::MAX));
    }
    field.setFrameSize(NSSize::new(width, height));
}

/// The secure field's own baseline on the retained one. The control computes
/// its height and baseline from its font, so both are read back, not derived.
fn layout_secure(field: &SecureField, geometry: Geometry, visible: Rect) {
    let height = field.intrinsicContentSize().height;
    let baseline = f64::from(geometry.baseline - visible.top);
    field.setFrame(NSRect::new(
        NSPoint::new(
            f64::from(geometry.text.left - visible.left) - SECURE_TEXT_INSET,
            baseline - field.firstBaselineOffsetFromTop(),
        ),
        NSSize::new(
            f64::from(geometry.text.width()) + SECURE_TEXT_INSET * 2.0,
            height,
        ),
    ));
}
