/// Open catalog links as URLs, never as shell command text. In particular a
/// remote URL containing '&' must not become a second command on Windows.
pub(crate) fn open(url: &str) -> std::io::Result<()> {
    if !crate::auto_splitter_catalog::is_web_url(url) || url.contains('\0') {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        let url: Vec<u16> = url.encode_utf16().chain(Some(0)).collect();
        // Both pointers remain valid for the call; the shell copies the URL.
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
    #[cfg(not(target_os = "windows"))]
    {
        let command = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        std::process::Command::new(command)
            .arg(url)
            .spawn()
            .map(|_| ())
    }
}
