//! Windows browser launch operations with their existing distinct contracts.
//!
//! Catalog callers validate remote URLs before using ShellExecuteW. The source
//! operation is retained only for the trusted application-owned source link;
//! concrete windows own errors. No native pointer or child handle is retained.

pub(crate) fn open_catalog_link(url: &str) -> std::io::Result<()> {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let url: Vec<u16> = url.encode_utf16().chain(Some(0)).collect();
    // Both pointers remain valid for the call; the shell copies the URL.
    // SAFETY: The UTF-16 URL is NUL-terminated and remains alive through the
    // synchronous call. Optional arguments are null and no borrowed pointer escapes.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            std::ptr::null(),
            url.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if result > 32 {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(result as i32))
    }
}

pub(crate) fn open_source_link(url: &str) -> std::io::Result<()> {
    std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .spawn()
        .map(|_| ())
}
