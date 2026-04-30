use std::{cell::RefCell, rc::Rc};

use livesplit_core::{
    Lang, Layout, LayoutEditor,
    layout::{LayoutSettings, LayoutState},
    settings::ImageCache,
    timing::Snapshot,
};

#[derive(Clone)]
pub struct SharedLayout(Rc<RefCell<SharedLayoutState>>);

struct SharedLayoutState {
    layout: Layout,
    editor: Option<LayoutEditor>,
}

impl SharedLayout {
    pub fn new(layout: Layout) -> Self {
        Self(Rc::new(RefCell::new(SharedLayoutState {
            layout,
            editor: None,
        })))
    }

    pub fn open_editor(&self) {
        let mut state = self.0.borrow_mut();
        if state.editor.is_none() {
            state.editor = Some(
                LayoutEditor::new(state.layout.clone())
                    .expect("shared layout should always create a non-empty editor"),
            );
        }
    }

    pub fn close_editor_and_commit(&self) {
        let mut state = self.0.borrow_mut();
        if let Some(editor) = state.editor.take() {
            state.layout = editor.close();
        }
    }

    pub fn close_editor_and_discard(&self) {
        self.0.borrow_mut().editor = None;
    }

    pub fn replace(&self, layout: Layout) {
        let mut state = self.0.borrow_mut();
        state.layout = layout;
        if state.editor.is_some() {
            state.editor = Some(
                LayoutEditor::new(state.layout.clone())
                    .expect("shared layout should always create a non-empty editor"),
            );
        }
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
        let mut state = self.0.borrow_mut();
        let editor = state
            .editor
            .as_mut()
            .expect("layout editor should be open when accessed");
        f(editor)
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
