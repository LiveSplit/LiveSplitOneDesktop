//! Keep both color stops at their authored precision and edit the selected one
//! through the shared picker. Stop selection controls its undo history and
//! never publishes an edit to the other stop.

use crate::ui::settings_table::fills::gradient::GradientControls;
use livesplit_gui::{
    ColorEditorHandle,
    widgets::{ColorPickerHandle, PickedColor},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Start,
    End,
}

impl Stop {
    fn index(self) -> usize {
        match self {
            Self::Start => 0,
            Self::End => 1,
        }
    }
}

/// Each stop owns its exact color. The shared editor retains the chosen
/// notation when switching and starts a new undo history for the new stop.
pub struct Fields {
    editor: ColorEditorHandle,
    handles: [ColorPickerHandle; 2],
    saved: [PickedColor; 2],
    selected: Stop,
}

impl Fields {
    pub fn new(colors: &GradientControls, editor: ColorEditorHandle) -> Self {
        Self {
            editor,
            handles: [colors.primary.clone(), colors.secondary.clone()],
            saved: [
                PickedColor::new(colors.primary.get()),
                PickedColor::new(colors.secondary.get()),
            ],
            selected: Stop::Start,
        }
    }

    pub fn apply(&mut self) {
        let index = self.selected.index();
        self.saved[index] = self.editor.draft();
        self.handles[index].set(self.saved[index].color());
    }

    pub fn select(&mut self, stop: Stop) {
        if self.selected != stop {
            self.selected = stop;
            self.editor.select(self.saved[stop.index()]);
        }
    }

    fn exchange_stops(&mut self) {
        self.saved.swap(0, 1);
        for (handle, draft) in self.handles.iter().zip(self.saved) {
            handle.set(draft.color());
        }
    }

    pub fn swap(&mut self) {
        self.exchange_stops();
        self.editor.select(self.saved[self.selected.index()]);
    }

    /// Rotation moves the selected color with its marker. Its editor already
    /// contains the correct draft, including any text undo history.
    pub fn reverse_for_rotation(&mut self) -> Stop {
        self.exchange_stops();
        self.selected = match self.selected {
            Stop::Start => Stop::End,
            Stop::End => Stop::Start,
        };
        self.selected
    }
}
