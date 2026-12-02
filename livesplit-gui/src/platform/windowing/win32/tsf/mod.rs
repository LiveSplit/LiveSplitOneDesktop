//! Windows Text Services Framework document and its UI-thread lifetime guards.
//! The live host selects the focused editor. A document keeps its store alive
//! until its context is popped, before its thread manager is deactivated.

mod attributes;
pub(crate) mod client;
mod composition;
pub(crate) mod live;
mod locks;
mod notifications;
pub(crate) mod reconversion;
mod scope;
mod store;

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;

use self::store::Store;
use crate::diagnostics;
use windows::{
    Win32::{Foundation::E_FAIL, UI::TextServices::*},
    core::{ComObject, Interface, Result},
};

struct Activated(ITfThreadMgrEx);
impl Drop for Activated {
    fn drop(&mut self) {
        // SAFETY: This guard owns one successful activation on this STA.
        if let Err(e) = unsafe { self.0.Deactivate() } {
            diagnostics::report(format_args!("[tsf] Deactivate failed: {e}"))
        }
    }
}

struct Pushed {
    document: ITfDocumentMgr,
    edits: Option<(ITfSource, u32)>,
}

impl Pushed {
    fn create(
        manager: &ITfThreadMgrEx,
        owner: u32,
        store: Option<&ComObject<Store>>,
    ) -> Result<(Self, ITfContext)> {
        let iface = store.map(|s| s.to_interface::<windows::core::IUnknown>());
        // SAFETY: All interfaces belong to this STA. The pushed context retains
        // the store until Pop, including when a later focus operation fails.
        unsafe {
            let document = manager.CreateDocumentMgr()?;
            let mut context = None;
            let mut cookie = 0;
            document.CreateContext(owner, 0, iface.as_ref(), &mut context, &mut cookie)?;
            let context = context.ok_or(E_FAIL)?;
            document.Push(&context)?;
            let mut pushed = Self {
                document,
                edits: None,
            };
            if let Some(store) = store {
                let source = context.cast::<ITfSource>()?;
                let sink = store.to_interface::<ITfTextEditSink>();
                let cookie = source.AdviseSink(&ITfTextEditSink::IID, &sink)?;
                pushed.edits = Some((source, cookie));
            }
            Ok((pushed, context))
        }
    }
}

impl Drop for Pushed {
    fn drop(&mut self) {
        // Unsubscribe while the context is still pushed, before Pop can
        // disconnect the store or cause further composition callbacks.
        if let Some((source, cookie)) = self.edits.take()
            // SAFETY: This same-STA source issued the cookie to this guard.
            && let Err(e) = unsafe { source.UnadviseSink(cookie) }
        {
            diagnostics::report(format_args!("[tsf] Unadvising edit sink failed: {e}"));
        }
        // SAFETY: Pop disconnects the store sink before the document and
        // thread manager go away. This document belongs to a single field focus interval.
        if let Err(e) = unsafe { self.document.Pop(TF_POPF_ALL) } {
            diagnostics::report(format_args!("[tsf] Pop failed: {e}"))
        }
    }
}
