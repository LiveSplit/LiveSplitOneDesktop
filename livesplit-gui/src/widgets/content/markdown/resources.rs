//! Explicit UI-thread image snapshots shared by a mounted Markdown viewer.
//! Replacing a snapshot does not schedule work or drawing. The caller must
//! request layout/redraw after an actual change; readers never retain a borrow
//! across shaping, widget callbacks or image decoding.

use crate::{graphics::Image, widgets::MarkdownImages};
use std::{cell::RefCell, rc::Rc, sync::Arc};

struct Snapshot {
    revision: u64,
    images: Arc<MarkdownImages>,
}

/// A UI-thread resource input. Updating images preserves the viewer's links,
/// keyboard focus and scroll owner while invalidating affected paragraph caches.
#[derive(Clone)]
pub struct MarkdownImageHandle(Rc<RefCell<Snapshot>>);

impl Default for MarkdownImageHandle {
    fn default() -> Self {
        Self::new(Arc::default())
    }
}

impl MarkdownImageHandle {
    /// Retain a decoded snapshot on the originating UI thread. An empty snapshot
    /// is valid: the viewer then renders the document's alternative image text.
    pub fn new(images: Arc<MarkdownImages>) -> Self {
        Self(Rc::new(RefCell::new(Snapshot {
            revision: 0,
            images,
        })))
    }

    /// Publish an owned immutable snapshot. No redraw is needed when the same
    /// snapshot is already installed; a true result requires caller invalidation.
    pub fn replace(&self, images: Arc<MarkdownImages>) -> bool {
        let mut snapshot = self.0.borrow_mut();

        if Arc::ptr_eq(&snapshot.images, &images) {
            return false;
        }

        snapshot.images = images;
        snapshot.revision = snapshot.revision.wrapping_add(1);

        true
    }

    /// Look up a shared raster for another widget displaying the same resource.
    /// Missing and failed images both leave the caller's text fallback intact.
    pub fn get(&self, url: &str) -> Option<Image> {
        self.0.borrow().images.get(url).cloned()
    }

    pub(crate) fn revision(&self) -> u64 {
        self.0.borrow().revision
    }

    pub(crate) fn snapshot(&self) -> (u64, Arc<MarkdownImages>) {
        let snapshot = self.0.borrow();
        (snapshot.revision, snapshot.images.clone())
    }
}
