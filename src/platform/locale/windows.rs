//! Windows user-default locale-name observation.
//!
//! The caller owns caching, language parsing and fallback. The native call writes
//! only to this call's local UTF-16 buffer; no native handles or pointers escape.

pub(crate) fn system_locale() -> Option<String> {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;

    // Capacity is measured in UTF-16 code units, including the trailing NUL.
    // A result without a nonempty name is handled as an unavailable observation.
    const LOCALE_NAME_CAPACITY: i32 = 85;

    let mut buffer = [0u16; LOCALE_NAME_CAPACITY as usize];
    // SAFETY: The buffer has exactly the writable UTF-16 capacity passed to the
    // call, and Windows neither retains its pointer nor writes beyond that bound.
    let len = unsafe { GetUserDefaultLocaleName(buffer.as_mut_ptr(), LOCALE_NAME_CAPACITY) };
    if len <= 1 {
        return None;
    }

    Some(String::from_utf16_lossy(&buffer[..len as usize - 1]))
}
