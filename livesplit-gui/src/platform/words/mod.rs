//! The platform's word segmentation and word-editing policy.
//!
//! Each backend chooses how its text controls move and select by words
//! (`POLICY`) and which service finds the words. `crate::words` turns the
//! reported boundaries into movements; this module holds no state.

cfg_select! {
    target_os = "windows" => {
        mod windows;
        pub(crate) use windows::POLICY;
    }
    target_os = "macos" => {
        mod macos;
        pub(crate) use macos::POLICY;
    }
    _ => {
        mod linux;
        pub(crate) use linux::POLICY;
    }
}

/// Push the boundaries of `text`'s word units, as UTF-8 offsets in any order.
pub(crate) fn boundaries(text: &str, boundaries: &mut Vec<usize>) {
    crate::words::unicode_boundaries(text, boundaries);
}
