//! Windows browser launching through the shell's URL association.
//!
//! Catalog callers validate remote URLs; About supplies its trusted static URL.
//! Both observe immediate shell-association errors. Concrete windows own error
//! presentation. No native pointer or child process is retained.

use crate::platform::browser::LaunchTask;
use livesplit_gui::BackgroundExecutor;
use std::{io, ptr};
use tokio::task;
use url::Url;

/// Catalog and rules callers run in the background. DDE may wait on another
/// application, so keep the association call off the async worker threads.
pub async fn open(url: Url) -> io::Result<()> {
    task::spawn_blocking(move || open_association(url.as_str()))
        .await
        .map_err(io::Error::other)?
}

/// Preserve immediate shell failure delivery for About and Settings. The
/// association API hands off the URL without returning an owned child.
pub fn open_from_dialog(
    url: Url,
    _executor: Option<&BackgroundExecutor>,
) -> io::Result<Option<LaunchTask>> {
    open_association(url.as_str())?;
    Ok(None)
}

fn open_association(url: &str) -> io::Result<()> {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    // Spawning cmd only reports shell creation, hiding a failed URL launch from
    // About. Both kinds of link use the native association operation instead.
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
