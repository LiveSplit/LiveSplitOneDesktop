//! Encodes legacy reconversion, document-feed and character-position replies.
//! The focused TSF store supplies eligible text and bounds. The caller owns
//! the output storage for the duration of this synchronous window message.

use super::client::Buffer;
use std::{marker::PhantomData, mem::size_of, ops::Range};
use windows::Win32::{Foundation::RECT, UI::TextServices::TS_AE_START};
use windows_sys::Win32::UI::Input::Ime::{
    IMECHARPOSITION, IMR_DOCUMENTFEED, IMR_QUERYCHARPOSITION, IMR_RECONVERTSTRING, RECONVERTSTRING,
};

pub(crate) enum Request<'a> {
    Selection(Block<'a>),
    Feed(Block<'a>),
    Position(Position<'a>),
}

impl Request<'_> {
    pub(crate) fn reply(
        self,
        buffer: &Buffer,
        selection: Range<usize>,
        marked: Option<Range<usize>>,
        extent: impl FnOnce(Range<usize>) -> Option<RECT>,
    ) -> isize {
        match self {
            Request::Selection(block) if marked.is_none() && !selection.is_empty() => {
                block.reply(&buffer.text[selection.clone()], 0..selection.len(), true)
            }
            Request::Selection(_) => 0,
            Request::Feed(block) => {
                // Chromium includes at most twenty UTF-16 code units on either
                // side of the composition (or selection if none is marked).
                const CONTEXT_UNITS: usize = 20;
                let composing = marked.is_some();
                let target = marked.filter(|r| !r.is_empty()).unwrap_or(selection);
                let start = target.start.saturating_sub(CONTEXT_UNITS);
                let end = (target.end + CONTEXT_UNITS).min(buffer.text.len());
                block.reply(
                    &buffer.text[start..end],
                    target.start - start..target.end - start,
                    composing,
                )
            }
            Request::Position(position) => position.reply(|offset| {
                let range = if let Some(marked) = marked {
                    let at = marked.start.checked_add(offset as usize)?;
                    if at >= marked.end {
                        return None;
                    }
                    // One UTF-16 position can identify either half of a scalar.
                    let start = at - usize::from((0xdc00..=0xdfff).contains(&buffer.text[at]));
                    let len = if (0xd800..=0xdbff).contains(&buffer.text[start]) {
                        2
                    } else {
                        1
                    };
                    start..start + len
                } else {
                    if offset != 0 {
                        return None;
                    }
                    let caret = if buffer.selection.style.ase == TS_AE_START {
                        selection.start
                    } else {
                        selection.end
                    };
                    caret..caret
                };
                extent(range)
            }),
        }
    }

    /// # Safety
    /// The recognized WM_IME_REQUEST subcommand selects the SDK structure
    /// pointed to by the caller. Its writable storage must live through the reply.
    pub(crate) unsafe fn from_message(kind: usize, address: isize) -> Option<Self> {
        match u32::try_from(kind).ok()? {
            IMR_QUERYCHARPOSITION => Some(Self::Position(Position {
                output: address as *mut _,
                _borrow: PhantomData,
            })),
            IMR_RECONVERTSTRING | IMR_DOCUMENTFEED => {
                let block = Block {
                    output: address as *mut _,
                    _borrow: PhantomData,
                };
                Some(if kind == IMR_RECONVERTSTRING as usize {
                    Self::Selection(block)
                } else {
                    Self::Feed(block)
                })
            }
            _ => None,
        }
    }
}

pub(crate) struct Position<'a> {
    output: *mut IMECHARPOSITION,
    _borrow: PhantomData<&'a mut IMECHARPOSITION>,
}

impl Position<'_> {
    pub(crate) fn reply(self, rectangle: impl FnOnce(u32) -> Option<RECT>) -> isize {
        // SAFETY: from_message establishes the storage contract. Read the
        // size before the remaining fields and preserve all caller-owned data.
        unsafe {
            if self.output.is_null()
                || self.output.cast::<u32>().read_unaligned() < size_of::<IMECHARPOSITION>() as u32
            {
                return 0;
            }
            let Some(rect) = rectangle((&raw const (*self.output).dwCharPos).read_unaligned())
            else {
                return 0;
            };
            if rect.bottom <= rect.top {
                return 0;
            }
            (&raw mut (*self.output).pt.x).write_unaligned(rect.left);
            (&raw mut (*self.output).pt.y).write_unaligned(rect.top);
            (&raw mut (*self.output).cLineHeight).write_unaligned(rect.bottom.abs_diff(rect.top));
        }
        1
    }
}

/// A null pointer queries the required size. A second request can arrive
/// after the selection has changed, so each reply rechecks the capacity.
pub(crate) struct Block<'a> {
    output: *mut RECONVERTSTRING,
    _borrow: PhantomData<&'a mut RECONVERTSTRING>,
}

impl Block<'_> {
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn size_query() -> Self {
        Self {
            output: std::ptr::null_mut(),
            _borrow: PhantomData,
        }
    }

    pub(crate) fn reply(self, text: &[u16], target: Range<usize>, composing: bool) -> isize {
        if text.is_empty() || target.end > text.len() || target.start > target.end {
            return 0;
        }
        // All lengths count WCHARs. The header offset, allocation size and
        // NULL-query result are bytes. Chromium returns the filled pointer
        // on success and includes no trailing NUL in the payload.
        let units = text.len();
        let Some(bytes) = units
            .checked_mul(size_of::<u16>())
            .and_then(|n| n.checked_add(size_of::<RECONVERTSTRING>()))
            .filter(|&n| u32::try_from(n).is_ok() && isize::try_from(n).is_ok())
        else {
            return 0;
        };
        if self.output.is_null() {
            return bytes as isize;
        }

        // SAFETY: from_message establishes exclusive access and a readable
        // size field. Check the complete size before touching any output.
        unsafe {
            let capacity = self.output.cast::<u32>().read_unaligned();
            if capacity < bytes as u32 {
                return 0;
            }

            self.output.write_unaligned(RECONVERTSTRING {
                dwSize: capacity,
                dwVersion: 0,
                dwStrLen: units as u32,
                dwStrOffset: size_of::<RECONVERTSTRING>() as u32,
                dwCompStrLen: if composing { target.len() as u32 } else { 0 },
                dwCompStrOffset: (target.start * size_of::<u16>()) as u32,
                dwTargetStrLen: target.len() as u32,
                dwTargetStrOffset: (target.start * size_of::<u16>()) as u32,
            });
            let payload = self.output.add(1).cast::<u16>();
            for (i, &unit) in text.iter().enumerate() {
                payload.add(i).write_unaligned(unit);
            }
        }
        self.output as isize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::size_of_val;

    #[test]
    fn two_pass_reply_preserves_capacity_and_writes_only_the_selected_utf16() {
        let selection = "🌲森".encode_utf16().collect::<Vec<_>>();
        let header = size_of::<RECONVERTSTRING>();
        let required = Block::size_query().reply(&selection, 0..3, true) as usize;
        assert_eq!(required, header + 3 * size_of::<u16>());
        assert_eq!(Block::size_query().reply(&[], 0..0, true), 0);

        let mut words = vec![u32::MAX; required.div_ceil(size_of::<u32>()) + 1];
        let output = words.as_mut_ptr().cast::<RECONVERTSTRING>();
        words[0] = (required - 1) as u32;
        let before = words.clone();
        // SAFETY: The first word declares a capacity within the owned vector.
        assert_eq!(
            Block {
                output,
                _borrow: PhantomData
            }
            .reply(&selection, 0..3, true),
            0
        );
        assert_eq!(words, before);

        let capacity = size_of_val(words.as_slice()) as u32;
        words[0] = capacity;
        // SAFETY: The output is aligned and exclusively writable for capacity bytes.
        assert_eq!(
            Block {
                output,
                _borrow: PhantomData
            }
            .reply(&selection, 0..3, true),
            output as isize
        );
        // SAFETY: The successful call initialized the whole header. The u32
        // vector initialized every payload and guard byte as well.
        let record = unsafe { output.read() };
        assert_eq!(
            (record.dwSize, record.dwVersion, record.dwStrOffset),
            (capacity, 0, header as u32)
        );
        assert_eq!(
            (record.dwStrLen, record.dwCompStrLen, record.dwTargetStrLen),
            (3, 3, 3)
        );
        assert_eq!((record.dwCompStrOffset, record.dwTargetStrOffset), (0, 0));
        // SAFETY: The declared block includes four aligned u16s after the header.
        let payload = unsafe { std::slice::from_raw_parts(output.add(1).cast::<u16>(), 4) };
        assert_eq!(payload[..3], selection);
        assert_eq!(payload[3], u16::MAX);
    }
}
