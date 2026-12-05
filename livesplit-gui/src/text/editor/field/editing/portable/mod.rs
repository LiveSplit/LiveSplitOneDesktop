//! The portable engine's editing: keyboard edits, caret navigation, the
//! composition shown in the field and the undo history of the model's edits.

pub(crate) mod backspace;

use crate::{
    TextDragOrigin,
    graphics::text::{Affinity, TextDirection},
    interaction::events::ImeSurrounding,
    text::{
        boundaries::{clamp_to_char_boundary, next_grapheme_boundary, previous_grapheme_boundary},
        editor::{
            KillBuffer, Movement, TextInput,
            composition::{Clause, Cursor},
            field::editing::portable::backspace::backspace_start,
        },
        paragraph::{
            Paragraph,
            horizontal::{self, ArrowAction},
        },
        selection::TextUnits,
        words::{self, platform_policy::POLICY},
    },
};
use std::{
    cell::RefCell,
    ops::Range,
    rc::{Rc, Weak},
};

/// Undo steps a field keeps; the oldest is dropped beyond this.
const MAX_HISTORY_ENTRIES: usize = 128;

/// The model's editing state between events.
pub(crate) struct Editing {
    /// The input method's uncommitted text, shown in place of the selection.
    preedit: Option<PreeditState>,
    // Only a real drag creates a token. Releasing focus can clear the
    // selection; it must not lose the range a successful move will remove.
    exported: Option<(Weak<TextDragOrigin>, Range<usize>)>,
    undo_stack: Vec<HistoryEntry>,
    redo_stack: Vec<HistoryEntry>,
    /// Logical x of the column a run of vertical caret movements keeps, or
    /// None until a vertical movement sets it.
    preferred_x: Option<f32>,
    /// Which line the caret belongs to where its offset is both the end of
    /// one visual line and the start of the next, at a soft wrap: upstream
    /// is the end of the earlier line. Layout-aware placement (a click, a
    /// vertical or page movement, End) sets it; any other selection change
    /// or edit resets it to downstream together with the column, since only
    /// the layout knows where lines wrap.
    caret_affinity: Affinity,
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
            exported: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            preferred_x: None,
            caret_affinity: Affinity::Downstream,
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

    /// The selection changed by other means than a vertical movement: the
    /// column and the caret's affinity no longer apply.
    pub(crate) fn forget_column(&mut self) {
        self.preferred_x = None;
        self.caret_affinity = Affinity::Downstream;
    }

    /// The next edit starts its own undo step rather than extending the last.
    pub(crate) fn break_coalescing(&mut self) {
        if let Some(last) = self.undo_stack.last_mut() {
            last.merge_kind = None;
        }
    }

    pub(crate) fn invalidate_drag(&mut self) {
        self.exported = None;
    }

    pub(crate) fn reset_history(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }
}

impl TextInput {
    pub(crate) fn begin_text_drag(&mut self) -> Option<Rc<TextDragOrigin>> {
        if self.is_secret() {
            return None;
        }
        let origin = Rc::new(TextDragOrigin {
            text: self.selected_text()?,
        });
        self.editing.exported = Some((Rc::downgrade(&origin), self.selection_range()));
        Some(origin)
    }

    pub(crate) fn dragged_range(&self, origin: &Rc<TextDragOrigin>) -> Option<Range<usize>> {
        let (weak, range) = self.editing.exported.as_ref()?;
        std::ptr::eq(weak.as_ptr(), Rc::as_ptr(origin)).then(|| range.clone())
    }

    /// Insert at a shaped byte boundary as one undo step. A same-field move
    /// removes its source in this same transaction, including the selection
    /// restored by Undo and the inserted range selected by Redo.
    pub(crate) fn drop_text(&mut self, mut at: usize, text: &str, original: Option<Range<usize>>) {
        let before = self.snapshot();
        if let Some(range) = original {
            if at >= range.end {
                at -= range.len();
            }
            self.text.replace_range(range, "");
        }
        self.text.insert_str(at, text);
        self.set_selection(at, at + text.len());
        self.bump_revision();
        self.finish_edit(before, None);
    }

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

    /// The paragraph (LF-delimited line) containing `index`. Masking hides
    /// the value's structure, including LF, so a masked value is one
    /// paragraph: paragraph commands must not disclose hidden breaks through
    /// caret jumps or partial kill extents.
    pub(crate) fn paragraph_at(&self, index: usize) -> Range<usize> {
        if self.is_secret_masked() {
            0..self.text.len()
        } else {
            self.line_range_at(index)
        }
    }

    pub(crate) fn preferred_x(&self) -> Option<f32> {
        self.editing.preferred_x
    }

    pub(crate) fn set_preferred_x(&mut self, preferred_x: Option<f32>) {
        self.editing.preferred_x = preferred_x;
    }

    /// Which line the caret belongs to at a soft wrap (see `Editing`).
    pub(crate) fn caret_affinity(&self) -> Affinity {
        self.editing.caret_affinity
    }

    /// Set after placing the caret with the layout, which knows where lines
    /// wrap. The next other selection change or edit resets it.
    pub(crate) fn set_caret_affinity(&mut self, affinity: Affinity) {
        self.editing.caret_affinity = affinity;
    }

    pub fn move_left(&mut self, extend: bool) {
        self.move_character(Movement::Left, extend, None);
    }

    pub fn move_right(&mut self, extend: bool) {
        self.move_character(Movement::Right, extend, None);
    }

    pub(crate) fn move_character(
        &mut self,
        movement: Movement,
        extend: bool,
        paragraph: Option<&Paragraph>,
    ) {
        let action = ArrowAction::new(extend, self.has_selection().then_some(self.anchor));
        let target = if self.is_secret_masked() {
            // The bullets expose grapheme editing, never the writing direction
            // or paragraph boundaries of the underlying password.
            let previous = horizontal::backwards(movement, TextDirection::LTR);
            horizontal::logical_character(
                &self.text,
                self.caret,
                action.collapse_anchor(),
                previous,
            )
        } else {
            let direction = self.writing_direction();
            horizontal::character(
                horizontal::Body {
                    text: &self.text,
                    layout: paragraph,
                    direction,
                },
                self.caret,
                action,
                movement,
            )
        };
        self.set_caret(target, extend);
    }

    pub fn move_word_left(&mut self, extend: bool) {
        self.move_horizontal_word(Movement::WordLeft, extend);
    }

    pub fn move_word_right(&mut self, extend: bool) {
        self.move_horizontal_word(Movement::WordRight, extend);
    }

    pub(crate) fn move_horizontal_word(&mut self, movement: Movement, extend: bool) {
        let base = horizontal::Body {
            text: &self.text,
            layout: None,
            direction: self.writing_direction(),
        }
        .arrow_direction(self.caret, extend);
        let direction = if horizontal::backwards(movement, base) {
            WordDirection::Backward
        } else {
            WordDirection::Forward
        };
        // Blink's textarea stores each nonempty line in its own text node.
        // PreviousWordPosition can resolve back to the start of that node
        // on successive presses. Empty lines have only a break to cross.
        // This is a navigation rule; word deletion still joins lines.
        let target = if matches!(direction, WordDirection::Backward)
            && !self.is_secret_masked()
            && self.text[..self.caret].ends_with('\n')
            && self
                .text
                .as_bytes()
                .get(self.caret)
                .is_some_and(|&ch| ch != b'\n')
        {
            self.caret
        } else {
            self.word_destination(direction)
        };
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

        let view = self.ime_view();
        ImeSurrounding::around_selection_without(&self.text, view.gap, view.anchor, view.cursor)
    }

    /// The text the input method may know, as the value without `gap`, with
    /// the selection's ends in it. A composition replaces the selection, and
    /// surrounding text excludes the composition (text-input-v3), so the
    /// selected text is not part of it either: the caret sits where the
    /// selection began.
    fn ime_view(&self) -> ImeView {
        if self.editing.preedit.is_none() {
            return ImeView {
                gap: 0..0,
                anchor: self.anchor,
                cursor: self.caret,
            };
        }

        let selection = self.selection_range();
        ImeView {
            gap: selection.clone(),
            anchor: selection.start,
            cursor: selection.start,
        }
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
    /// request becomes a range of the field's text, through the excerpt's
    /// offset, which must still cover the current selection; it then deletes
    /// that range and the selection (Chromium's `ExtendSelectionAndDelete`).
    /// Sharing "abcdef" with the caret at the end and moving it to "abcd|ef"
    /// before a request for two bytes before the caret arrives deletes "ef",
    /// the text the input method meant.
    ///
    /// Unlike Chromium, which takes the excerpt's offsets on trust, the
    /// excerpt's text must still be where its offset says: offsets into text
    /// that changed since point at other characters. The excerpt need not be
    /// the one the field would share now. A long value's excerpt moves with
    /// the caret, and the input method's view follows its own edits, such as
    /// an earlier deletion the field has applied but not yet shared.
    ///
    /// Returns whether text changed, or why the request cannot apply: the
    /// excerpt's text must still be in place, the range must stay within it,
    /// cover the selection and end on character boundaries, and a secret
    /// never shared its text, so a request cannot refer to it.
    pub(crate) fn delete_surrounding(
        &mut self,
        before: usize,
        after: usize,
        seen: &ImeSurrounding,
    ) -> Result<bool, &'static str> {
        if self.is_secret() {
            return Err("the field shares no surrounding text");
        }

        let view = self.ime_view();

        if !seen.is_excerpt_of(&self.text, view.gap.clone()) {
            return Err("the text changed since the input method saw it");
        }

        // The request as a range of the text without the gap, and the
        // current selection in the same terms.
        let start = seen
            .cursor()
            .min(seen.anchor())
            .checked_sub(before)
            .ok_or("the range leaves the text")?;
        let end = seen
            .cursor()
            .max(seen.anchor())
            .checked_add(after)
            .filter(|&end| end <= seen.text().len())
            .ok_or("the range leaves the text")?;
        let (start, end) = (seen.offset() + start, seen.offset() + end);
        let (current_start, current_end) =
            (view.anchor.min(view.cursor), view.anchor.max(view.cursor));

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
        let cursor = cursor.map_or(Cursor::Caret(text.len()), |(start, end)| {
            Cursor::Hint(start, end)
        });
        self.set_styled_preedit(text, cursor, Vec::new());
    }

    /// The cursor positions the displayed caret or event-based selection.
    /// Clause styles can move independently. All offsets are UTF-8 bytes
    /// within this preedit and live only until the next update.
    pub(crate) fn set_styled_preedit(
        &mut self,
        text: String,
        cursor: Cursor,
        clauses: Vec<Clause>,
    ) {
        if !text.is_empty() || self.editing.preedit.is_some() {
            self.bump_revision();
            // The composition moves the caret within new text: an earlier
            // vertical column or soft-wrap side no longer describes it.
            self.editing.forget_column();
        }

        if text.is_empty() {
            self.editing.preedit = None;
            return;
        }

        let clamp = |at| clamp_to_char_boundary(&text, at);
        let cursor = match cursor {
            Cursor::Caret(at) => Cursor::Caret(clamp(at)),
            Cursor::Hint(start, end) => Cursor::Hint(clamp(start), clamp(end)),
        };

        self.editing.break_coalescing();
        self.editing.preedit = Some(PreeditState {
            text,
            cursor,
            clauses,
        });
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
            Some(preedit) => Some(selection.start + preedit.cursor.offset()),
            None => Some(self.caret),
        }
    }

    pub(crate) fn composing_text(&self) -> Option<&str> {
        self.preedit().map(|mark| mark.text.as_str())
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
        // Any intervening edit invalidates a promised source range. This
        // includes a same-field move, whose insertion already removed it.
        self.editing.invalidate_drag();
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
        self.editing.invalidate_drag();
        self.text = snapshot.text;
        self.caret = snapshot.caret;
        self.anchor = snapshot.anchor;
        self.editing.preedit = None;
        self.editing.forget_column();
    }
}

impl TextUnits<usize> for &mut TextInput {
    /// What a double-click at a pointer selects (see `Words::selection_at`).
    fn clicked_word(self, character: usize, policy: words::Policy) -> words::ClickUnit<usize> {
        // A masked value is one word, as for movement (see `word_destination`).
        if self.is_secret_masked() {
            return words::ClickUnit::new(0..self.text.len());
        }

        self.editing
            .words
            .get(&self.text)
            .selection_at(character, policy)
    }

    /// The unit a word-granular drag adds at a pointer (see `Words::unit_at`).
    fn word(self, character: usize) -> Range<usize> {
        if self.is_secret_masked() {
            return 0..self.text.len();
        }

        self.editing.words.get(&self.text).unit_at(character)
    }

    fn paragraph(self, caret: usize) -> Range<usize> {
        self.paragraph_at(caret)
    }
}

pub(crate) struct PreeditState {
    pub(crate) clauses: Vec<Clause>,
    pub(crate) text: String,
    pub(crate) cursor: Cursor,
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

/// The text an input method may know of a value: the value without `gap`,
/// with the selection's ends in that text (see `TextInput::ime_view`).
struct ImeView {
    gap: Range<usize>,
    anchor: usize,
    cursor: usize,
}

#[cfg(test)]
mod tests {
    //! Pure whole-value edit history; input routing and layout are tested above
    //! this model. Each instance owns its value, caret, selection and history.

    use crate::{
        interaction::events::ImeSurrounding,
        text::{editor::TextInput, words::platform_policy::POLICY},
    };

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
        let shared = |text: &str, caret| ImeSurrounding::new(text.into(), caret, caret, 0).unwrap();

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
    fn a_long_values_excerpt_is_placed_by_its_offset() {
        // In a repetitive value, the excerpts around 3000 and 3002 are equal
        // apart from where they start. A late request against the first means
        // the "b" before 3000, which no longer touches the caret at 3002.
        let value = "ab".repeat(4000);
        let mut input = TextInput::new(value.clone(), false);
        input.set_caret(3000, false);
        let seen = input.ime_surrounding();
        input.set_caret(3002, false);
        assert_eq!(seen.text(), input.ime_surrounding().text());
        assert!(input.delete_surrounding(1, 0, &seen).is_err());
        assert_eq!(input.text(), value);
    }

    #[test]
    fn a_stale_excerpt_whose_ends_fall_inside_a_character_is_rejected() {
        // The excerpt of 5000 bytes with the caret at the end starts at 1001.
        // Replacing the byte before that with a two-byte character puts the
        // excerpt's start inside it: the request no longer matches the text.
        let mut input = TextInput::new("a".repeat(5000), false);
        input.set_caret(5000, false);
        let seen = input.ime_surrounding();
        assert_eq!(seen.offset(), 1001);
        input.set_selection(1000, 1001);
        input.replace_selection("\u{E9}");
        input.set_caret(input.text().len(), false);

        assert!(input.delete_surrounding(1, 0, &seen).is_err());
        assert_eq!(input.text().len(), 5001);
    }

    #[test]
    fn consecutive_deletions_follow_the_input_methods_view() {
        // The caret at the end of 5000 bytes, and two deletions of the byte
        // before it before the field shares its text again: the input method
        // knows 3999 bytes, then the same excerpt one byte shorter.
        let mut input = TextInput::new("a".repeat(5000), false);
        input.set_caret(5000, false);
        let first = input.ime_surrounding();
        assert_eq!(first.text().len(), 3999);
        assert_eq!(input.delete_surrounding(1, 0, &first), Ok(true));

        let second = ImeSurrounding::new("a".repeat(3998), 3998, 3998, first.offset()).unwrap();
        assert_eq!(input.delete_surrounding(1, 0, &second), Ok(true));
        assert_eq!(input.text().len(), 4998);
    }

    #[test]
    fn a_deletion_during_a_composition_counts_without_the_replaced_selection() {
        // "cd" is selected and replaced by a composition: the input method
        // knows "ab|ef" and deletes the "b" before the caret.
        let mut input = TextInput::new("abcdef".into(), false);
        input.set_selection(2, 4);
        input.set_preedit("X".into(), None);
        let seen = input.ime_surrounding();
        assert_eq!((seen.text(), seen.cursor()), ("abef", 2));
        assert_eq!(input.delete_surrounding(1, 0, &seen), Ok(true));
        assert_eq!(input.text(), "aef");
        assert!(input.has_active_preedit());
    }

    #[test]
    fn secrets_share_no_surrounding_text_even_while_revealed() {
        let mut input = TextInput::new("hunter2".into(), false);
        assert_eq!(input.ime_surrounding().text(), "hunter2");

        input.set_secret(true);
        for visible in [false, true] {
            input.set_secret_visible(visible);
            assert_eq!(input.ime_surrounding(), Default::default());
            let seen = ImeSurrounding::new("hunter2".into(), 7, 7, 0).unwrap();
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
