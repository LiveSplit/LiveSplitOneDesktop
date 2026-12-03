//! The accessibility contract between the UI-thread runner and a native window.
//!
//! Widgets describe controls using the AccessKit tree and action vocabulary.
//! The selected backend owns the native provider, its coordinate system and
//! its service callbacks. Callbacks can arrive on another thread and only
//! enqueue requests. The runner owns widget access and popup action routing.

use crate::{
    AccessibilityBuilder, GuiResult,
    accessibility::{Composition, DocumentOptions},
    graphics::Rect,
    platform::backend::{NativeWindow, accessibility::Adapter},
};
use accesskit::{ActionRequest, TreeUpdate};
use std::sync::Arc;

/// Requests from one window's provider, delivered in order to the UI thread.
#[derive(Debug, PartialEq)]
pub(crate) enum Request {
    Active(bool),
    Action(ActionRequest),
}

pub(crate) type RequestSink = Arc<dyn Fn(Request) + Send + Sync>;

/// Attach before the window is shown and drop the adapter before its window.
/// The runner publishes complete trees in physical client coordinates only
/// after activation. Focus is logical and can belong to a nonactivating popup.
/// Each target selects one concrete implementation at compile time.
pub(crate) trait WindowAdapter: Sized {
    /// The text representation consumed by this adapter. AccessKit reads
    /// the committed document; Windows UIA also models marks and objects.
    const DOCUMENT: DocumentOptions = DocumentOptions {
        embedded_controls: false,
        marked_text: false,
        masked_text: false,
    };

    /// Register the callbacks before the native window becomes visible.
    fn attach(window: &NativeWindow, requests: RequestSink) -> GuiResult<Self>;

    /// Replace the physical tree, discarding it if the service has deactivated.
    fn publish(&mut self, tree: TreeUpdate, composition: Option<Composition>);

    /// Report logical keyboard ownership, including focus hosted by a popup.
    fn set_focus(&mut self, focused: bool);

    /// Refresh screen bounds when the platform exposes their origin.
    fn sync_window_bounds(&mut self, window: &NativeWindow);
}

impl AccessibilityBuilder {
    /// Build the window's logical semantic tree for its native text protocol.
    /// Binding the adapter here keeps widget and text layout code independent
    /// of the selected window system.
    pub fn new(title: impl Into<String>, window_bounds: Rect) -> Self {
        Self::with_document_options(title, window_bounds, Adapter::DOCUMENT)
    }
}
