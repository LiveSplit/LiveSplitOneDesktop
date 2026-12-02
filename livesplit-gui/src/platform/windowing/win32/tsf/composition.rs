//! A single text-service composition on an existing range. The native view
//! tracks its moving UTF-16 extent. The field keeps the original committed
//! text until the service ends composition, including across edit sessions.

use super::attributes::Run;
use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
};
use windows::{
    Win32::UI::TextServices::*,
    core::{BOOL, Interface, Ref, Result},
};

#[derive(Default)]
pub(crate) struct Composition {
    view: RefCell<Option<ITfCompositionView>>,
    pub(crate) runs: RefCell<Rc<[Run]>>,
    started: Cell<Option<(i32, i32)>>,
}

fn extent(view: &ITfCompositionView) -> Result<(i32, i32)> {
    let (mut anchor, mut length) = (0, 0);
    // SAFETY: A TSF-owned composition view retains its ACP range on this STA.
    unsafe {
        view.GetRange()?
            .cast::<ITfRangeACP>()?
            .GetExtent(&mut anchor, &mut length)
    }?;
    let end = anchor
        .checked_add(length)
        .filter(|end| *end >= anchor)
        .ok_or(TS_E_INVALIDPOS)?;
    Ok((anchor, end))
}

/// Map a service range back to the committed text present at lock entry.
/// A replacement can change length, including insertion at the end of an
/// empty field. Reversing the operations also disambiguates repeated text
/// where comparing the old and new strings would choose the wrong occurrence.
pub(crate) fn original_range(mut span: Range<i32>, changes: &[TS_TEXTCHANGE]) -> Range<i32> {
    for change in changes.iter().rev() {
        // Edits before the mark shift both edges. If the mark overlaps
        // new units, its original covers the replaced units and any
        // unchanged text on either side. An adjacent deletion stays committed.
        if span.start >= change.acpNewEnd {
            span = (change.acpOldEnd + (span.start - change.acpNewEnd))
                ..(change.acpOldEnd + (span.end - change.acpNewEnd));
        } else if span.end > change.acpStart {
            span = span.start.min(change.acpStart)
                ..(change.acpOldEnd + (span.end - change.acpNewEnd).max(0));
        }
    }
    span
}

impl Composition {
    pub(crate) fn start(
        &self,
        view: Ref<ITfCompositionView>,
        original: impl FnOnce(Range<i32>) -> Range<i32>,
    ) -> Result<BOOL> {
        if self.view.borrow().is_some() {
            return Ok(false.into());
        }
        let view = view.ok()?;
        let (start, end) = extent(view)?;
        let original = original(start..end);
        self.started.set(Some((original.start, original.end)));
        self.view.replace(Some(view.clone()));
        Ok(true.into())
    }

    pub(crate) fn end(&self) {
        self.view.take();
        self.runs.take();
    }

    pub(crate) fn active(&self) -> bool {
        self.view.borrow().is_some()
    }

    pub(crate) fn target(&self) -> Option<Range<i32>> {
        self.started.take().map(|(a, b)| a..b)
    }

    pub(crate) fn range(&self) -> Result<Option<ITfRange>> {
        let view = self.view.borrow().clone();
        // SAFETY: The live composition owns its range on this apartment.
        view.as_ref()
            .map(|view| unsafe { view.GetRange() })
            .transpose()
    }

    pub(crate) fn current(&self) -> Result<Option<Range<i32>>> {
        let view = self.view.borrow().clone();
        view.as_ref()
            .map(extent)
            .transpose()
            .map(|r| r.map(|(a, b)| a..b))
    }
}
