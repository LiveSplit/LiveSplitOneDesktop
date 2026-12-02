//! Serializes native lock grants on one document's STA. A sink may request
//! further locks from its callback. The store sets the held access mode only
//! while its UTF-16 transaction is available to the sink.

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
};
use windows::{
    Win32::{
        Foundation::E_INVALIDARG,
        UI::TextServices::{TS_E_SYNCHRONOUS, TS_LF_READ, TS_LF_READWRITE, TS_LF_SYNC, TS_S_ASYNC},
    },
    core::{HRESULT, Result},
};

#[derive(Default)]
pub(crate) struct Locks {
    pub(crate) held: Cell<u32>,
    pending: RefCell<VecDeque<u32>>,
}

impl Locks {
    pub(crate) fn request(
        &self,
        flags: u32,
        mut grant: impl FnMut(u32) -> Result<HRESULT>,
    ) -> Result<HRESULT> {
        let access = flags & TS_LF_READWRITE.0;
        if access != TS_LF_READ.0 && access != TS_LF_READWRITE.0 {
            return Err(E_INVALIDARG.into());
        }
        if self.held.get() != 0 {
            if flags & TS_LF_SYNC != 0 {
                return Ok(TS_E_SYNCHRONOUS);
            }
            // Every accepted request is owed its own OnLockGranted callback.
            // The sink can request another lock from any of those callbacks.
            self.pending.borrow_mut().push_back(access);
            return Ok(TS_S_ASYNC);
        }
        let result = grant(access);
        loop {
            let Some(access) = self.pending.borrow_mut().pop_front() else {
                break;
            };
            if let Err(e) = grant(access).and_then(|hr| hr.ok()) {
                // Async requests already returned TS_S_ASYNC. A failed
                // callback must not strand the other requests behind it.
                crate::diagnostics::report(format_args!("[tsf] Deferred edit session failed: {e}"));
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::S_OK;

    #[test]
    fn tsf_lock_grants_each_deferred_request_in_order() {
        let locks = Locks::default();
        let mut received = Vec::new();
        locks
            .request(TS_LF_READ.0, |mode| {
                locks.held.set(mode);
                if received.is_empty() {
                    let nested =
                        |flags| locks.request(flags, |_| unreachable!("nested grants must wait"));
                    assert_eq!(nested(TS_LF_SYNC | TS_LF_READWRITE.0)?, TS_E_SYNCHRONOUS);
                    for flags in [TS_LF_READWRITE.0, TS_LF_READ.0, TS_LF_READ.0] {
                        assert_eq!(nested(flags)?, TS_S_ASYNC);
                    }
                }
                received.push(mode);
                locks.held.set(0);
                Ok(S_OK)
            })
            .unwrap()
            .ok()
            .unwrap();
        assert_eq!(
            received,
            [TS_LF_READ.0, TS_LF_READWRITE.0, TS_LF_READ.0, TS_LF_READ.0]
        );
    }
}
