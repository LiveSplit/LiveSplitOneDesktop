//! Owns portable frame admission, submission and recovery ordering. The
//! selected backend supplies concrete operations and retains native resources.

pub(crate) mod backend_replacement;
pub(crate) mod contracts;
#[cfg(target_os = "windows")]
pub(crate) mod gpu_recovery;
