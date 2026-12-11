//! Converts widget-local logical rectangles to semantic tree bounds.
//! Native scale and screen origin are applied when the window publishes the tree.
use crate::graphics::Rect;
use accesskit::{NodeId, Rect as AccessKitRect};
use std::collections::HashMap;

/// Logical window clips for subtrees emitted by transparent widgets and for
/// the children of semantic containers. A long popup contributes one clip.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Viewports {
    pub(crate) subtrees: HashMap<NodeId, AccessKitRect>,
    pub(crate) children: HashMap<NodeId, AccessKitRect>,
}

pub fn rect_to_accesskit(rect: Rect) -> AccessKitRect {
    AccessKitRect {
        x0: rect.left as f64,
        y0: rect.top as f64,
        x1: rect.right as f64,
        y1: rect.bottom as f64,
    }
}

pub fn is_accessible_rect(rect: Rect) -> bool {
    rect.width() > 0.0 && rect.height() > 0.0
}
