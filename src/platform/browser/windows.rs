//! Windows browser launching through the shell's URL association.
//!
//! Catalog callers validate remote URLs; About supplies its trusted static URL.
//! Both observe immediate shell-association errors. Concrete windows own error
//! presentation. No native pointer or child process is retained.

use std::{io, ptr};

pub fn open_catalog_link(url: &str) -> io::Result<()> {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let url: Vec<u16> = url.encode_utf16().chain(Some(0)).collect();
    // Both pointers remain valid for the call; the shell copies the URL.
    // SAFETY: The UTF-16 URL is NUL-terminated and remains alive through the
    // synchronous call. Optional arguments are null and no borrowed pointer escapes.
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            ptr::null(),
            url.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;

    if result > 32 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(result as i32))
    }
}

pub fn open_source_link(url: &str) -> io::Result<()> {
    // Spawning cmd only reports shell creation, hiding a failed URL launch from
    // About. Use the same native association operation as catalog links.
    open_catalog_link(url)
}
