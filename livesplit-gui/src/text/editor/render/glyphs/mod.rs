//! The field's text, selection, composition and caret, per editing engine.
//!
//! The portable engine edits the retained model, so this canvas paints the
//! glyphs, the selection behind them, the composition underline and the
//! caret. With native text editing every visible field has a native view that
//! draws all of that itself (see `platform::controls::text_editor`); painting any of it
//! here as well would show the text twice, so `native` paints nothing. The
//! chrome, label, placeholder and inline preview around the text are shared.
//!
//! The engines also shape the text's runs for layout: the portable engine
//! styles an active composition and a selection's matching foreground; with
//! native editing the paragraph only lays out the plain value.

#[cfg(native_text)]
mod native;
#[cfg(native_text)]
pub(crate) use native::{add_runs, draw_caret, draw_text};
#[cfg(not(native_text))]
mod portable;
#[cfg(all(test, not(native_text)))]
pub(crate) use portable::Runs;
#[cfg(not(native_text))]
pub(crate) use portable::{add_runs, draw_caret, draw_text};

use std::ops::Range;

/// Where an input-method composition sits in the displayed text, as the
/// engine shaped it. Layout places the caret within it.
pub(crate) struct Composition {
    /// The composed text, which replaces the selection.
    pub(crate) display: Option<Range<usize>>,
    /// An input-method cursor hint inside it. A native document selection
    /// supplies an ordinary display caret and needs no geometry override.
    pub(crate) cursor: Option<Range<usize>>,
}
