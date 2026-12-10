//! Segment editing state, validation, deferred commits and selection mirroring.
//!
//! The window shell coordinates this editor and side-action enablement. Custom
//! table rendering and hit testing belong to the table widgets; callers keep
//! row-local text buffers and their shared handles confined to the UI thread.
//! Input models capture base styles at creation; best-time colors use their
//! originating read-only appearance reader at the existing style callback.
//! Explicit chrome refreshes also update system caret width in retained models.

pub mod selection;

pub mod validation;

pub mod table;

mod command;
use crate::{
    localization::{Label, LanguageHandle, resolve},
    ui::windows::editors::splits::{
        icon_menu::IconMenuAction, segments::selection::RunEditorStateExt,
        shell::style::segment_cell_input_style,
    },
};
pub use command::{EditorRowTarget, SegmentCommand};
use livesplit_core::{
    Lang, RunEditor, TimingMethod,
    run::editor::{
        RowState as RunEditorRow, SegmentState as RunEditorSegment, SelectionState,
        State as RunEditorState,
    },
    settings::ImageCache,
};
use livesplit_gui::{
    PopupResult, PopupSourceId, PopupValue,
    text_input::{TextInput, TextInputCaption, TextInputCaret, TextInputContent, TextInputStyle},
    theme::AppearanceHandle,
    widgets::{
        ButtonEnabledHandle, PopupMenuEntry, PopupMenuHandle, TextInputChrome, TextInputHandle,
    },
};
use std::{cell::RefCell, rc::Rc};

mod editor;

#[derive(Clone)]
pub struct SegmentActionHandles {
    pub remove: ButtonEnabledHandle,
    pub create_group: ButtonEnabledHandle,
    pub remove_group: ButtonEnabledHandle,
    pub move_up: ButtonEnabledHandle,
    pub move_down: ButtonEnabledHandle,
}

impl SegmentActionHandles {
    pub fn new() -> Self {
        Self {
            remove: ButtonEnabledHandle::new(false),
            create_group: ButtonEnabledHandle::new(false),
            remove_group: ButtonEnabledHandle::new(false),
            move_up: ButtonEnabledHandle::new(false),
            move_down: ButtonEnabledHandle::new(false),
        }
    }
}

#[derive(Clone)]
pub struct SegmentRowInputHandles {
    pub name: TextInputHandle<SegmentCellChrome>,
    pub split_time: TextInputHandle<SegmentCellChrome>,
    pub segment_time: TextInputHandle<SegmentCellChrome>,
    pub best_segment_time: TextInputHandle<SegmentCellChrome>,
    pub comparison_times: Vec<TextInputHandle<SegmentCellChrome>>,
}

impl SegmentRowInputHandles {
    /// Editable cells in visual column order, including every authored comparison.
    pub fn cells(&self) -> impl Iterator<Item = &TextInputHandle<SegmentCellChrome>> {
        [
            &self.name,
            &self.split_time,
            &self.segment_time,
            &self.best_segment_time,
        ]
        .into_iter()
        .chain(&self.comparison_times)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SegmentCellKind {
    GroupName,
    Name,
    SplitTime,
    SegmentTime,
    BestSegmentTime,
    ComparisonTime(usize),
}

impl SegmentCellKind {
    /// What a cell of this kind holds. Times line up at the end of their
    /// column with equally wide digits; names start at the leading edge.
    pub fn content(self) -> TextInputContent {
        match self {
            Self::GroupName | Self::Name => TextInputContent::Text,
            Self::SplitTime
            | Self::SegmentTime
            | Self::BestSegmentTime
            | Self::ComparisonTime(_) => TextInputContent::Number,
        }
    }
}

pub struct PendingSegmentCellCommit {
    pub row_index: usize,
    pub kind: SegmentCellKind,
    pub value: String,
}

/// UI-thread selection shared by the grid's cells and the run editor.
#[derive(Clone, Default)]
pub struct SelectedSegmentHandle(Rc<RefCell<SegmentSelection>>);

// Rows paint the selection last published by core. Moving focus records an
// intent separately so a blur can still commit against the previous selection.
#[derive(Default)]
struct SegmentSelection {
    states: Vec<SelectionState>,
    groups: Vec<bool>,
    pending_focus: Option<EditorRowTarget>,
}

impl SelectedSegmentHandle {
    pub fn is_group_selected(&self, index: usize) -> bool {
        // Core already computes group selection. Keep drawing O(1) per row
        // instead of rescanning all of a group's segments on every frame.
        self.0.borrow().groups.get(index).copied().unwrap_or(false)
    }

    /// Queue the last row entered before dispatch completes and drafts commit.
    pub fn request_focus(&self, target: EditorRowTarget) {
        self.0.borrow_mut().pending_focus = Some(target);
    }

    pub fn is_target_selected(&self, target: EditorRowTarget) -> bool {
        match target {
            EditorRowTarget::Segment(i) => self.selection_state(i).is_selected_or_active(),
            EditorRowTarget::Group(i) => self.is_group_selected(i),
        }
    }

    fn take_focus_change(&self) -> Option<EditorRowTarget> {
        let mut selection = self.0.borrow_mut();
        let target = selection.pending_focus.take()?;
        if let EditorRowTarget::Segment(index) = target
            && selection.states.get(index) == Some(&SelectionState::Active)
            && !selection.states.contains(&SelectionState::Selected)
        {
            return None;
        }
        Some(target)
    }

    pub fn selection_state(&self, index: usize) -> SelectionState {
        self.0
            .borrow()
            .states
            .get(index)
            .cloned()
            .unwrap_or(SelectionState::NotSelected)
    }

    fn sync_from_rows(&self, rows: &[RunEditorRow]) {
        let mut selection = self.0.borrow_mut();
        // A rebuild or explicit selection supersedes focus from the old grid.
        // Retain both buffers across updates, as each row shares this mirror.
        selection.pending_focus = None;
        selection.states.clear();
        selection.groups.clear();
        for row in rows {
            match row {
                RunEditorRow::Segment(segment) => selection.states.push(segment.selected.clone()),
                RunEditorRow::SegmentGroup(group) => selection.groups.push(group.selected),
            }
        }
    }

    #[cfg(test)]
    pub fn set_states(&self, selection_states: Vec<SelectionState>) {
        self.0.borrow_mut().states = selection_states;
    }
}

#[derive(Clone)]
pub struct SegmentCellChrome {
    /// Set when the table mounts the field. Rows share the column's localized
    /// heading or the comparison's authored name without painting it per cell.
    pub column_heading: Option<Rc<str>>,
    pub style: TextInputStyle,
    pub placeholder: String,
    pub highlight_as_best_segment: bool,
    pub invalid: bool,
    /// Mounted with the localized heading; shared by all editable time columns.
    validation_hint: Option<&'static str>,
    pub kind: SegmentCellKind,
    pub row_index: usize,
    pub selected_segment: SelectedSegmentHandle,
    pub stored_value: Rc<RefCell<String>>,
    pub pending_value: Rc<RefCell<Option<String>>>,
    // Only derived paint data is retained, never the application. Keep the reader
    // after the editing state so its lifetime does not reorder existing teardown.
    appearance: AppearanceHandle,
}

impl TextInputChrome for SegmentCellChrome {
    fn caption(&self) -> TextInputCaption<'_> {
        TextInputCaption::Placeholder(&self.placeholder)
    }

    fn accessibility_label(&self) -> &str {
        self.column_heading.as_deref().unwrap_or_default()
    }

    fn validation_error(&self) -> Option<&str> {
        self.validation_hint.filter(|_| self.invalid)
    }

    fn focus_on_accessible_edit(&self) -> bool {
        true
    }

    // Segment cells form the splits editor's grid: Up and Down move to the
    // same column in the neighboring row (the table body handles that). A
    // platform text editor (AppKit on macOS) would otherwise consume them to
    // move its caret within the one-line cell.
    fn vertical_navigation(&self) -> bool {
        true
    }

    fn style(&self, _input: &TextInput) -> TextInputStyle {
        let mut style = self.style.clone();
        style.invalid = self.invalid;
        let selected = if self.kind == SegmentCellKind::GroupName {
            self.selected_segment.is_group_selected(self.row_index)
        } else {
            self.selected_segment
                .selection_state(self.row_index)
                .is_selected_or_active()
        };

        if selected {
            style.colors.text = self.appearance.get().selected_text_color();
            // A selected row is filled with the accent color, which the
            // platform's accent-tinted caret (macOS) would vanish into. The
            // selected text color is chosen to contrast with that fill.
            style.caret = TextInputCaret::Text;
        }

        if self.highlight_as_best_segment {
            // Highlight colors are live, independently of the cached input style.
            // Non-highlighted cells need no appearance observation in this path.
            let appearance = self.appearance.get();
            style.colors.text = if selected {
                appearance.best_segment_selected_color()
            } else {
                appearance.best_segment_color()
            };
        }

        style
    }

    fn on_blur(&mut self, input: &mut TextInput) -> bool {
        let current_text = input.text();
        if current_text == self.stored_value.borrow().as_str() {
            self.pending_value.borrow_mut().take();
            self.invalid = false;
            return false;
        }

        // Segment table edits should only be applied once the user leaves the
        // field, so blur queues the pending value and the window consumes it on
        // the next update.
        *self.pending_value.borrow_mut() = Some(current_text.to_owned());
        false
    }
}

pub fn segment_row_input_handles_from_values(
    segment: &RunEditorSegment,
    selected_segment: SelectedSegmentHandle,
    appearance: &AppearanceHandle,
) -> SegmentRowInputHandles {
    // Borrow one read-only row snapshot so identity and its formatted values stay
    // together without a growing list of interchangeable positional strings.
    let row_index = segment.segment_index;
    SegmentRowInputHandles {
        name: segment_cell_input_handle(
            segment.name.clone(),
            SegmentCellKind::Name,
            row_index,
            selected_segment.clone(),
            false,
            appearance,
        ),
        split_time: segment_cell_input_handle(
            segment.split_time.clone(),
            SegmentCellKind::SplitTime,
            row_index,
            selected_segment.clone(),
            false,
            appearance,
        ),
        segment_time: segment_cell_input_handle(
            segment.segment_time.clone(),
            SegmentCellKind::SegmentTime,
            row_index,
            selected_segment.clone(),
            segment.segment_time == segment.best_segment_time,
            appearance,
        ),
        best_segment_time: segment_cell_input_handle(
            segment.best_segment_time.clone(),
            SegmentCellKind::BestSegmentTime,
            row_index,
            selected_segment.clone(),
            false,
            appearance,
        ),
        comparison_times: segment
            .comparison_times
            .iter()
            .cloned()
            .enumerate()
            .map(|(comparison_index, time)| {
                segment_cell_input_handle(
                    time,
                    SegmentCellKind::ComparisonTime(comparison_index),
                    row_index,
                    selected_segment.clone(),
                    false,
                    appearance,
                )
            })
            .collect(),
    }
}

fn segment_cell_input_handle(
    text: String,
    kind: SegmentCellKind,
    row_index: usize,
    selected_segment: SelectedSegmentHandle,
    highlight_as_best_segment: bool,
    appearance: &AppearanceHandle,
) -> TextInputHandle<SegmentCellChrome> {
    // Every cell owns the same cached chrome/editing state. A segment-time cell
    // differs only in its initial best-time flag; later synchronization owns it.
    TextInputHandle::new(
        SegmentCellChrome {
            column_heading: None,
            placeholder: String::new(),
            style: segment_cell_input_style(kind.content(), appearance.get()),
            highlight_as_best_segment,
            invalid: false,
            validation_hint: None,
            kind,
            row_index,
            selected_segment,
            stored_value: Rc::new(RefCell::new(text.clone())),
            pending_value: Rc::new(RefCell::new(None)),
            appearance: appearance.clone(),
        },
        text,
        false,
    )
}

pub fn build_segment_icon_menu_entries(has_explicit_icon: bool, lang: Lang) -> Vec<PopupMenuEntry> {
    vec![
        PopupMenuEntry::action(
            IconMenuAction::SetIcon.id(),
            resolve(Label::SetSegmentIcon, lang),
        ),
        if has_explicit_icon {
            PopupMenuEntry::action(
                IconMenuAction::RemoveIcon.id(),
                resolve(Label::RemoveSegmentIcon, lang),
            )
        } else {
            PopupMenuEntry::disabled_action(
                IconMenuAction::RemoveIcon.id(),
                resolve(Label::RemoveSegmentIcon, lang),
            )
        },
    ]
}

/// All rows use the same menu entries, but each opener has its own native
/// lifetime and result address. Keep only the last opening, so a late result
/// from a different row cannot edit the current row.
#[derive(Clone)]
pub struct SegmentIconMenu {
    pub handle: PopupMenuHandle,
    opener: Rc<RefCell<Option<(EditorRowTarget, PopupSourceId)>>>,
}

impl SegmentIconMenu {
    pub fn new() -> Self {
        Self {
            handle: PopupMenuHandle::new(Vec::new()),
            opener: Rc::default(),
        }
    }

    /// Rebuilding the table while a menu is visible must preserve its opener.
    /// Group and segment indices are distinct even when their numbers match.
    pub fn source_for(&self, row: EditorRowTarget) -> PopupSourceId {
        self.opener
            .borrow()
            .as_ref()
            .filter(|(target, _)| *target == row)
            .map(|(_, source)| source.clone())
            .unwrap_or_default()
    }

    pub fn prepare(
        &self,
        row: EditorRowTarget,
        source: &PopupSourceId,
        explicit: bool,
        lang: Lang,
    ) {
        self.handle
            .set_entries(build_segment_icon_menu_entries(explicit, lang));
        *self.opener.borrow_mut() = Some((row, source.clone()));
    }

    pub fn action(&self, result: &PopupResult) -> Option<(IconMenuAction, EditorRowTarget)> {
        let mut opener = self.opener.borrow_mut();
        let (target, source) = opener.as_ref()?;
        let PopupValue::Menu(id) = result.for_source(source)? else {
            return None;
        };
        let selection = (IconMenuAction::from_id(id)?, *target);
        *opener = None;
        Some(selection)
    }
}

/// Retained segment/group models and popup identities. The table only receives
/// their explicit handles; it cannot reach another feature or the window.
pub struct SegmentsEditor {
    pub action_buttons: SegmentActionHandles,
    pub selected_segment: SelectedSegmentHandle,
    pub segment_rows: Vec<SegmentRowInputHandles>,
    pub group_names: Vec<TextInputHandle<SegmentCellChrome>>,
    pub segment_icon_menu: SegmentIconMenu,
    // Both timing tabs use the same mounted cells. Only unfinished values
    // need separate storage per method; parsed times belong to the run draft.
    unfinished: [Vec<(TextInputHandle<SegmentCellChrome>, String)>; 2],
}

/// A stack-only edit session borrowing the core editor and image cache. It owns
/// no window, callback or new model; the borrow ends before shell reconstruction.
/// Keeping this scope explicit preserves the existing draft/selection ordering
/// without granting the feature access to sibling components.
pub struct SegmentsEdit<'a> {
    state: &'a mut SegmentsEditor,
    editor: &'a mut RunEditor,
    image_cache: &'a mut ImageCache,
    language: &'a LanguageHandle,
    appearance: &'a AppearanceHandle,
}

impl SegmentsEditor {
    /// One input row per segment of the run as the editor opened it.
    pub fn new(state: &RunEditorState, appearance: &AppearanceHandle) -> Self {
        // The initial root rebuild publishes core's selection before drawing.
        let selected_segment = SelectedSegmentHandle::default();

        let segment_rows = state
            .segments()
            .map(|segment| {
                segment_row_input_handles_from_values(segment, selected_segment.clone(), appearance)
            })
            .collect();

        Self {
            action_buttons: SegmentActionHandles::new(),
            selected_segment,
            segment_rows,
            group_names: Vec::new(),
            segment_icon_menu: SegmentIconMenu::new(),
            unfinished: Default::default(),
        }
    }

    /// Keep a partially typed time across a tab change. Unchanged cells
    /// take only a string comparison. No text is cloned for valid values.
    pub fn capture_unfinished(&mut self, method: TimingMethod, lang: Lang) {
        let saved = &mut self.unfinished[method as usize];
        saved.clear();
        for cell in self
            .segment_rows
            .iter()
            .flat_map(SegmentRowInputHandles::cells)
        {
            cell.with_field_mut(|field| {
                let text = field.input.text();
                if text != field.data.stored_value.borrow().as_str()
                    && !validation::segment_cell_text_is_valid(field.data.kind, text, lang)
                {
                    saved.push((cell.clone(), text.to_owned()));
                }
            });
        }
    }

    pub fn restore_unfinished(&mut self, method: TimingMethod) {
        for (cell, text) in self.unfinished[method as usize].drain(..) {
            cell.with_field_mut(|field| {
                field.input.set_text_and_reset_history(text);
                field.data.invalid = true;
            });
        }
    }

    /// The caller reassigned the rows or columns of the mounted cells.
    /// Their previous input no longer names a value in this grid.
    pub fn forget_unfinished(&mut self) {
        for drafts in &mut self.unfinished {
            drafts.clear();
        }
    }

    pub fn edit<'a>(
        &'a mut self,
        editor: &'a mut RunEditor,
        image_cache: &'a mut ImageCache,
        language: &'a LanguageHandle,
        appearance: &'a AppearanceHandle,
    ) -> SegmentsEdit<'a> {
        SegmentsEdit {
            state: self,
            editor,
            image_cache,
            language,
            appearance,
        }
    }
}

impl SegmentsEdit<'_> {
    fn editor_state(&mut self) -> RunEditorState {
        self.editor.state(self.image_cache, self.language.get())
    }
}
