//! Per-window AppKit key interpretation and pointer-button pairing.
mod interpretation;
mod pointer;
#[cfg(target_os = "macos")]
pub(crate) use interpretation::KeyInterpretation;
pub(crate) use pointer::PointerButtons;
