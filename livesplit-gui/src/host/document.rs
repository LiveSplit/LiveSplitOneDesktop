//! Mounts the read-only text surfaces published by the current widget tree.
//! Each window keeps its own list. A document omitted from the next successful
//! presentation is detached even if an inactive tab still owns the widget.

use crate::{GuiResult, WakeHandle, graphics::Rect};
use raw_window_handle::HasWindowHandle;
use std::{cell::RefCell, rc::Rc};

pub(crate) trait Surface {
    fn present(
        &self,
        parent: &dyn HasWindowHandle,
        wake: &WakeHandle,
        bounds: Rect,
        clip: Rect,
    ) -> GuiResult<()>;
    fn detach(&self);
}

struct Placement {
    view: Rc<dyn Surface>,
    bounds: Rect,
    clip: Rect,
}

#[derive(Default)]
pub(crate) struct Frame {
    next: RefCell<Vec<Placement>>,
    visible: Vec<Placement>,
}

impl Frame {
    pub(crate) fn publish(&self, view: Rc<dyn Surface>, bounds: Rect, clip: Rect) {
        self.next
            .borrow_mut()
            .push(Placement { view, bounds, clip });
    }

    pub(crate) fn present(&mut self, parent: &dyn HasWindowHandle, wake: &WakeHandle) {
        let next = self.next.get_mut();
        for old in &self.visible {
            if !next.iter().any(|new| Rc::ptr_eq(&old.view, &new.view)) {
                old.view.detach();
            }
        }
        for placement in next.iter() {
            if let Err(error) =
                placement
                    .view
                    .present(parent, wake, placement.bounds, placement.clip)
            {
                crate::diagnostics::report(format_args!("Could not present document: {error}"));
            }
        }
        std::mem::swap(next, &mut self.visible);
        next.clear();
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        for placement in &self.visible {
            placement.view.detach();
        }
    }
}
