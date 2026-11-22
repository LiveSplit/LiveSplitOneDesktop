//! A window's input-method context (IMM32): reading compositions and placing
//! the input method's windows.
//!
//! [`ImeContext`] borrows the context associated with a window for one
//! operation and releases it on drop. This module owns only these IMM calls;
//! when they run is the input-method session's decision (the parent module).
//!
//! Ported from winit's Windows backend (`winit-win32/src/ime.rs` at revision
//! 10a1fdb of https://github.com/CryZe/winit, a fork of
//! https://github.com/rust-windowing/winit), which is licensed under the
//! Apache License, Version 2.0. Changes: the caret area arrives in the GUI's
//! logical units, and composition data is read into an aligned buffer.
//!
//! The Apache 2.0 license text is in `LICENSE-APACHE`.

use crate::platform::windowing::ImeArea;
use std::{fmt, ptr};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    UI::{
        Input::Ime::{
            ATTR_TARGET_CONVERTED, ATTR_TARGET_NOTCONVERTED, CANDIDATEFORM, CFS_EXCLUDE, CFS_POINT,
            COMPOSITIONFORM, GCS_COMPATTR, GCS_COMPSTR, GCS_CURSORPOS, GCS_RESULTSTR, HIMC,
            IACE_CHILDREN, IACE_DEFAULT, ImmAssociateContextEx, ImmGetCompositionStringW,
            ImmGetContext, ImmReleaseContext, ImmSetCandidateWindow, ImmSetCompositionWindow,
        },
        WindowsAndMessaging::{GetSystemMetrics, SM_IMMENABLED},
    },
};

/// Whether the system has input-method support at all. Without it, every
/// IMM call is pointless, so the session does nothing.
pub(crate) fn system_has_ime() -> bool {
    // SAFETY: Reads a system metric; no pointers involved.
    unsafe { GetSystemMetrics(SM_IMMENABLED) != 0 }
}

/// Windows refused to change whether a window may use the input method.
///
/// IMM does not document setting the thread's last error when it refuses, so
/// `GetLastError` could only report an unrelated earlier failure (or none);
/// the refused operation is all there is to tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AssociationRefused {
    /// Whether the window was to be allowed to use the input method.
    pub(crate) allowed: bool,
}

impl fmt::Display for AssociationRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.allowed {
            f.write_str("Windows refused to associate the window with the input method")
        } else {
            f.write_str("Windows refused to dissociate the window from the input method")
        }
    }
}

/// Let `hwnd` use the input method, or not. Windows associates every window
/// with the thread's default context; disassociating it (IACE_CHILDREN with
/// no context) keeps the input method from composing in windows without a
/// text input, so its keys reach them as ordinary keys.
pub(crate) fn set_allowed(hwnd: HWND, allowed: bool) -> Result<(), AssociationRefused> {
    if !system_has_ime() {
        return Ok(());
    }

    let flags = if allowed { IACE_DEFAULT } else { IACE_CHILDREN };

    // SAFETY: Changes the association of this thread's live window; a null
    // context is valid for both flags.
    if unsafe { ImmAssociateContextEx(hwnd, ptr::null_mut(), flags) } == 0 {
        return Err(AssociationRefused { allowed });
    }

    Ok(())
}

/// Which of the input method's windows Windows refused to move to the caret.
/// Like the association, IMM does not document a last error for this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unplaced {
    /// The composition window stayed where it was.
    Composition,
    /// The candidate list stayed where it was.
    Candidates,
    /// Neither moved.
    Both,
}

impl fmt::Display for Unplaced {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Composition => "Windows refused to move the composition window",
            Self::Candidates => "Windows refused to move the candidate list",
            Self::Both => "Windows refused to move the composition window and the candidate list",
        })
    }
}

/// The input-method context of a window, borrowed until dropped.
pub(crate) struct ImeContext {
    hwnd: HWND,
    himc: HIMC,
}

impl ImeContext {
    /// Borrow `hwnd`'s context. A window without one (input method not
    /// allowed) gets a null context, for which every read finds nothing.
    pub(crate) fn current(hwnd: HWND) -> Self {
        // SAFETY: Borrows the context of this thread's live window; `drop`
        // releases it.
        let himc = unsafe { ImmGetContext(hwnd) };
        Self { hwnd, himc }
    }

    /// The text being composed, with the range the input method marks as its
    /// target (the clause being converted) or else its caret, as UTF-8 byte
    /// offsets into the text.
    pub(crate) fn composition(&self) -> Option<(String, Option<(usize, usize)>)> {
        let text = self.string(GCS_COMPSTR)?;
        let attributes = self.bytes(GCS_COMPATTR).unwrap_or_default();

        // One attribute per UTF-16 code unit of the text.
        let mut first = None;
        let mut last = None;
        let mut byte_offset = 0;
        let mut unit_offset = 0;

        for character in text.chars() {
            let Some(&attribute) = attributes.get(unit_offset) else {
                break;
            };

            let targeted = matches!(
                u32::from(attribute),
                ATTR_TARGET_CONVERTED | ATTR_TARGET_NOTCONVERTED
            );

            if first.is_none() && targeted {
                first = Some(byte_offset);
            } else if first.is_some() && last.is_none() && !targeted {
                last = Some(byte_offset);
            }

            byte_offset += character.len_utf8();
            unit_offset += character.len_utf16();
        }

        let range = match (first, last) {
            (Some(first), Some(last)) => Some((first, last)),
            (Some(first), None) => Some((first, text.len())),
            // The input method has not split the text into clauses yet, so
            // there is no target; show its caret instead.
            (None, _) => self.cursor(&text).map(|cursor| (cursor, cursor)),
        };

        Some((text, range))
    }

    /// The finished text the composition produced, if any.
    pub(crate) fn result(&self) -> Option<String> {
        self.string(GCS_RESULTSTR)
    }

    /// The composition's caret, as a UTF-8 byte offset into `text`.
    fn cursor(&self, text: &str) -> Option<usize> {
        // SAFETY: Asking for the caret position writes nothing.
        let cursor =
            unsafe { ImmGetCompositionStringW(self.himc, GCS_CURSORPOS, ptr::null_mut(), 0) };

        // Windows counts the caret in UTF-16 code units. (winit counted Rust
        // characters, which misplaces it after characters outside the Basic
        // Multilingual Plane.)
        Some(utf8_offset(text, usize::try_from(cursor).ok()?))
    }

    fn string(&self, kind: u32) -> Option<String> {
        let units = self.units(kind)?;
        String::from_utf16(&units).ok()
    }

    /// A composition string as UTF-16 code units.
    fn units(&self, kind: u32) -> Option<Vec<u16>> {
        let bytes = self.length(kind)?;
        let mut units = vec![0u16; bytes.div_ceil(2)];

        // SAFETY: The buffer holds at least `bytes` bytes and the context
        // writes no more than that.
        let written = unsafe {
            ImmGetCompositionStringW(self.himc, kind, units.as_mut_ptr().cast(), bytes as u32)
        };

        let written = usize::try_from(written).ok()?;
        units.truncate(written / 2);
        Some(units)
    }

    /// Composition data as bytes (the attributes, one byte per code unit).
    fn bytes(&self, kind: u32) -> Option<Vec<u8>> {
        let length = self.length(kind)?;
        let mut bytes = vec![0u8; length];

        // SAFETY: The buffer holds `length` bytes and the context writes no
        // more than that.
        let written = unsafe {
            ImmGetCompositionStringW(self.himc, kind, bytes.as_mut_ptr().cast(), length as u32)
        };

        bytes.truncate(usize::try_from(written).ok()?);
        Some(bytes)
    }

    /// The size in bytes of a composition string, or None if the context
    /// has none (negative results are IMM errors).
    fn length(&self, kind: u32) -> Option<usize> {
        // SAFETY: Asking for the size writes nothing.
        let length = unsafe { ImmGetCompositionStringW(self.himc, kind, ptr::null_mut(), 0) };
        usize::try_from(length).ok()
    }

    /// Place the input method's windows at the caret: the composition window
    /// below it and the candidate list outside it, so neither covers the text
    /// being typed. `area` is in logical pixels relative to the drawable area.
    ///
    /// A refusal is returned rather than reported: the caller sees every
    /// caret move and decides how often a lasting refusal is worth telling.
    pub(crate) fn set_cursor_area(&self, area: ImeArea, scale_factor: f64) -> Result<(), Unplaced> {
        if !system_has_ime() {
            return Ok(());
        }

        let (position, size) = area;
        let position = position.to_physical::<i32>(scale_factor);
        let size = size.to_physical::<i32>(scale_factor);
        let caret = RECT {
            left: position.x,
            top: position.y,
            right: position.x + size.width,
            bottom: position.y + size.height,
        };
        let candidates = CANDIDATEFORM {
            dwIndex: 0,
            dwStyle: CFS_EXCLUDE,
            ptCurrentPos: POINT {
                x: position.x,
                y: position.y,
            },
            rcArea: caret,
        };
        let composition = COMPOSITIONFORM {
            dwStyle: CFS_POINT,
            ptCurrentPos: POINT {
                x: position.x,
                y: position.y + size.height,
            },
            rcArea: caret,
        };

        // A window without a context (the input method is not allowed) has
        // nothing to place.
        if self.himc.is_null() {
            return Ok(());
        }

        // Both windows are placed independently: the candidate list is the
        // one users see (the composition window is hidden while text inputs
        // draw the preedit), so it must not stay behind just because the
        // composition window could not move.
        // SAFETY: Both forms are fully initialized and alive for the calls,
        // and the context is this window's, borrowed until drop.
        let composition_placed = unsafe { ImmSetCompositionWindow(self.himc, &composition) != 0 };
        // SAFETY: As above.
        let candidates_placed = unsafe { ImmSetCandidateWindow(self.himc, &candidates) != 0 };

        match (composition_placed, candidates_placed) {
            (true, true) => Ok(()),
            (false, true) => Err(Unplaced::Composition),
            (true, false) => Err(Unplaced::Candidates),
            (false, false) => Err(Unplaced::Both),
        }
    }
}

/// The UTF-8 byte offset into `text` of the UTF-16 code-unit offset `units`,
/// clamped to the text's end.
fn utf8_offset(text: &str, units: usize) -> usize {
    let mut counted = 0;

    for (offset, character) in text.char_indices() {
        if counted >= units {
            return offset;
        }

        counted += character.len_utf16();
    }

    text.len()
}

impl Drop for ImeContext {
    fn drop(&mut self) {
        // SAFETY: Releases the context borrowed in `current` for the same
        // window; releasing a null context is a no-op.
        unsafe { ImmReleaseContext(self.hwnd, self.himc) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caret_offsets_convert_from_utf16_units_to_utf8_bytes() {
        assert_eq!(utf8_offset("かな", 0), 0);
        assert_eq!(utf8_offset("かな", 1), 3);
        assert_eq!(utf8_offset("かな", 2), 6);
        // A surrogate pair is two units but one character of four bytes.
        assert_eq!(utf8_offset("𠀋a", 2), 4);
        assert_eq!(utf8_offset("𠀋a", 3), 5);
        assert_eq!(utf8_offset("a", 9), 1);
    }
}
