//! The platform's word-editing policy.
//!
//! Each backend chooses how its text controls move and select by words
//! (`POLICY`); `crate::text::words` finds the words the same way everywhere and
//! applies the policy. This module holds no state.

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
