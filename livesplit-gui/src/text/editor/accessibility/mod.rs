//! Semantic text and geometry of retained field bodies. The editor supplies
//! displayed text and the last paint; the window provider consumes the resulting
//! tree. Platforms with native editing controls already own their text documents.
#[cfg(not(native_text))]
mod document;
#[cfg(not(native_text))]
pub(crate) use document::{DocumentOwner, EditorDocument};

#[cfg(native_text)]
#[derive(Default)]
pub(crate) struct EditorDocument {}

#[cfg(native_text)]
#[derive(Default)]
pub(crate) struct DocumentOwner {}

use crate::{
    AccessibilityBuilder,
    accessibility::FieldSource,
    graphics::Rect,
    text::editor::{TextInput, TextInputLayout},
};
use accesskit::{Node, NodeId, TextSelection};
use std::ops::Range;

/// The field's painted geometry is optional before its first frame. Its
/// semantic text and selection must be available as soon as it receives focus.
pub(crate) struct EditableField<'a> {
    pub(crate) input: &'a TextInput,
    pub(crate) document: &'a EditorDocument,
    pub(crate) layout: Option<&'a TextInputLayout>,
    pub(crate) viewport: Option<Rect>,
}

/// Presentation data for a platform that exports the custom editor as a text
/// document. Native controls may already expose their own document. The cache
/// belongs to the field body and is released with it.
pub(crate) trait FieldDocument: Default {
    /// Discard formerly public text when the owner becomes a private field.
    fn forget_text(&self) {}

    fn painted(&mut self, _owner: &DocumentOwner, _revision: u64) {}

    /// Existing platform adapters address the field directly. A platform
    /// publishing child runs resolves those run-local character positions
    /// against its last document before applying the selection. Both paths
    /// return UTF-8 bytes for public text and UTF-16 mask units for passwords,
    /// the units accepted by TextInput::set_accessibility_selection.
    fn selection(
        &self,
        _input: &TextInput,
        _target: NodeId,
        selection: &TextSelection,
    ) -> Option<(usize, usize)> {
        Some((
            selection.anchor.character_index,
            selection.focus.character_index,
        ))
    }

    fn append(
        &self,
        _builder: &mut AccessibilityBuilder,
        _path: &mut Vec<usize>,
        _field: &mut Node,
        _input: &TextInput,
        _layout: Option<&TextInputLayout>,
        _viewport: Option<Rect>,
    ) {
    }
}

#[cfg(native_text)]
impl FieldDocument for EditorDocument {}

impl FieldSource for EditableField<'_> {
    fn append(
        self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        field: &mut Node,
    ) -> Option<(Range<usize>, String)> {
        if self.input.is_secret() && !(builder.masked_text && self.input.is_secret_masked()) {
            self.document.forget_text();
            return None;
        }
        self.document
            .append(builder, path, field, self.input, self.layout, self.viewport);
        // A private composition never enters a text-edit event, even when UIA
        // can read the committed mask to locate its insertion point.
        if self.input.is_secret() || !builder.marked_text {
            return None;
        }
        let mark = self.input.composing_text()?;
        let start = self.input.text()[..self.input.selection_range().start]
            .encode_utf16()
            .count();
        Some((start..start + mark.encode_utf16().count(), mark.to_owned()))
    }
}
