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
    PopupCommandProducer, PopupSourceId, RichClipboard, diagnostics,
    graphics::{Point, Rect, text::Affinity},
    input::ModifiersState,
    markdown::{
        Document,
        selection::{Index, Selection},
    },
    text_input::editing::Focus,
    widgets::Column,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::Instant,
};

pub(crate) use geometry::{BlockLayout, Hit};
pub(crate) use paint::Paint;

/// Localized names supplied by the document's owner, never chosen by the widget.
#[derive(Clone, Copy)]
pub struct Labels {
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

struct Press {
    point: Point,
    when: Instant,
    count: u8,
    block: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Granularity {
    Character,
    Word,
    Paragraph,
}

enum Drag {
    Click {
        origin: Point,
    },
    Selection {
        initial: Selection,
        pointer: Point,
        granularity: Granularity,
    },
}

impl Drag {
    fn pointer(&self) -> Point {
        match self {
            Self::Click { origin } => *origin,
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
    popups: PopupCommandProducer,
    menu: PopupSourceId,
    menu_opened: bool,
    focus: Focus,
    modifiers: ModifiersState,
    pointer: Option<Point>,
    drag: Option<Drag>,
    press: Option<Press>,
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
    pub fn new(
        document: Arc<Document>,
        labels: Labels,
        popups: &PopupCommandProducer,
        clipboard: RichClipboard,
    ) -> Self {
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
            popups: popups.clone(),
            menu: PopupSourceId::new(),
            menu_opened: false,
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

    pub fn block(&self, block: usize) -> BlockSelection {
        BlockSelection {
            view: self.view.clone(),
            index: self.index.clone(),
            layout: self.layouts[block].clone(),
        }
    }

    fn release_at<T>(&mut self, content: &mut Column<T>, point: Option<Point>) -> Option<Drag> {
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

impl Drop for State {
    fn drop(&mut self) {
        if self.menu_opened
            && let Err(error) = self.popups.request_popup_close(&self.menu)
        {
            diagnostics::report(format_args!(
                "Cannot close Markdown selection menu: {error}"
            ));
        }
    }
}
