//! Read-only document navigation and Copy/Select All execution.
//! Uses platform-translated editing intentions; mutation commands are inert.

use crate::{
    markdown::selection::Position,
    text_input::{EditCommand, Movement},
    widgets::{Column, ScrollRequest, Update, Widget, markdown::selection::State},
};
use skia_safe::Point;

impl State {
    /// Leave link activation and focus traversal to the content tree. Only
    /// navigation and read-only clipboard commands belong to the document.
    pub fn handles_command(command: EditCommand) -> bool {
        matches!(
            command,
            EditCommand::Move { .. }
                | EditCommand::Copy
                | EditCommand::SelectAll
                | EditCommand::Scroll(_)
        )
    }

    pub fn command<T>(&mut self, content: &mut Column<T>, command: EditCommand) -> Update<T> {
        match command {
            EditCommand::Scroll(target) => {
                self.reveal = false;
                Update {
                    scroll_request: Some(ScrollRequest::To(target)),
                    ..Update::none()
                }
            }
            EditCommand::Copy => {
                self.copy();
                Update::none()
            }
            EditCommand::SelectAll => {
                content.clear_focus();
                Update::redraw_if(self.select_all())
            }
            EditCommand::Move { movement, extend } => {
                content.clear_focus();
                self.focus();
                self.reveal = true;
                let selection = self.view.selection.get();
                let position = selection.focus;

                if !matches!(
                    movement,
                    Movement::Up
                        | Movement::UpOrStart
                        | Movement::Down
                        | Movement::DownOrEnd
                        | Movement::PageUp
                        | Movement::PageDown
                ) {
                    self.preferred_x = None;
                }

                let next = match movement {
                    Movement::Left | Movement::Right | Movement::WordLeft | Movement::WordRight => {
                        self.preferred_x = None;
                        let backwards = matches!(movement, Movement::Left | Movement::WordLeft);

                        if !extend && !selection.is_empty() {
                            let (start, end) = selection.ordered();

                            if backwards { start } else { end }
                        } else {
                            self.index.step(
                                position,
                                backwards,
                                matches!(movement, Movement::WordLeft | Movement::WordRight),
                            )
                        }
                    }
                    Movement::DocumentStart => Position::default(),
                    Movement::DocumentEnd => self.index.end(),
                    Movement::ParagraphStart => Position {
                        offset: 0,
                        ..position
                    },
                    Movement::ParagraphEnd => Position {
                        offset: self.index.body(position.block).len(),
                        ..position
                    },
                    Movement::ParagraphBackward => Position {
                        block: position.block.saturating_sub(1),
                        offset: 0,
                    },
                    Movement::ParagraphForward => Position {
                        block: (position.block + 1).min(self.index.end().block),
                        offset: 0,
                    },
                    Movement::LineStart | Movement::LineEnd => {
                        self.line_edge(position, movement == Movement::LineEnd)
                    }
                    Movement::Up
                    | Movement::UpOrStart
                    | Movement::Down
                    | Movement::DownOrEnd
                    | Movement::PageUp
                    | Movement::PageDown => {
                        if let Some(caret) = self.caret(position) {
                            let x = *self.preferred_x.get_or_insert(caret.left);

                            let backwards = matches!(
                                movement,
                                Movement::Up | Movement::UpOrStart | Movement::PageUp
                            );

                            let distance =
                                if matches!(movement, Movement::PageUp | Movement::PageDown) {
                                    self.viewport.unwrap_or(self.rect).height()
                                } else {
                                    caret.height()
                                };

                            self.hit(Point::new(
                                x,
                                caret.center_y() + if backwards { -distance } else { distance },
                            ))
                            .unwrap_or(position)
                        } else {
                            position
                        }
                    }
                };

                self.select(if extend { selection.anchor } else { next }, next);
                Update {
                    scroll_request: self
                        .caret(next)
                        .map(|rect| ScrollRequest::ByAndReveal { delta: 0.0, rect }),
                    ..Update::redraw()
                }
            }
            // Editing commands are intentionally consumed without mutation. The
            // model has no editing/history API, including from native menus.
            _ => Update::none(),
        }
    }
}
