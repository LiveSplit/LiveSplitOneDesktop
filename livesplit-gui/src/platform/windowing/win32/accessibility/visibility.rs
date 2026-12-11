//! Resolves semantic bounds against the window and its painted viewports.
//! Window stacking and keyboard focus do not participate. The runner supplies
//! complete trees, with viewport rectangles in the root's logical coordinates.

use crate::accessibility::geometry::Viewports;
use accesskit::{Affine, Point, Rect};
use accesskit_consumer::{FilterResult, FullNodeId, NodeRef, TreeState, common_filter};
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Visibility {
    clipped: HashMap<FullNodeId, bool>,
    minimized: bool,
}

impl Visibility {
    pub(crate) fn offscreen(&self, id: FullNodeId) -> bool {
        self.minimized || self.clipped.get(&id) == Some(&true)
    }

    /// Hit testing starts in physical client coordinates. AccessKit visits
    /// parents before children, so each viewport can prune its own branch.
    /// The cached boolean alone would let a partly clipped row steal hits
    /// from a frozen header or the padding above a popup's rows.
    pub(crate) fn node_at_point(
        &self,
        tree: &TreeState,
        viewports: &Viewports,
        client: Point,
    ) -> Option<FullNodeId> {
        let root = tree.root();
        let point = root.direct_transform().inverse() * client;
        if self.minimized || root.raw_bounds().is_some_and(|r| !r.contains(point)) {
            return None;
        }

        root.node_at_point(point, &|node| {
            let outside = |clip: &Rect| !clip.contains(point);
            if viewports
                .subtrees
                .get(&node.locate().0)
                .is_some_and(outside)
                || (!viewports.children.is_empty()
                    && node
                        .parent()
                        .and_then(|parent| viewports.children.get(&parent.locate().0))
                        .is_some_and(outside))
            {
                FilterResult::ExcludeSubtree
            } else {
                common_filter(node)
            }
        })
        .map(|hit| hit.id())
    }

    pub(crate) fn set_minimized(
        &mut self,
        minimized: bool,
        mut changed: impl FnMut(FullNodeId, bool),
    ) {
        if self.minimized != minimized {
            self.minimized = minimized;
            for (&id, &clipped) in &self.clipped {
                if !clipped {
                    changed(id, minimized);
                }
            }
        }
    }

    pub(crate) fn refresh(
        &mut self,
        tree: &TreeState,
        viewports: &Viewports,
        mut changed: impl FnMut(FullNodeId, bool),
    ) {
        self.clipped.retain(|id, _| tree.has_node(*id));
        let root = tree.root();
        // All comparisons can stay in logical window coordinates. The root
        // transform is the one DPI conversion applied to both clips and bounds.
        self.visit(
            root,
            Affine::IDENTITY,
            root.raw_bounds(),
            viewports,
            &mut changed,
        );
    }

    fn visit(
        &mut self,
        node: NodeRef<'_>,
        transform: Affine,
        inherited: Option<Rect>,
        viewports: &Viewports,
        changed: &mut impl FnMut(FullNodeId, bool),
    ) -> bool {
        let id = node.locate().0;
        let clip = intersection(inherited, viewports.subtrees.get(&id));
        let child_clip = intersection(clip, viewports.children.get(&id));
        let bounds = node.raw_bounds().map(|r| transform.transform_rect_bbox(r));
        let mut children_visible = false;
        for child in node.children() {
            children_visible |= self.visit(
                child,
                transform * child.direct_transform(),
                child_clip,
                viewports,
                changed,
            );
        }

        // As in Chromium's AXTree, derive empty structural boxes from
        // descendants. A leaf without any geometry has no visible pixels.
        // A one-dimensional box can still locate a text position.
        let visible = match bounds {
            Some(r) if !r.is_empty() => clip.is_none_or(|c| !r.intersect(c).is_empty()),
            Some(r) if r.height() > 0.0 => {
                clip.is_none_or(|c| c.x0 <= r.x0 && r.x0 < c.x1 && r.intersect(c).height() > 0.0)
            }
            Some(r) if r.width() > 0.0 => {
                clip.is_none_or(|c| c.y0 <= r.y0 && r.y0 < c.y1 && r.intersect(c).width() > 0.0)
            }
            _ => children_visible,
        };
        let clipped = !visible;
        if self.clipped.insert(node.id(), clipped) == Some(!clipped) && !self.minimized {
            changed(node.id(), clipped);
        }
        visible
    }
}

fn intersection(parent: Option<Rect>, clip: Option<&Rect>) -> Option<Rect> {
    match (parent, clip) {
        (Some(parent), Some(clip)) => Some(parent.intersect(*clip)),
        (parent, clip) => parent.or(clip.copied()),
    }
}
