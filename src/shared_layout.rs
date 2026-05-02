use std::{cell::RefCell, rc::Rc};

use livesplit_core::{
    Lang, Layout, LayoutEditor,
    layout::{LayoutSettings, LayoutState},
    settings::ImageCache,
    timing::Snapshot,
};
use livesplit_gui::winit::dpi::LogicalSize;

// FIXME: This wraps layout/editor lifecycle in Rc<RefCell<_>>, so correctness
// depends on runtime borrowing and caller discipline instead of a stronger
// ownership/state model for "editor open vs closed".
#[derive(Clone)]
pub struct SharedLayout(Rc<RefCell<SharedLayoutState>>);

struct SharedLayoutState {
    layout: Layout,
    editor: Option<LayoutEditor>,
    is_modified: bool,
    editor_modified: bool,
    window_size: LogicalSize<f64>,
    saved_window_size: LogicalSize<f64>,
}

impl SharedLayout {
    pub fn new(layout: Layout, window_size: LogicalSize<f64>) -> Self {
        Self(Rc::new(RefCell::new(SharedLayoutState {
            layout,
            editor: None,
            is_modified: false,
            editor_modified: false,
            window_size,
            saved_window_size: window_size,
        })))
    }

    pub fn open_editor(&self) {
        let mut state = self.0.borrow_mut();
        if state.editor.is_none() {
            state.editor = Some(
                LayoutEditor::new(state.layout.clone())
                    .expect("shared layout should always create a non-empty editor"),
            );
            state.editor_modified = false;
        }
    }

    pub fn close_editor_and_commit(&self) {
        let mut state = self.0.borrow_mut();
        if let Some(editor) = state.editor.take() {
            state.layout = editor.close();
            if state.editor_modified {
                state.is_modified = true;
            }
        }
        state.editor_modified = false;
    }

    pub fn close_editor_and_discard(&self) {
        let mut state = self.0.borrow_mut();
        state.editor = None;
        state.editor_modified = false;
    }

    pub fn replace(&self, layout: Layout, window_size: LogicalSize<f64>) {
        let mut state = self.0.borrow_mut();
        state.layout = layout;
        if state.editor.is_some() {
            state.editor = Some(
                LayoutEditor::new(state.layout.clone())
                    .expect("shared layout should always create a non-empty editor"),
            );
        }
        state.is_modified = false;
        state.editor_modified = false;
        state.window_size = window_size;
        state.saved_window_size = window_size;
    }

    pub fn settings(&self) -> LayoutSettings {
        let state = self.0.borrow();
        if let Some(editor) = &state.editor {
            editor.settings()
        } else {
            state.layout.settings()
        }
    }

    pub fn with_editor_mut<R>(&self, f: impl FnOnce(&mut LayoutEditor) -> R) -> R {
        // FIXME: This encodes an important state invariant as an expect at the
        // call site boundary. Prefer an API that makes access impossible unless
        // the editor is actually open.
        let mut state = self.0.borrow_mut();
        let editor = state
            .editor
            .as_mut()
            .expect("layout editor should be open when accessed");
        f(editor)
    }

    pub fn mark_editor_modified(&self) {
        let mut state = self.0.borrow_mut();
        if state.editor.is_some() {
            state.editor_modified = true;
        }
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
        if let Some(editor) = shared.editor.as_mut() {
            editor.update_layout_state(state, image_cache, timer, lang);
        } else {
            shared.layout.update_state(state, image_cache, timer, lang);
        }
    }

    pub fn scroll_up(&self) {
        let mut shared = self.0.borrow_mut();
        if let Some(editor) = shared.editor.as_mut() {
            editor.scroll_up();
        } else {
            shared.layout.scroll_up();
        }
    }

    pub fn scroll_down(&self) {
        let mut shared = self.0.borrow_mut();
        if let Some(editor) = shared.editor.as_mut() {
            editor.scroll_down();
        } else {
            shared.layout.scroll_down();
        }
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
