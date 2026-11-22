//! Shares the timer layout and its editor preview on the UI thread. A save
//! records the displayed layout and size. Cancelling the editor restores the
//! committed content independently of any window resizes.

use livesplit_core::{
    Lang, Layout, LayoutEditor,
    layout::{LayoutSettings, LayoutState},
    settings::ImageCache,
    timing::Snapshot,
};
use livesplit_gui::dpi::LogicalSize;
use std::{cell::RefCell, mem, rc::Rc};

#[derive(Clone)]
pub struct SharedLayout(Rc<RefCell<SharedLayoutState>>);

/// Identifies the displayed document a runner was asked to save. Selection,
/// scrolling and animation affect presentation only. The size is part of the
/// document so returning to the same size preserves a prior decision.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LayoutRevision {
    content: u64,
    size: [f64; 2],
}

struct SharedLayoutState {
    session: LayoutSession,
    content_revision: u64,
    content_modified: bool,
    size_modified: bool,
    // Whether the timer window's rendering of the session is stale. A stopped
    // timer repaints only on request, and the editor's changes arrive in
    // another window (or one of its popups, like a color picker held open
    // while dragging), so they are recorded here for the application to turn
    // into a repaint instead of each input path having to remember it.
    preview_changed: bool,
    window_size: LogicalSize<f64>,
    saved_window_size: LogicalSize<f64>,
}

// LayoutSession keeps the runtime sharing model intact, but it collapses the
// editor lifecycle into one explicit state machine. That removes the old
// implicit invariant where `layout` and `editor: Option<_>` had to stay in sync
// across every method that touched them.
enum LayoutSession {
    Closed(Layout),
    Open {
        committed_layout: Layout,
        editor: Box<LayoutEditor>,
        changes: DraftChanges,
    },
}

// A saved draft and the layout restored by Cancel can differ. Remember which
// one was written even if more edits or resizes happen before the editor closes.
#[derive(Clone, Copy)]
enum DraftChanges {
    Unchanged,
    Edited,
    Saved,
}

impl LayoutSession {
    fn new(layout: Layout) -> Self {
        Self::Closed(layout)
    }

    fn open(&mut self) {
        if let Self::Closed(layout) = self {
            *self = Self::editing(mem::take(layout));
        }
    }

    fn editing(committed_layout: Layout) -> Self {
        // Keep the original for Cancel. Only the editor needs an independent
        // copy, including when a newly loaded layout replaces an open draft.
        let editor = Box::new(
            LayoutEditor::new(committed_layout.clone())
                .expect("shared layout should always create a non-empty editor"),
        );

        Self::Open {
            committed_layout,
            editor,
            changes: DraftChanges::Unchanged,
        }
    }

    fn close_and_commit(&mut self) -> DraftChanges {
        if let Self::Open { .. } = self {
            let Self::Open {
                editor, changes, ..
            } = mem::replace(self, Self::Closed(Layout::default()))
            else {
                unreachable!()
            };
            *self = Self::Closed(editor.close());
            changes
        } else {
            DraftChanges::Unchanged
        }
    }

    fn close_and_discard(&mut self) {
        if let Self::Open { .. } = self {
            let next = match mem::replace(self, Self::Closed(Layout::default())) {
                Self::Open {
                    committed_layout, ..
                } => committed_layout,
                Self::Closed(layout) => layout,
            };
            *self = Self::Closed(next);
        }
    }

    fn replace_layout(&mut self, layout: Layout) {
        *self = match self {
            Self::Closed(_) => Self::Closed(layout),
            Self::Open { .. } => Self::editing(layout),
        };
    }

    fn settings(&mut self) -> LayoutSettings {
        self.with_layout(|layout| layout.settings())
    }

    fn with_layout<R>(&mut self, f: impl FnOnce(&mut Layout) -> R) -> R {
        if let Self::Closed(layout) = self {
            return f(layout);
        }

        // Core exposes the edited layout only through close(). Temporarily
        // round-trip ownership for save/scroll operations, preserving selection
        // and the original cancel snapshot. This never runs on frame updates.
        let Self::Open {
            committed_layout,
            editor,
            changes,
        } = mem::replace(self, Self::Closed(Layout::default()))
        else {
            unreachable!()
        };

        let selected = editor
            .state(&mut ImageCache::new(), Lang::English)
            .selected_component;
        let mut layout = editor.close();
        let result = f(&mut layout);
        let mut editor = Box::new(LayoutEditor::new(layout).expect("edited layout is non-empty"));
        editor.select(selected as usize);
        *self = Self::Open {
            committed_layout,
            editor,
            changes,
        };

        result
    }

    fn try_with_editor_mut<R>(&mut self, f: impl FnOnce(&mut LayoutEditor) -> R) -> Option<R> {
        match self {
            Self::Closed(_) => None,
            Self::Open { editor, .. } => Some(f(editor)),
        }
    }

    fn has_editor(&self) -> bool {
        matches!(self, Self::Open { .. })
    }

    fn update_state(
        &mut self,
        state: &mut LayoutState,
        image_cache: &mut ImageCache,
        timer: &Snapshot,
        lang: Lang,
    ) {
        match self {
            Self::Closed(layout) => layout.update_state(state, image_cache, timer, lang),
            Self::Open { editor, .. } => {
                editor.update_layout_state(state, image_cache, timer, lang)
            }
        }
    }

    fn scroll_up(&mut self) {
        self.with_layout(Layout::scroll_up);
    }

    fn scroll_down(&mut self) {
        self.with_layout(Layout::scroll_down);
    }
}

impl SharedLayout {
    pub fn new(layout: Layout, window_size: LogicalSize<f64>) -> Self {
        Self(Rc::new(RefCell::new(SharedLayoutState {
            session: LayoutSession::new(layout),
            content_revision: 0,
            content_modified: false,
            size_modified: false,
            preview_changed: false,
            window_size,
            saved_window_size: window_size,
        })))
    }

    pub fn open_editor(&self) {
        let mut state = self.0.borrow_mut();

        if !state.session.has_editor() {
            state.session.open();
            // The preview now outlines the editor's selected component.
            state.preview_changed = true;
        }
    }

    pub fn close_editor_and_commit(&self) {
        let mut state = self.0.borrow_mut();

        match state.session.close_and_commit() {
            DraftChanges::Edited => state.content_modified = true,
            DraftChanges::Saved => state.content_modified = false,
            DraftChanges::Unchanged => {}
        }

        // The selection outline disappears with the editor.
        state.preview_changed = true;
    }

    pub fn close_editor_and_discard(&self) {
        let mut state = self.0.borrow_mut();
        if matches!(
            state.session,
            LayoutSession::Open {
                changes: DraftChanges::Edited | DraftChanges::Saved,
                ..
            }
        ) {
            state.content_revision = state.content_revision.wrapping_add(1);
        }
        state.session.close_and_discard();
        // The committed layout replaces every edit, and the outline goes.
        state.preview_changed = true;
    }

    pub fn replace(&self, layout: Layout, window_size: LogicalSize<f64>) {
        let mut state = self.0.borrow_mut();
        state.session.replace_layout(layout);
        state.content_revision = state.content_revision.wrapping_add(1);
        state.content_modified = false;
        state.size_modified = false;
        state.window_size = window_size;
        state.saved_window_size = window_size;
    }

    pub fn settings(&self) -> LayoutSettings {
        self.0.borrow_mut().session.settings()
    }

    pub fn try_with_editor_mut<R>(&self, f: impl FnOnce(&mut LayoutEditor) -> R) -> Option<R> {
        let mut state = self.0.borrow_mut();
        state.session.try_with_editor_mut(f)
    }

    /// Record an edit made through [`Self::try_with_editor_mut`]: the layout
    /// now differs from the saved one, and the timer must show it.
    pub fn mark_editor_modified(&self) {
        let mut state = self.0.borrow_mut();

        if let LayoutSession::Open { changes, .. } = &mut state.session {
            *changes = DraftChanges::Edited;
            state.content_revision = state.content_revision.wrapping_add(1);
            state.preview_changed = true;
        }
    }

    /// Record a selection change made through [`Self::try_with_editor_mut`].
    /// The layout is unchanged, but the timer outlines the selected component.
    pub fn mark_editor_selection_changed(&self) {
        let mut state = self.0.borrow_mut();

        if state.session.has_editor() {
            state.preview_changed = true;
        }
    }

    /// Whether the editor changed what the timer window shows since the last
    /// call, clearing the record.
    pub fn take_preview_changed(&self) -> bool {
        mem::take(&mut self.0.borrow_mut().preview_changed)
    }

    pub fn is_modified(&self) -> bool {
        self.modified_revision().is_some()
    }

    /// Identify the unsaved layout for a confirmation. A clean layout needs
    /// no decision, regardless of how many edits preceded the last save.
    pub fn modified_revision(&self) -> Option<LayoutRevision> {
        let state = self.0.borrow();
        let content_modified = match &state.session {
            LayoutSession::Open {
                changes: DraftChanges::Saved,
                ..
            } => false,
            LayoutSession::Open {
                changes: DraftChanges::Edited,
                ..
            } => true,
            _ => state.content_modified,
        };
        (content_modified || state.size_modified).then(|| LayoutRevision {
            content: state.content_revision,
            size: [state.window_size.width, state.window_size.height],
        })
    }

    pub fn window_size(&self) -> LogicalSize<f64> {
        self.0.borrow().window_size
    }

    pub fn set_window_size(&self, window_size: LogicalSize<f64>, scale_factor: f64) -> bool {
        let mut state = self.0.borrow_mut();

        if state.window_size == window_size {
            return false;
        }

        // Native drags may arrive one physical pixel at a time. Compare the
        // final size with the baseline even when successive events are within
        // the tolerance used for redraws.
        let changed =
            !sizes_match_within_physical_pixel(state.window_size, window_size, scale_factor);
        let size_modified =
            !sizes_match_within_physical_pixel(window_size, state.saved_window_size, scale_factor);
        let dirty_changed = state.size_modified != size_modified;
        state.window_size = window_size;
        state.size_modified = size_modified;
        changed || dirty_changed
    }

    pub fn sync_window_size(&self, window_size: LogicalSize<f64>) -> bool {
        let mut state = self.0.borrow_mut();

        if state.window_size == window_size {
            return false;
        }

        // Initial placement and DPI handoffs establish the clean size for
        // subsequent user drags. A pending user resize still has its own baseline.
        if !state.size_modified {
            state.saved_window_size = window_size;
        }
        state.window_size = window_size;
        true
    }

    pub fn mark_as_saved(&self) {
        let mut state = self.0.borrow_mut();
        state.saved_window_size = state.window_size;
        state.size_modified = false;
        // settings() serializes the displayed draft. If it differs from the
        // committed layout, cancelling will restore content that needs saving.
        state.content_modified = match &mut state.session {
            LayoutSession::Open {
                changes: changes @ (DraftChanges::Edited | DraftChanges::Saved),
                ..
            } => {
                *changes = DraftChanges::Saved;
                true
            }
            _ => false,
        };
    }

    pub fn update_state(
        &self,
        state: &mut LayoutState,
        image_cache: &mut ImageCache,
        timer: &Snapshot,
        lang: Lang,
    ) {
        let mut shared = self.0.borrow_mut();
        shared.session.update_state(state, image_cache, timer, lang);
    }

    pub fn scroll_up(&self) {
        let mut shared = self.0.borrow_mut();
        shared.session.scroll_up();
    }

    pub fn scroll_down(&self) {
        let mut shared = self.0.borrow_mut();
        shared.session.scroll_down();
    }
}

/// Native resize reports can differ by a physical pixel after scale conversion.
/// An unknown scale permits only equal logical sizes.
pub fn sizes_match_within_physical_pixel(
    left: LogicalSize<f64>,
    right: LogicalSize<f64>,
    scale_factor: f64,
) -> bool {
    let tolerance = if scale_factor.is_finite() && scale_factor > 0.0 {
        1.0 / scale_factor
    } else {
        0.0
    };

    (left.width - right.width).abs() <= tolerance && (left.height - right.height).abs() <= tolerance
}

#[cfg(test)]
mod tests {
    use crate::layout::shared::*;

    #[test]
    fn cancelling_an_edit_returns_the_original_component_storage() {
        for replace_while_open in [false, true] {
            let mut layout = Layout::default_layout(Lang::English);
            layout.components.truncate(2);
            let original = layout.components.as_ptr();
            let mut session = if replace_while_open {
                let mut session = LayoutSession::new(Layout::default_layout(Lang::English));
                session.open();
                session.replace_layout(layout);
                session
            } else {
                let mut session = LayoutSession::new(layout);
                session.open();
                session
            };

            session
                .try_with_editor_mut(LayoutEditor::duplicate_component)
                .unwrap();
            session.close_and_discard();
            let LayoutSession::Closed(restored) = session else {
                panic!("Cancel closes the editor");
            };
            assert_eq!(restored.components.len(), 2);
            // The editable copy may reallocate freely. Cancel should return
            // the original component vector, even for a newly opened file.
            assert_eq!(restored.components.as_ptr(), original);
        }
    }

    #[test]
    fn save_and_scroll_keep_editor_selection_and_cancel_snapshot() {
        let shared = SharedLayout::new(
            Layout::default_layout(Lang::English),
            LogicalSize::new(300.0, 500.0),
        );

        let original_count = shared.settings().components.len();
        shared.open_editor();
        shared.try_with_editor_mut(|editor| {
            editor.select(1);
            editor.duplicate_component();
        });
        let selected = shared
            .try_with_editor_mut(|editor| {
                editor
                    .state(&mut ImageCache::new(), Lang::English)
                    .selected_component
            })
            .unwrap();
        assert_eq!(shared.settings().components.len(), original_count + 1);
        shared.scroll_down();
        shared.scroll_up();

        assert_eq!(
            shared
                .try_with_editor_mut(|editor| editor
                    .state(&mut ImageCache::new(), Lang::English)
                    .selected_component)
                .unwrap(),
            selected
        );

        shared.close_editor_and_discard();
        assert_eq!(shared.settings().components.len(), original_count);
    }

    #[test]
    fn returning_to_the_saved_size_clears_only_resize_changes() {
        let saved = LogicalSize::new(300.0, 500.0);
        let larger = LogicalSize::new(350.0, 500.0);
        let shared = SharedLayout::new(Layout::default_layout(Lang::English), saved);

        for commit in [false, true] {
            shared.open_editor();
            shared.try_with_editor_mut(LayoutEditor::duplicate_component);
            shared.mark_editor_modified();
            if commit {
                shared.close_editor_and_commit();
            } else {
                shared.close_editor_and_discard();
            }

            let before_resize = shared.modified_revision();
            assert!(shared.set_window_size(larger, 1.0));
            assert!(shared.is_modified());
            assert_ne!(shared.modified_revision(), before_resize);
            assert!(shared.set_window_size(saved, 1.0));
            assert_eq!(shared.is_modified(), commit);
            assert_eq!(shared.modified_revision(), before_resize);
        }

        shared.mark_as_saved();
        assert!(!shared.is_modified());
    }

    #[test]
    fn single_pixel_drag_events_compare_with_the_synchronized_size() {
        let shared = SharedLayout::new(
            Layout::default_layout(Lang::English),
            LogicalSize::new(250.0, 500.0),
        );
        assert!(shared.sync_window_size(LogicalSize::new(300.0, 500.0)));
        for (width, dirty) in [
            (301.0, false),
            (302.0, true),
            (301.0, false),
            (300.0, false),
        ] {
            shared.set_window_size(LogicalSize::new(width, 500.0), 1.0);
            assert_eq!(shared.is_modified(), dirty);
        }
    }

    #[test]
    fn saving_a_draft_marks_the_layout_restored_by_cancel_as_modified() {
        for commit in [false, true] {
            let shared = SharedLayout::new(
                Layout::default_layout(Lang::English),
                LogicalSize::new(300.0, 500.0),
            );
            shared.open_editor();
            shared.try_with_editor_mut(LayoutEditor::duplicate_component);
            shared.mark_editor_modified();
            let saved = shared.settings().components.len();
            shared.mark_as_saved();
            assert!(!shared.is_modified());
            if commit {
                shared.close_editor_and_commit();
            } else {
                shared.close_editor_and_discard();
            }
            assert_eq!(shared.settings().components.len() == saved, commit);
            assert_eq!(shared.is_modified(), !commit);
        }
    }

    #[test]
    fn editor_changes_are_recorded_once_for_the_timer_preview() {
        let shared = SharedLayout::new(
            Layout::default_layout(Lang::English),
            LogicalSize::new(300.0, 500.0),
        );
        assert!(!shared.take_preview_changed());

        // Without an editor there is nothing to record.
        shared.mark_editor_modified();
        shared.mark_editor_selection_changed();
        assert!(!shared.take_preview_changed());

        shared.open_editor();
        assert!(shared.take_preview_changed());
        assert!(!shared.take_preview_changed());

        shared.try_with_editor_mut(|editor| editor.select(1));
        shared.mark_editor_selection_changed();
        assert!(shared.take_preview_changed());
        assert!(!shared.is_modified());

        shared.try_with_editor_mut(LayoutEditor::duplicate_component);
        shared.mark_editor_modified();
        assert!(shared.take_preview_changed());
        assert!(!shared.take_preview_changed());

        shared.close_editor_and_discard();
        assert!(shared.take_preview_changed());
    }
}
