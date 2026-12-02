//! Implements the per-document input-scope attribute returned to TSF clients.
//! The caller owns the COM-allocated array returned by GetInputScopes. No field
//! contents or application object are retained by a returned attribute.
use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, E_NOTIMPL, E_OUTOFMEMORY},
        System::Com::CoTaskMemAlloc,
        UI::TextServices::{
            IS_DEFAULT, IS_NUMBER, IS_PRIVATE, ITfInputScope, ITfInputScope_Impl, InputScope,
        },
    },
    core::{BSTR, Result, implement},
};

/// Learning policy takes precedence when a private field also requests numbers.
pub(crate) fn for_hint(hint: crate::interaction::events::ImeHint) -> InputScope {
    use crate::interaction::events::ImeHint;
    if hint.contains(ImeHint::SENSITIVE_DATA) {
        IS_PRIVATE
    } else if hint.contains(ImeHint::NUMBER) {
        IS_NUMBER
    } else {
        IS_DEFAULT
    }
}

#[implement(ITfInputScope)]
pub(crate) struct Scope(pub(crate) InputScope);
impl ITfInputScope_Impl for Scope_Impl {
    fn GetInputScopes(&self, scopes: *mut *mut InputScope, count: *mut u32) -> Result<()> {
        if scopes.is_null() || count.is_null() {
            return Err(E_INVALIDARG.into());
        }
        // SAFETY: TSF requires the COM allocator. Initialize exactly one
        // entry, then transfer ownership to the caller through the out slots.
        unsafe {
            let entry = CoTaskMemAlloc(size_of::<InputScope>()).cast::<InputScope>();
            if entry.is_null() {
                return Err(E_OUTOFMEMORY.into());
            }
            entry.write(self.0);
            scopes.write(entry);
            count.write(1);
        }
        Ok(())
    }

    fn GetPhrase(&self, _phrases: *mut *mut BSTR, _count: *mut u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetRegularExpression(&self) -> Result<BSTR> {
        Err(E_NOTIMPL.into())
    }

    fn GetSRGS(&self) -> Result<BSTR> {
        Err(E_NOTIMPL.into())
    }

    fn GetXML(&self) -> Result<BSTR> {
        Err(E_NOTIMPL.into())
    }
}
