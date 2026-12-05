//! Document-wide selection ownership and retained block geometry for Markdown.
//! The parent handles all selection commands. Paragraphs receive explicit UI-
//! thread handles to publish final geometry and read selection when painting;
//! no input or clipboard work is performed from layout/draw callbacks.

mod accessibility;
mod geometry;
mod input;
mod keyboard;
mod paint;
mod pointer;
#[cfg(test)]
mod tests;

use crate::{
    RichClipboard,
    graphics::{Point, Rect, text::Affinity},
    interaction::{events::ModifiersState, text_drag::Pending},
    text::{
        editor::editing::Focus,
        markdown::{
            Document,
            selection::{Index, Position, Selection},
        },
        selection::{Click, Gesture},
    },
    widgets::{Column, LinkMenuLabels, overlays::link_menu::DocumentActions},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

pub(crate) use geometry::BlockLayout;
pub(crate) use paint::Paint;

/// Localized names supplied by the document's owner, never chosen by the widget.
#[derive(Clone, Copy)]
pub struct Labels {
    pub link: LinkMenuLabels,
    pub document: &'static str,
    pub copy: &'static str,
    pub select_all: &'static str,
}

pub(crate) struct View {
    pub selection: Cell<Selection>,
    pub focused: Cell<bool>,
    pub window_active: Cell<bool>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            selection: Cell::default(),
            focused: Cell::new(false),
            window_active: Cell::new(true),
        }
    }
}

pub(crate) struct BlockSelection {
    pub view: Rc<View>,
    pub index: Arc<Index>,
    pub layout: Rc<RefCell<BlockLayout>>,
}

enum Drag {
    Export {
        pending: Pending,
        caret: Position,
        affinity: Affinity,
    },
    Click {
        origin: Point,
        gesture: Gesture<Position>,
    },
    Selection {
        gesture: Gesture<Position>,
        pointer: Point,
    },
}

impl Drag {
    fn pointer(&self) -> Point {
        match self {
            Self::Export { pending, .. } => pending.origin,
            Self::Click { origin, .. } => *origin,
            Self::Selection { pointer, .. } => *pointer,
        }
    }

    fn is_selecting(&self) -> bool {
        matches!(self, Self::Selection { .. })
    }
}

pub(crate) struct State {
    pub view: Rc<View>,
    pub index: Arc<Index>,
    pub layouts: Vec<Rc<RefCell<BlockLayout>>>,
    document: Arc<Document>,
    clipboard: RichClipboard,
    labels: Labels,
    focus: Focus,
    modifiers: ModifiersState,
    pointer: Option<Point>,
    drag: Option<Drag>,
    press: Option<Click>,
    pub rect: Rect,
    reveal: bool,
    preferred_x: Option<f32>,
    /// Which line the selection's focus belongs to at a soft wrap. Keyboard
    /// line movement and clicks set it after selecting; any other selection
    /// change resets it (see `select`).
    affinity: Affinity,
    viewport: Option<Rect>,
}

impl State {
    pub fn new(document: Arc<Document>, labels: Labels, clipboard: RichClipboard) -> Self {
        let index = Arc::new(Index::new(&document));
        let layouts = document
            .blocks
            .iter()
            .map(|_| Rc::new(RefCell::new(BlockLayout::default())))
            .collect();

        Self {
            view: Rc::new(View::default()),
            index,
            layouts,
            document,
            labels,
            clipboard,
            focus: Focus::default(),
            modifiers: ModifiersState::default(),
            pointer: None,
            drag: None,
            press: None,
            rect: Rect::new_empty(),
            reveal: false,
            preferred_x: None,
            affinity: Affinity::Downstream,
            viewport: None,
        }
    }

    pub fn menu_actions(&self) -> DocumentActions {
        DocumentActions {
            copy: (self.labels.copy, !self.view.selection.get().is_empty()),
            select_all: (self.labels.select_all, !self.index.is_empty()),
        }
    }

    pub fn block(&self, block: usize) -> BlockSelection {
        BlockSelection {
            view: self.view.clone(),
            index: self.index.clone(),
            layout: self.layouts[block].clone(),
        }
    }

    fn release_at<T>(&mut self, content: &mut Column<T>, point: Option<Point>) -> Option<Drag> {
        if let Some(Drag::Export {
            caret, affinity, ..
        }) = self.drag
        {
            self.select(caret, caret);
            self.affinity = affinity;
            return self.drag.take();
        }
        // A release can carry a final move coalesced by the OS. Only extend
        // for that move: a stationary double-click keeps its click selection.
        if let Some(point) = point
            && self
                .drag
                .as_ref()
                .is_some_and(|drag| drag.pointer() != point)
        {
            self.drag_to(content, point);
        }

        self.drag.take()
    }
}
