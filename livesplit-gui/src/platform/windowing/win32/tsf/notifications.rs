//! Tracks the document version last seen by TSF. Application edits must
//! invalidate Windows' range cache even when a fresh read lock would already
//! return the new value. The store publishes its next snapshot before any sink
//! callback, so a reentrant service sees a consistent document.

use super::client::{Buffer, Client};
use std::rc::Rc;
use windows::{
    Win32::UI::TextServices::{
        GUID_PROP_INPUTSCOPE, ITextStoreACPSink, InputScope, TEXT_STORE_TEXT_CHANGE_FLAGS,
        TS_AS_ATTR_CHANGE, TS_AS_SEL_CHANGE, TS_AS_STATUS_CHANGE, TS_AS_TEXT_CHANGE,
        TS_SD_READONLY, TS_SELECTION_ACP, TS_TEXTCHANGE,
    },
    core::Result,
};

pub(crate) struct Published {
    text: Rc<Vec<u16>>,
    selection: TS_SELECTION_ACP,
    pub(crate) private: bool,
    scope: InputScope,
    pub(crate) revision: u64,
}

impl Published {
    pub(crate) fn capture(client: &dyn Client) -> Result<Self> {
        let buffer = client.snapshot()?;
        Ok(Self {
            revision: buffer.revision,
            text: buffer.text,
            selection: buffer.selection,
            private: buffer.private,
            scope: client.scope()?,
        })
    }

    /// Most native grants only inspect text or geometry. Borrow the published
    /// UTF-16 allocation until the first write to this transaction.
    pub(crate) fn transaction(&self, revision: u64) -> Option<Buffer> {
        (self.revision == revision).then(|| Buffer {
            text: self.text.clone(),
            selection: self.selection,
            revision,
            private: self.private,
            edited: false,
            selected: false,
        })
    }

    pub(crate) fn changes(&self, next: &Self, mask: u32) -> Changes {
        let old_sel = self.selection;
        let new_sel = next.selection;
        Changes {
            text: if mask & TS_AS_TEXT_CHANGE != 0 {
                changed_range(&self.text, &next.text)
            } else {
                None
            },
            selection: mask & TS_AS_SEL_CHANGE != 0
                && (old_sel.acpStart != new_sel.acpStart
                    || old_sel.acpEnd != new_sel.acpEnd
                    || old_sel.style.ase != new_sel.style.ase),
            scope: mask & TS_AS_ATTR_CHANGE != 0 && self.scope != next.scope,
            read_only: mask & TS_AS_STATUS_CHANGE != 0 && self.private != next.private,
            end: next.text.len() as i32,
        }
    }
}

fn changed_range(old: &[u16], new: &[u16]) -> Option<TS_TEXTCHANGE> {
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    if prefix == old.len() && prefix == new.len() {
        return None;
    }
    // Trimming the shared suffix preserves native ranges after the edit.
    // The snapshots already fit in signed ACP offsets by construction.
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    Some(TS_TEXTCHANGE {
        acpStart: prefix as i32,
        acpOldEnd: (old.len() - suffix) as i32,
        acpNewEnd: (new.len() - suffix) as i32,
    })
}

pub(crate) struct Changes {
    text: Option<TS_TEXTCHANGE>,
    selection: bool,
    scope: bool,
    read_only: bool,
    end: i32,
}

impl Changes {
    pub(crate) fn notify(self, sink: &ITextStoreACPSink) -> Result<()> {
        // SAFETY: All change records live through the synchronous calls. The
        // caller released its state borrows before entering this STA sink.
        unsafe {
            if let Some(change) = self.text {
                sink.OnTextChange(TEXT_STORE_TEXT_CHANGE_FLAGS(0), &change)?;
            }
            if self.selection {
                sink.OnSelectionChange()?;
            }
            if self.scope {
                sink.OnAttrsChange(0, self.end, &[GUID_PROP_INPUTSCOPE])?;
            }
            if self.read_only {
                sink.OnStatusChange(TS_SD_READONLY)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::changed_range;

    #[test]
    fn text_changes_trim_common_utf16_prefix_and_suffix() {
        for (old, new, expected) in [
            ("same", "same", None),
            ("🌲", "🌲森", Some((2, 2, 3))),
            ("🌲森", "森", Some((0, 2, 0))),
            ("森 abc end", "森 x end", Some((2, 5, 3))),
        ] {
            let old: Vec<_> = old.encode_utf16().collect();
            let new: Vec<_> = new.encode_utf16().collect();
            let actual = changed_range(&old, &new).map(|r| (r.acpStart, r.acpOldEnd, r.acpNewEnd));
            assert_eq!(actual, expected);
        }
    }
}
