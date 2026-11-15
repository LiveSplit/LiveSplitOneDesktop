//! The portable engine's editing: keyboard edits, caret navigation, the
//! composition shown in the field and the undo history of the model's edits.

use crate::{
    input::ImeSurrounding,
    platform::words::POLICY,
    text_input::{
        KillBuffer, TextInput,
        backspace::backspace_start,
        text::{clamp_to_char_boundary, next_grapheme_boundary, previous_grapheme_boundary},
    },
    words,
};
use std::{cell::RefCell, ops::Range, rc::Rc};

/// Undo steps a field keeps; the oldest is dropped beyond this.
const MAX_HISTORY_ENTRIES: usize = 128;

/// The model's editing state between events.
pub(crate) struct Editing {
    /// The input method's uncommitted text, shown in place of the selection.
    preedit: Option<PreeditState>,
    undo_stack: Vec<HistoryEntry>,
    redo_stack: Vec<HistoryEntry>,
    /// Logical x of the column a run of vertical caret movements keeps, or
    /// None until a vertical movement sets it.
    preferred_x: Option<f32>,
    /// Word analysis of the value, kept across caret movements so that
    /// repeated word movements and drags do not segment the text again.
    words: words::Cache,
    /// The input-method excerpt and the revision it was built for. The
    /// runtime asks for it every frame; any change to the text, selection,
    /// composition or secrecy bumps the revision. It lives with this value,
    /// so another or a replaced field never sees it.
    surrounding: RefCell<Option<(u64, Rc<ImeSurrounding>)>>,
}

impl Editing {
    pub(crate) fn new() -> Self {
        Self {
            preedit: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            preferred_x: None,
            words: words::Cache::default(),
            surrounding: RefCell::new(None),
        }
    }

    pub(crate) fn has_composition(&self) -> bool {
        self.preedit.is_some()
    }

    pub(crate) fn end_composition(&mut self) {
        self.preedit = None;
    }

    /// The selection changed by other means than a vertical movement.
    pub(crate) fn forget_column(&mut self) {
        self.preferred_x = None;
    }

    /// The next edit starts its own undo step rather than extending the last.
    pub(crate) fn break_coalescing(&mut self) {
        if let Some(last) = self.undo_stack.last_mut() {
            last.merge_kind = None;
        }
    }

    pub(crate) fn reset_history(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }
}

impl TextInput {
    /// Replace `range` as one undo step and place the caret after it.
    pub(crate) fn replace_range(&mut self, range: Range<usize>, replacement: &str) {
        self.replace_range_with_merge(range, replacement, None);
    }

    /// Type `text` over the selection. Consecutive typing is one undo step.
    pub fn insert_text(&mut self, text: &str) {
        self.replace_range_with_merge(self.selection_range(), text, Some(HistoryMergeKind::Insert));
    }

    pub fn has_active_preedit(&self) -> bool {
        matches!(self.editing.preedit.as_ref(), Some(preedit) if !preedit.text.is_empty())
    }

    /// The text index under a position of the displayed text, which includes
    /// an active composition in place of the selection.
    pub(crate) fn display_to_text_index(&self, display_index: usize) -> usize {
        let selection = self.selection_range();

        match &self.editing.preedit {
            Some(preedit) => {
                let preedit_end = selection.start + preedit.text.len();

                if display_index <= selection.start {
                    display_index
                } else if display_index <= preedit_end {
                    selection.start
                } else {
                    display_index - preedit.text.len() + selection.end
                }
            }
            None => display_index,
        }
    }

    /// The hard line (between line feeds) around the UTF-8 `index`, which is
    /// clamped to the value and a character boundary.
    pub(crate) fn line_range_at(&self, index: usize) -> Range<usize> {
        let text = &self.text;
        let index = clamp_to_char_boundary(text, index.min(text.len()));
        let start = text[..index].rfind('\n').map_or(0, |position| position + 1);
        let end = text[index..]
            .find('\n')
            .map_or(text.len(), |position| index + position);
        start..end
    }

    pub(crate) fn preferred_x(&self) -> Option<f32> {
        self.editing.preferred_x
    }

    pub(crate) fn set_preferred_x(&mut self, preferred_x: Option<f32>) {
        self.editing.preferred_x = preferred_x;
    }

    pub fn move_left(&mut self, extend: bool) {
        if !extend && self.has_selection() {
            let selection = self.selection_range();
            self.set_caret(selection.start, false);
            return;
        }

        let previous = previous_grapheme_boundary(&self.text, self.caret);
        self.set_caret(previous, extend);
    }

    /// Word movements start from the caret (the selection's focus) even when a
    /// range is selected, unlike character movements, which collapse it to an
    /// edge. Blink does the same: `SelectionModifier::ModifyMovingForward`
    /// moves words from the visible focus and characters to the range's end.
    pub fn move_word_left(&mut self, extend: bool) {
        let target = self.word_destination(WordDirection::Backward);
        self.move_by_word(target, extend);
    }

    pub fn move_right(&mut self, extend: bool) {
        if !extend && self.has_selection() {
            let selection = self.selection_range();
            self.set_caret(selection.end, false);
            return;
        }

        let next = next_grapheme_boundary(&self.text, self.caret);
        self.set_caret(next, extend);
    }

    pub fn move_word_right(&mut self, extend: bool) {
        let target = self.word_destination(WordDirection::Forward);
        self.move_by_word(target, extend);
    }

    fn move_by_word(&mut self, target: usize, extend: bool) {
        let target = if extend {
            POLICY.extended_focus(self.anchor, self.caret, target)
        } else {
            target
        };
        self.set_caret(target, extend);
    }

    /// Delete the selection, or the extent between the caret and a UTF-8 target.
    /// The target is clamped to a character boundary; callers derive user-facing
    /// extents from grapheme or layout boundaries. Composition is left untouched.
    /// Secret values never enter the shared buffer, even when visibly revealed.
    /// One kill is one undo operation, restoring the original selection/caret.
    pub fn kill_to(&mut self, target: usize, buffer: &KillBuffer) -> bool {
        if self.has_active_preedit() {
            return false;
        }

        let target = clamp_to_char_boundary(&self.text, target);
        let range = if self.has_selection() {
            self.selection_range()
        } else {
            self.caret.min(target)..self.caret.max(target)
        };

        if range.is_empty() {
            return false;
        }

        if !self.is_secret() {
            buffer.capture(&self.text[range.clone()]);
        }

        self.delete_range_with_merge(range, None);
        true
    }

    /// Swap the two graphemes around the caret and advance beyond both. At a
    /// paragraph end, swap its final pair. Never cross LF, split a grapheme,
    /// transpose a selection or disturb preedit. The edit remains one undo step.
    pub fn transpose(&mut self) -> bool {
        if self.has_selection() || self.has_active_preedit() {
            return false;
        }

        let paragraph = self.line_range_at(self.caret);
        let middle = if self.caret == paragraph.end {
            previous_grapheme_boundary(&self.text, self.caret)
        } else {
            self.caret
        };
        let start = previous_grapheme_boundary(&self.text, middle);
        let end = next_grapheme_boundary(&self.text, middle);

        if start == middle || middle == end || start < paragraph.start || end > paragraph.end {
            return false;
        }

        // Temporary storage contains only the two graphemes being reordered.
        // History captures the full before/after snapshots as for other edits.
        let replacement = format!("{}{}", &self.text[middle..end], &self.text[start..middle]);
        let before = self.snapshot();
        self.bump_revision();
        self.text.replace_range(start..end, &replacement);
        self.caret = end;
        self.anchor = end;
        self.editing.preedit = None;
        self.editing.forget_column();
        self.finish_edit(before, None);
        true
    }

    pub fn backspace(&mut self) {
        if self.has_selection() {
            self.replace_selection("");
            return;
        }

        if self.caret == 0 {
            return;
        }

        // Backspace removes a mark rather than its whole character, unlike
        // forward Delete (see `text_input::backspace`).
        let start = backspace_start(&self.text, self.caret);
        self.delete_range_with_merge(start..self.caret, Some(HistoryMergeKind::Backspace));
    }

    pub fn backspace_word(&mut self) {
        if self.has_selection() {
            self.replace_selection("");
            return;
        }

        if self.caret == 0 {
            return;
        }

        let previous = self.word_destination(WordDirection::Backward);
        self.delete_word_range(previous..self.caret, HistoryMergeKind::Backspace);
    }

    pub fn delete_forward(&mut self) {
        if self.has_selection() {
            self.replace_selection("");
            return;
        }

        if self.caret >= self.text.len() {
            return;
        }

        let next = next_grapheme_boundary(&self.text, self.caret);
        self.delete_range_with_merge(self.caret..next, Some(HistoryMergeKind::DeleteForward));
    }

    pub fn delete_word_forward(&mut self) {
        if self.has_selection() {
            self.replace_selection("");
            return;
        }

        if self.caret >= self.text.len() {
            return;
        }

        let next = self.word_destination(WordDirection::Forward);
        self.delete_word_range(self.caret..next, HistoryMergeKind::DeleteForward);
    }

    /// The excerpt of the value the input method may read, reused while the
    /// value is unchanged. Secrets share nothing, even while revealed: an
    /// input method keeps what it learns.
    pub(crate) fn ime_surrounding(&self) -> Rc<ImeSurrounding> {
        let mut cache = self.editing.surrounding.borrow_mut();

        if let Some((revision, surrounding)) = cache.as_ref()
            && *revision == self.revision
        {
            return surrounding.clone();
        }

        let surrounding = Rc::new(self.build_ime_surrounding());
        *cache = Some((self.revision, surrounding.clone()));
        surrounding
    }

    fn build_ime_surrounding(&self) -> ImeSurrounding {
        if self.is_secret() {
            return ImeSurrounding::default();
        }

        if self.editing.preedit.is_none() {
            return ImeSurrounding::around_selection(&self.text, self.anchor, self.caret);
        }

        // A composition replaces the selection, and the excerpt excludes the
        // composition (text-input-v3's surrounding text), so the selected
        // text is not part of it either: the caret sits where the selection
        // began. Building the composed text allocates only when the value or
        // the composition changed.
        let selection = self.selection_range();
        let mut text = String::with_capacity(self.text.len() - selection.len());
        text.push_str(&self.text[..selection.start]);
        text.push_str(&self.text[selection.end..]);
        ImeSurrounding::around_selection(&text, selection.start, selection.start)
    }

    /// Delete `before` bytes before and `after` bytes after the selection in
    /// `seen`, the excerpt the input method computed the request against, as
    /// it asks (`Ime::DeleteSurrounding`), in one undo step. The composition
    /// stays: the protocol counts from its edges, and the input method
    /// replaces it afterwards.
    ///
    /// The caret may have moved since the input method saw the excerpt, so
    /// the counts are not applied around the current selection. As in
    /// Chromium's Wayland input method (`DeleteSurroundingTextInRange`), the
    /// request becomes a range of the excerpt, which must still cover the
    /// current selection; it then deletes that range and the selection
    /// (Chromium's `ExtendSelectionAndDelete`). Sharing "abcdef" with the
    /// caret at the end and moving it to "abcd|ef" before a request for two
    /// bytes before the caret arrives deletes "ef", the text the input method
    /// meant. Unlike Chromium, which takes the excerpt's offsets on trust,
    /// the excerpt must also be the field's current one: offsets into text
    /// that changed since point at other characters.
    ///
    /// Returns whether text changed, or why the request cannot apply: the
    /// excerpt must be current, the range must stay within it, cover the
    /// selection and end on character boundaries, and a secret never shared
    /// its text, so a request cannot refer to it.
    pub(crate) fn delete_surrounding(
        &mut self,
        before: usize,
        after: usize,
        seen: &ImeSurrounding,
    ) -> Result<bool, &'static str> {
        if self.is_secret() {
            return Err("the field shares no surrounding text");
        }

        let current = self.ime_surrounding();

        if seen.text() != current.text() {
            return Err("the text changed since the input method saw it");
        }

        let edges = |excerpt: &ImeSurrounding| {
            (
                excerpt.cursor().min(excerpt.anchor()),
                excerpt.cursor().max(excerpt.anchor()),
            )
        };
        let (seen_start, seen_end) = edges(seen);
        let (current_start, current_end) = edges(&current);
        let start = seen_start
            .checked_sub(before)
            .ok_or("the range leaves the text")?;
        let end = seen_end
            .checked_add(after)
            .filter(|&end| end <= seen.text().len())
            .ok_or("the range leaves the text")?;

        if start > current_start || end < current_end {
            return Err("the range no longer covers the selection");
        }

        let (before, after) = (current_start - start, end - current_end);
        let selection = self.selection_range();
        let range = selection
            .start
            .checked_sub(before)
            .zip(selection.end.checked_add(after))
            .filter(|&(_, end)| end <= self.text.len())
            .ok_or("the range leaves the text")?;
        let range = range.0..range.1;

        if !self.text.is_char_boundary(range.start) || !self.text.is_char_boundary(range.end) {
            return Err("the range splits a character");
        }

        if range.is_empty() {
            return Ok(false);
        }

        let before_edit = self.snapshot();
        self.bump_revision();
        self.text.replace_range(range.clone(), "");
        self.caret = range.start;
        self.anchor = range.start;
        self.editing.forget_column();
        self.finish_edit(before_edit, None);
        Ok(true)
    }

    /// What a double-click at a pointer selects (see `Words::selection_at`).
    pub(crate) fn word_selection_at(&mut self, character: usize) -> Range<usize> {
        // A masked value is one word, as for movement (see `word_destination`).
        if self.is_secret_masked() {
            return 0..self.text.len();
        }

        self.editing
            .words
            .get(&self.text)
            .selection_at(character, POLICY)
    }

    /// The unit a word-granular drag adds at a pointer (see `Words::unit_at`).
    pub(crate) fn word_unit_at(&mut self, character: usize) -> Range<usize> {
        if self.is_secret_masked() {
            return 0..self.text.len();
        }

        self.editing.words.get(&self.text).unit_at(character)
    }

    /// Where a word movement or word deletion from the caret ends. Deletion
    /// shares the destinations so that Ctrl+Backspace removes exactly what
    /// Ctrl+Shift+Left would select.
    fn word_destination(&mut self, direction: WordDirection) -> usize {
        // Masking must hide segmentation as well as glyphs: a caret jump or a
        // word deletion would otherwise reveal spaces, punctuation and scripts
        // in the credential. Treat the entire masked value as a single word,
        // while keeping character editing and explicitly revealed text normal.
        if self.is_secret_masked() {
            return match direction {
                WordDirection::Backward => 0,
                WordDirection::Forward => self.text.len(),
            };
        }

        let words = self.editing.words.get(&self.text);

        match direction {
            WordDirection::Backward => words.previous(self.caret),
            WordDirection::Forward => words.next(self.caret, POLICY),
        }
    }

    pub fn clear_preedit(&mut self) {
        if self.editing.preedit.is_some() {
            self.bump_revision();
        }

        self.editing.break_coalescing();
        self.editing.preedit = None;
    }

    pub fn set_preedit(&mut self, text: String, cursor: Option<(usize, usize)>) {
        if !text.is_empty() || self.editing.preedit.is_some() {
            self.bump_revision();
        }

        if text.is_empty() {
            self.editing.preedit = None;
            return;
        }

        let cursor = cursor.map(|(begin, end)| {
            let begin = clamp_to_char_boundary(&text, begin.min(text.len()));
            let end = clamp_to_char_boundary(&text, end.min(text.len()));
            (begin, end)
        });

        self.editing.break_coalescing();
        self.editing.preedit = Some(PreeditState { text, cursor });
    }

    pub fn commit_preedit(&mut self, text: &str) {
        self.insert_text(text);
    }

    pub fn undo(&mut self) -> bool {
        self.editing.break_coalescing();
        let Some(entry) = self.editing.undo_stack.pop() else {
            return false;
        };

        let redo_entry = HistoryEntry {
            before: entry.before.clone(),
            after: entry.after.clone(),
            merge_kind: None,
        };

        self.restore_snapshot(entry.before);
        self.editing.redo_stack.push(redo_entry);
        true
    }

    /// Whether Undo has a saved edit; resetting the field's history clears it.
    pub fn can_undo(&self) -> bool {
        !self.editing.undo_stack.is_empty()
    }

    /// Whether an undone edit can be restored; a new edit clears redo history.
    pub fn can_redo(&self) -> bool {
        !self.editing.redo_stack.is_empty()
    }

    pub fn redo(&mut self) -> bool {
        self.editing.break_coalescing();
        let Some(entry) = self.editing.redo_stack.pop() else {
            return false;
        };

        let undo_entry = HistoryEntry {
            before: entry.before.clone(),
            after: entry.after.clone(),
            merge_kind: None,
        };

        self.restore_snapshot(entry.after);
        self.push_undo_entry(undo_entry);
        true
    }

    pub(crate) fn display_text(&self) -> String {
        let selection = self.selection_range();

        match &self.editing.preedit {
            Some(preedit) => {
                let mut display =
                    String::with_capacity(self.text.len() - selection.len() + preedit.text.len());
                display.push_str(&self.text[..selection.start]);
                display.push_str(&preedit.text);
                display.push_str(&self.text[selection.end..]);
                display
            }
            None => self.text.clone(),
        }
    }

    pub(crate) fn display_caret(&self) -> Option<usize> {
        let selection = self.selection_range();

        match &self.editing.preedit {
            Some(preedit) => preedit
                .cursor
                .map(|(begin, end)| {
                    let cursor = if begin == end { end } else { begin };
                    selection.start + cursor
                })
                .or(Some(selection.start + preedit.text.len())),
            None => Some(self.caret),
        }
    }

    pub(crate) fn preedit(&self) -> Option<&PreeditState> {
        self.editing.preedit.as_ref()
    }

    fn delete_range(&mut self, range: Range<usize>) {
        if range.is_empty() {
            return;
        }

        self.bump_revision();
        self.text.replace_range(range.clone(), "");
        self.caret = range.start;
        self.anchor = range.start;
        self.editing.preedit = None;
        self.editing.forget_column();
    }

    fn replace_range_with_merge(
        &mut self,
        range: Range<usize>,
        replacement: &str,
        merge_kind: Option<HistoryMergeKind>,
    ) {
        self.bump_revision();
        let before = self.snapshot();
        self.text.replace_range(range.clone(), replacement);
        let caret = range.start + replacement.len();
        self.caret = caret;
        self.anchor = caret;
        self.editing.preedit = None;
        self.editing.forget_column();
        self.finish_edit(before, merge_kind);
    }

    /// Every word deletion starts its own undo step, as each word command
    /// starts a new typing command in Blink (`TypingCommand`): two
    /// Ctrl+Backspaces undo one at a time, and a word deletion after
    /// character deletions does not join them. Character deletions in the same
    /// direction afterwards may still join the word's step, as in Blink.
    fn delete_word_range(&mut self, range: Range<usize>, merge_kind: HistoryMergeKind) {
        self.editing.break_coalescing();
        self.delete_range_with_merge(range, Some(merge_kind));
    }

    fn delete_range_with_merge(
        &mut self,
        range: Range<usize>,
        merge_kind: Option<HistoryMergeKind>,
    ) {
        let before = self.snapshot();
        self.delete_range(range);
        self.finish_edit(before, merge_kind);
    }

    fn finish_edit(&mut self, before: HistorySnapshot, merge_kind: Option<HistoryMergeKind>) {
        let after = self.snapshot();

        if before == after {
            return;
        }

        self.editing.redo_stack.clear();

        if let Some(last) = self.editing.undo_stack.last_mut()
            && merge_kind.is_some()
            && last.merge_kind == merge_kind
            && last.after == before
        {
            last.after = after;
            return;
        }

        self.push_undo_entry(HistoryEntry {
            before,
            after,
            merge_kind,
        });
    }

    fn push_undo_entry(&mut self, entry: HistoryEntry) {
        self.editing.undo_stack.push(entry);

        if self.editing.undo_stack.len() > MAX_HISTORY_ENTRIES {
            self.editing.undo_stack.remove(0);
        }
    }

    fn snapshot(&self) -> HistorySnapshot {
        HistorySnapshot {
            text: self.text.clone(),
            caret: self.caret,
            anchor: self.anchor,
        }
    }

    fn restore_snapshot(&mut self, snapshot: HistorySnapshot) {
        self.bump_revision();
        self.text = snapshot.text;
        self.caret = snapshot.caret;
        self.anchor = snapshot.anchor;
        self.editing.preedit = None;
        self.editing.forget_column();
    }
}

pub(crate) struct PreeditState {
    pub(crate) text: String,
    pub(crate) cursor: Option<(usize, usize)>,
}

#[derive(Clone, Eq, PartialEq)]
struct HistorySnapshot {
    text: String,
    caret: usize,
    anchor: usize,
}

#[derive(Clone)]
struct HistoryEntry {
    before: HistorySnapshot,
    after: HistorySnapshot,
    merge_kind: Option<HistoryMergeKind>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum HistoryMergeKind {
    Insert,
    Backspace,
    DeleteForward,
}

/// Logical text order, not screen direction.
#[derive(Clone, Copy)]
enum WordDirection {
    Backward,
    Forward,
}

#[cfg(test)]
mod tests {
    //! Pure whole-value edit history; input routing and layout are tested above
    //! this model. Each instance owns its value, caret, selection and history.

    use crate::{input::ImeSurrounding, platform::words::POLICY, text_input::TextInput};

    #[test]
    fn a_composition_excludes_the_selection_it_replaces_from_the_excerpt() {
        let mut input = TextInput::new("abcdef".into(), false);
        input.set_selection(2, 4);
        input.set_preedit("X".into(), None);
        let shared = input.ime_surrounding();
        assert_eq!(
            (shared.text(), shared.anchor(), shared.cursor()),
            ("abef", 2, 2)
        );
    }

    #[test]
    fn the_excerpt_is_reused_until_the_value_changes() {
        use std::rc::Rc;

        let mut input = TextInput::new("abc".into(), false);
        let first = input.ime_surrounding();
        assert!(Rc::ptr_eq(&first, &input.ime_surrounding()));

        input.set_caret(1, false);
        let moved = input.ime_surrounding();
        assert!(!Rc::ptr_eq(&first, &moved));
        assert_eq!(moved.cursor(), 1);

        // A replacement value never sees another value's excerpt, even with
        // an equal revision, length and selection.
        let replacement = TextInput::new("xyz".into(), false);
        assert_eq!(replacement.ime_surrounding().text(), "xyz");
    }

    /// A deletion computed against the field's current excerpt, as when the
    /// input method is up to date.
    fn delete_around_current(
        input: &mut TextInput,
        before: usize,
        after: usize,
    ) -> Result<bool, &'static str> {
        let seen = input.ime_surrounding();
        input.delete_surrounding(before, after, &seen)
    }

    #[test]
    fn a_late_deletion_removes_what_the_input_method_saw() {
        let shared = |text: &str, caret| ImeSurrounding::new(text.into(), caret, caret).unwrap();

        // The input method saw "abcdef" with the caret at the end; the caret
        // has moved to "abcd|ef" since. Its request still means "ef".
        let mut input = TextInput::new("abcdef".into(), false);
        input.set_caret(4, false);
        assert_eq!(
            input.delete_surrounding(2, 0, &shared("abcdef", 6)),
            Ok(true)
        );
        assert_eq!((input.text(), input.selection_range()), ("abcd", 4..4));

        // A range that no longer covers the caret is dropped.
        let mut input = TextInput::new("abcdef".into(), false);
        input.set_caret(1, false);
        assert!(
            input
                .delete_surrounding(2, 0, &shared("abcdef", 6))
                .is_err()
        );
        assert_eq!(input.text(), "abcdef");

        // So is a request against text that changed since.
        let mut input = TextInput::new("abcdef".into(), false);
        assert!(
            input
                .delete_surrounding(2, 0, &shared("abcdeX", 6))
                .is_err()
        );
        assert_eq!(input.text(), "abcdef");
    }

    #[test]
    fn secrets_share_no_surrounding_text_even_while_revealed() {
        let mut input = TextInput::new("hunter2".into(), false);
        assert_eq!(input.ime_surrounding().text(), "hunter2");

        input.set_secret(true);
        for visible in [false, true] {
            input.set_secret_visible(visible);
            assert_eq!(input.ime_surrounding(), Default::default());
            let seen = ImeSurrounding::new("hunter2".into(), 7, 7).unwrap();
            assert!(input.delete_surrounding(1, 0, &seen).is_err());
            assert_eq!(input.text(), "hunter2");
        }
    }

    #[test]
    fn surrounding_deletion_removes_both_sides_and_the_selection_in_one_step() {
        let mut input = TextInput::new("alpha beta gamma".into(), false);
        input.set_selection(6, 10);
        // "a " before "beta", "beta" itself and " ga" after it.
        assert_eq!(delete_around_current(&mut input, 2, 3), Ok(true));
        assert_eq!(input.text(), "alphmma");
        assert_eq!(input.selection_range(), 4..4);
        assert!(input.undo());
        assert_eq!(input.text(), "alpha beta gamma");
        assert_eq!(input.selection_range(), 6..10);

        // Nothing around a caret deletes nothing; around a selection, the
        // selection still goes, as in Chromium.
        assert_eq!(delete_around_current(&mut input, 0, 0), Ok(true));
        assert_eq!(input.text(), "alpha  gamma");
        assert_eq!(delete_around_current(&mut input, 0, 0), Ok(false));
    }

    #[test]
    fn surrounding_deletion_rejects_ranges_it_cannot_apply_exactly() {
        let mut input = TextInput::new("aé".into(), false);
        assert!(
            delete_around_current(&mut input, 4, 0).is_err(),
            "before the text"
        );
        assert!(
            delete_around_current(&mut input, 0, 1).is_err(),
            "after the text"
        );
        assert!(
            delete_around_current(&mut input, 1, 0).is_err(),
            "inside a character"
        );
        assert_eq!(input.text(), "aé");
        assert_eq!(delete_around_current(&mut input, 2, 0), Ok(true));
        assert_eq!(input.text(), "a");
    }

    #[test]
    fn surrounding_deletion_keeps_the_composition() {
        let mut input = TextInput::new("abc".into(), false);
        input.set_preedit("か".into(), None);
        assert_eq!(delete_around_current(&mut input, 1, 0), Ok(true));
        assert_eq!(input.text(), "ab");
        assert!(input.has_active_preedit());
    }

    #[track_caller]
    fn assert_undo_steps(input: &mut TextInput, steps: &[&str]) {
        for &step in steps {
            assert!(input.undo());
            assert_eq!(input.text(), step);
        }
    }

    #[test]
    fn every_word_deletion_is_its_own_undo_step() {
        let mut input = TextInput::new("alpha beta gamma".into(), false);
        input.backspace_word();
        input.backspace_word();
        assert_eq!(input.text(), "alpha ");
        assert_undo_steps(&mut input, &["alpha beta ", "alpha beta gamma"]);

        let mut input = TextInput::new("alpha beta gamma".into(), false);
        input.set_caret(0, false);
        input.delete_word_forward();
        input.delete_word_forward();
        // Windows deletes the space after a word too.
        let after_one = if POLICY.skip_spaces_forward {
            "beta gamma"
        } else {
            " beta gamma"
        };
        assert_undo_steps(&mut input, &[after_one, "alpha beta gamma"]);
    }

    #[test]
    fn a_word_deletion_does_not_join_preceding_character_deletions() {
        let mut input = TextInput::new("alpha beta gamma".into(), false);
        input.backspace();
        input.backspace_word();
        assert_eq!(input.text(), "alpha beta ");
        assert_undo_steps(&mut input, &["alpha beta gamm", "alpha beta gamma"]);
    }

    #[test]
    fn character_deletions_join_a_preceding_word_deletion() {
        // As in Blink, the word starts a step that later Backspaces continue.
        let mut input = TextInput::new("alpha beta gamma".into(), false);
        input.backspace_word();
        input.backspace();
        input.backspace();
        assert_eq!(input.text(), "alpha bet");
        assert_undo_steps(&mut input, &["alpha beta gamma"]);
    }

    #[test]
    fn whole_text_replacement_restores_the_original_caret_and_selection_on_undo() {
        let mut input = TextInput::new("zelda".into(), false);
        input.insert_text(" 3d");
        input.set_selection(2, 5);
        input.replace_text("Zelda 3D");

        assert_eq!(input.text(), "Zelda 3D");
        assert_eq!(input.display_caret(), Some("Zelda 3D".len()));
        assert!(!input.has_selection());

        assert!(input.undo());
        assert_eq!(input.text(), "zelda 3d");
        assert_eq!(input.anchor(), 2);
        assert_eq!(input.display_caret(), Some(5));

        assert!(input.redo());
        assert_eq!(input.text(), "Zelda 3D");
        assert!(!input.has_selection());

        assert!(input.undo());
        assert!(input.undo());
        assert_eq!(input.text(), "zelda");
        assert!(!input.can_undo());
    }

    #[test]
    fn identical_whole_text_replacement_separates_subsequent_typing() {
        let mut input = TextInput::new(String::new(), false);
        input.insert_text("zelda");
        input.replace_text("zelda");
        input.insert_text("!");

        assert!(input.undo());
        assert_eq!(input.text(), "zelda");

        assert!(input.undo());
        assert!(input.text().is_empty());
        assert!(!input.can_undo());
    }

    #[test]
    fn typing_after_undoing_a_whole_text_replacement_starts_a_new_edit() {
        let mut input = TextInput::new(String::new(), false);
        input.insert_text("zelda");
        input.replace_text("Zelda 3D");
        assert!(input.undo());
        assert_eq!(input.text(), "zelda");

        input.insert_text("!");
        assert!(input.undo());
        assert_eq!(input.text(), "zelda");

        assert!(input.undo());
        assert!(input.text().is_empty());
        assert!(!input.can_undo());
    }

    #[test]
    fn unchanged_selection_keeps_the_revision_but_clearing_composition_bumps_it() {
        let mut input = TextInput::new("alpha".into(), false);
        input.set_caret(2, false);
        let revision = input.revision();
        input.set_caret(2, false);
        input.set_caret(2, true);
        input.set_selection(2, 2);
        input.clear_selection();
        assert_eq!(input.revision(), revision);

        input.select_all();
        let revision = input.revision();
        input.select_all();
        input.set_selection(0, 5);
        assert_eq!(input.revision(), revision);

        input.set_preedit("marked".into(), Some((3, 3)));
        let revision = input.revision();
        input.set_selection(0, 5);
        assert_ne!(input.revision(), revision);
        assert!(!input.has_active_preedit());

        input.set_preedit("marked".into(), Some((3, 3)));
        let revision = input.revision();
        input.select_all();
        assert_ne!(input.revision(), revision);

        input.set_preedit("marked".into(), Some((3, 3)));
        let revision = input.revision();
        input.set_caret(5, false);
        assert_ne!(input.revision(), revision);
    }
}
