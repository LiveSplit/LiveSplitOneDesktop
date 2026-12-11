//! The accessibility contract between the UI-thread runner and a native window.
//!
//! Widgets describe controls using the AccessKit tree and action vocabulary.
//! The selected backend owns the native provider, its coordinate system and
//! its service callbacks. Callbacks can arrive on another thread and only
//! enqueue requests. The runner owns widget access and popup action routing.

use crate::{
    AccessibilityBuilder, GuiResult,
    accessibility::{DocumentOptions, NativeSemantics, rect_to_accesskit},
    graphics::Rect,
    platform::backend::{NativeWindow, accessibility::Adapter},
};
use accesskit::{ActionRequest, Node, NodeId, TreeUpdate};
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
    /// Whether the provider reports visibility independently of tree filtering.
    const VIEWPORT_CLIPS: bool = false;
    /// Whether the provider needs a caller-localized role for custom landmarks.
    const LOCALIZED_LANDMARK_TYPE: bool = false;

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
    fn publish(&mut self, tree: TreeUpdate, native: NativeSemantics);

    /// Report logical keyboard ownership, including focus hosted by a popup.
    fn set_focus(&mut self, focused: bool);

    /// Refresh screen bounds when the platform exposes their origin.
    fn sync_window_bounds(&mut self, window: &NativeWindow);
}

impl AccessibilityBuilder {
    /// Several transparent widgets can paint through different viewports yet
    /// emit the same subtree root. Its visible area must satisfy every clip.
    pub(crate) fn clip_subtrees(&mut self, roots: &[NodeId], viewport: Rect) {
        if Adapter::VIEWPORT_CLIPS {
            let clip = rect_to_accesskit(viewport);
            for id in roots {
                self.native
                    .viewports
                    .subtrees
                    .entry(*id)
                    .and_modify(|previous| *previous = previous.intersect(clip))
                    .or_insert(clip);
            }
        }
    }

    /// A semantic container has its own bounds, including any padding. Only
    /// its rows scroll through the interior viewport.
    pub(crate) fn clip_children(&mut self, parent: NodeId, viewport: Rect) {
        if Adapter::VIEWPORT_CLIPS {
            self.native
                .viewports
                .children
                .insert(parent, rect_to_accesskit(viewport));
        }
    }

    /// UIA exposes the region's spoken role separately from the heading
    /// that names it. AccessKit's other native adapters localize their roles.
    pub(crate) fn set_region_type(node: &mut Node, localized_type: &str) {
        if Adapter::LOCALIZED_LANDMARK_TYPE {
            node.set_role_description(localized_type);
        }
    }

    /// Build the window's logical semantic tree for its native text protocol.
    /// Binding the adapter here keeps widget and text layout code independent
    /// of the selected window system.
    pub fn new(title: impl Into<String>, window_bounds: Rect) -> Self {
        Self::with_document_options(title, window_bounds, Adapter::DOCUMENT)
    }
}
