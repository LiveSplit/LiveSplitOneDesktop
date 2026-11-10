use livesplit_core::{
    Lang, Layout, LayoutEditor,
    layout::{LayoutSettings, LayoutState},
    settings::ImageCache,
    timing::Snapshot,
};
use livesplit_gui::winit::dpi::LogicalSize;
use std::{cell::RefCell, mem, rc::Rc};

#[derive(Clone)]
pub struct SharedLayout(Rc<RefCell<SharedLayoutState>>);

struct SharedLayoutState {
    session: LayoutSession,
    is_modified: bool,
    editor_modified: bool,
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
    },
}

impl LayoutSession {
    fn new(layout: Layout) -> Self {
        Self::Closed(layout)
    }

    fn open(&mut self) {
        if let Self::Closed(layout) = self {
            let committed_layout = layout.clone();

            let editor = Box::new(
                LayoutEditor::new(layout.clone())
                    .expect("shared layout should always create a non-empty editor"),
            );
            *self = Self::Open {
                committed_layout,
                editor,
            };
        }
    }

    fn close_and_commit(&mut self) -> bool {
        match self {
            Self::Closed(_) => false,
            Self::Open { .. } => {
                let next = match mem::replace(self, Self::Closed(Layout::default())) {
                    Self::Open { editor, .. } => editor.close(),
                    Self::Closed(layout) => layout,
                };
                *self = Self::Closed(next);
                true
            }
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
            Self::Open { .. } => {
                let committed_layout = layout.clone();

                let editor = Box::new(
                    LayoutEditor::new(layout)
                        .expect("shared layout should always create a non-empty editor"),
                );

                Self::Open {
                    committed_layout,
                    editor,
                }
            }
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
            is_modified: false,
            editor_modified: false,
            preview_changed: false,
            window_size,
            saved_window_size: window_size,
        })))
    }

    pub fn open_editor(&self) {
        let mut state = self.0.borrow_mut();

        if !state.session.has_editor() {
            state.session.open();
            state.editor_modified = false;
            // The preview now outlines the editor's selected component.
            state.preview_changed = true;
        }
    }

    pub fn close_editor_and_commit(&self) {
        let mut state = self.0.borrow_mut();

        if state.session.close_and_commit() && state.editor_modified {
            state.is_modified = true;
        }

        state.editor_modified = false;
        // The selection outline disappears with the editor.
        state.preview_changed = true;
    }

    pub fn close_editor_and_discard(&self) {
        let mut state = self.0.borrow_mut();
        state.session.close_and_discard();
        state.editor_modified = false;
        // The committed layout replaces every edit, and the outline goes.
        state.preview_changed = true;
    }

    pub fn replace(&self, layout: Layout, window_size: LogicalSize<f64>) {
        let mut state = self.0.borrow_mut();
        state.session.replace_layout(layout);
        state.is_modified = false;
        state.editor_modified = false;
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

        if state.session.has_editor() {
            state.editor_modified = true;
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
        self.0.borrow().is_modified
    }

    pub fn window_size(&self) -> LogicalSize<f64> {
        self.0.borrow().window_size
    }

    pub fn set_window_size(&self, window_size: LogicalSize<f64>, scale_factor: f64) -> bool {
        let mut state = self.0.borrow_mut();

        if window_sizes_equivalent(state.window_size, window_size, scale_factor) {
            state.window_size = window_size;
            return false;
        }

        state.window_size = window_size;
        state.is_modified = state.editor_modified
            || !window_sizes_equivalent(state.window_size, state.saved_window_size, scale_factor);
        true
    }

    pub fn sync_window_size(&self, window_size: LogicalSize<f64>) -> bool {
        let mut state = self.0.borrow_mut();

        if state.window_size == window_size {
            return false;
        }

        state.window_size = window_size;
        true
    }

    pub fn mark_as_saved(&self) {
        let mut state = self.0.borrow_mut();
        state.saved_window_size = state.window_size;
        state.is_modified = false;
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

fn window_sizes_equivalent(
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
    use crate::shared_layout::*;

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
