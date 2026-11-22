//! Numeric limits for render targets, independent of native allocation policy.
//!
//! Callers validate before creating or resizing target storage. Zero dimensions
//! remain valid for minimized windows; this helper neither allocates nor decides
//! whether a particular backend can present a validated size.

use crate::diagnostics::GuiResult;
use std::io;

pub(crate) fn validate_size(width: u32, height: u32) -> GuiResult<()> {
    if width > i32::MAX as u32
        || height > i32::MAX as u32
        || (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .is_none_or(|n| n > isize::MAX as usize)
    {
        return Err(io::Error::other(format!(
            "render target size is out of range: {width}x{height}"
        ))
        .into());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    //! Existing size-boundary regression; no window, GPU or allocation is required.
    use crate::graphics::buffers::size::*;

    #[test]
    fn dimensions_reject_overflow_but_allow_minimized_windows() {
        assert!(validate_size(0, 0).is_ok());
        assert!(validate_size(1920, 1080).is_ok());
        assert!(validate_size(u32::MAX, 1).is_err());
        assert!(validate_size(1, u32::MAX).is_err());
        assert!(validate_size(i32::MAX as u32, i32::MAX as u32).is_err());
    }
}
