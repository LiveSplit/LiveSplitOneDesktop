//! Owned Automation arrays. Successful out parameters transfer ownership to
//! UIA. A failed insertion destroys the partial array and its COM references.
use std::{ffi::c_void, mem::ManuallyDrop, ptr::NonNull};
use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, E_OUTOFMEMORY},
        System::{
            Com::SAFEARRAY,
            Ole::{SafeArrayCreateVector, SafeArrayDestroy, SafeArrayPutElement},
            Variant::{
                VARENUM, VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_ARRAY, VT_BSTR, VT_I4,
                VT_R8, VT_UNKNOWN,
            },
        },
    },
    core::{BSTR, IUnknown, Interface, Result},
};

pub(crate) struct Array(NonNull<SAFEARRAY>);

impl Array {
    fn new(kind: VARENUM, len: usize) -> Result<Self> {
        // SAFETY: Creates a vector with the specified Automation element type.
        let ptr = unsafe {
            SafeArrayCreateVector(
                kind,
                0,
                i32::try_from(len).map_err(|_| E_INVALIDARG)? as u32,
            )
        };
        NonNull::new(ptr)
            .map(Self)
            .ok_or_else(|| E_OUTOFMEMORY.into())
    }

    fn fill<T>(kind: VARENUM, values: &[T], pointer: impl Fn(&T) -> *const c_void) -> Result<Self> {
        let array = Self::new(kind, values.len())?;
        for (i, value) in values.iter().enumerate() {
            // SAFETY: Creation checked the signed index limit. The private
            // typed constructors pair each VARTYPE with its required ABI.
            unsafe { SafeArrayPutElement(array.0.as_ptr(), &(i as i32), pointer(value)) }?;
        }
        Ok(array)
    }

    pub(crate) fn integers(values: &[i32]) -> Result<Self> {
        Self::fill(VT_I4, values, |v| std::ptr::from_ref(v).cast())
    }

    pub(crate) fn coordinates(values: &[f64]) -> Result<Self> {
        Self::fill(VT_R8, values, |v| std::ptr::from_ref(v).cast())
    }

    pub(crate) fn interfaces(values: &[IUnknown]) -> Result<Self> {
        Self::fill(VT_UNKNOWN, values, |v| v.as_raw())
    }

    pub(crate) fn relation(values: &[IUnknown]) -> Result<VARIANT> {
        if values.is_empty() {
            return Ok(VARIANT::default());
        }
        let array = Self::interfaces(values)?;
        // The VARIANT now owns the SAFEARRAY and the AddRef'd interfaces in it.
        Ok(VARIANT {
            Anonymous: VARIANT_0 {
                Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                    vt: VT_ARRAY | VT_UNKNOWN,
                    Anonymous: VARIANT_0_0_0 {
                        parray: array.into_raw(),
                    },
                    ..Default::default()
                }),
            },
        })
    }

    pub(crate) fn string(value: &BSTR) -> Result<Self> {
        Self::fill(VT_BSTR, std::slice::from_ref(value), |v| v.as_ptr().cast())
    }

    pub(crate) fn as_ptr(&self) -> *mut SAFEARRAY {
        self.0.as_ptr()
    }

    pub(crate) fn into_raw(self) -> *mut SAFEARRAY {
        let ptr = self.as_ptr();
        std::mem::forget(self);
        ptr
    }
}

impl Drop for Array {
    fn drop(&mut self) {
        // SAFETY: This array has one owner and cannot be externally locked.
        super::report(unsafe { SafeArrayDestroy(self.0.as_ptr()) });
    }
}
