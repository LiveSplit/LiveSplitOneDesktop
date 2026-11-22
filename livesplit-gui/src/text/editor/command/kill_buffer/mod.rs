//! The UI session's kill buffer, per editing engine.
//!
//! Kills and yanks are editing the portable engine interprets (see
//! `text_input::controller`), so only its buffer stores text. With native text
//! editing the platform's editor keeps its own kill ring, and `KillBuffer` is
//! an empty handle so the runner and edit commands keep one shape.

#[cfg(native_text)]
mod native;
#[cfg(native_text)]
pub use native::KillBuffer;
#[cfg(not(native_text))]
mod portable;
#[cfg(not(native_text))]
pub use portable::KillBuffer;
