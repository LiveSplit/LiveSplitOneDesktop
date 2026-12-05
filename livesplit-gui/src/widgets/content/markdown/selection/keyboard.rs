//! Read-only document navigation and Copy/Select All execution.
//! Uses platform-translated editing intentions; mutation commands are inert.

use crate::{
    graphics::text::Affinity,
    interaction::{
        bindings::scroll,
        events::{ElementState, KeyEvent},
    },
    text::{
        editing::bindings as edit_bindings,
        editor::{EditCommand, Movement},
        markdown::selection::Position,
        paragraph::{
            LineEdge,
            horizontal::{self, ArrowAction},
        },
        words::platform_policy::POLICY,
    },
    widgets::{
        Column, Event, ScrollRequest, Update, Widget, content::markdown::selection::State,
        merge_updates,
    },
};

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

    pub fn key<T>(&mut self, content: &mut Column<T>, key: &KeyEvent) -> Update<T> {
        // The text and its embedded links have exclusive focus. Deliver the
        // physical key to a focused link before considering document defaults.
        let text_focus = self.view.focused.get();
        let child = if text_focus {
            Update::none()
        } else {
            content.handle_event(Event::KeyboardInput(key))
        };
        if child.owns_key() {
            return child.handled_key();
        }
        if key.state != ElementState::Pressed {
            return child;
        }

        // Leave physical reading keys to the scroll chain, including at a
        // document boundary. They must never relocate a selection or a link.
        if scroll::target(key, self.modifiers).is_some() {
            self.reveal = false;
            return child;
        }

        let command = edit_bindings::document_command_for_key(key, self.modifiers)
            .filter(|command| Self::handles_command(*command));
        if let Some(command) = command {
            merge_updates([child, self.command(content, command).handled_key()])
        } else {
            child
        }
    }

    pub fn command<T>(&mut self, content: &mut Column<T>, command: EditCommand) -> Update<T> {
        match command {
            EditCommand::Scroll(target) => {
                self.reveal = false;
                Update::scroll(target)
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

                if !keeps_column(movement) {
                    self.preferred_x = None;
                }

                let (next, affinity) = self.destination(movement, extend);
                self.select(if extend { selection.anchor } else { next }, next);
                self.affinity = affinity;
                Update {
                    scroll_request: self
                        .focus_caret()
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

/// Vertical movements keep the column of a run of them.
fn keeps_column(movement: Movement) -> bool {
    matches!(
        movement,
        Movement::Up
            | Movement::UpOrStart
            | Movement::Down
            | Movement::DownOrEnd
            | Movement::PageUp
            | Movement::PageDown
            | Movement::ParagraphUp
            | Movement::ParagraphDown
    )
}

impl State {
    /// Where `movement` takes the selection's focus, and the focus's
    /// affinity there.
    fn destination(&mut self, movement: Movement, extend: bool) -> (Position, Affinity) {
        let selection = self.view.selection.get();
        let position = selection.focus;
        let downstream = |position| (position, Affinity::Downstream);
        let body = horizontal::Body {
            text: self.index.body(position.block),
            layout: None,
            direction: Some(self.index.direction(position.block)),
        };

        match movement {
            Movement::Left | Movement::Right => {
                let collapse = !extend && !selection.is_empty();
                if collapse && selection.anchor.block != position.block {
                    let (start, end) = selection.ordered();
                    let direction = {
                        let first = self.layouts.get(start.block).map(|layout| layout.borrow());
                        let last = self.layouts.get(end.block).map(|layout| layout.borrow());
                        let endpoint = |pos: Position, layout| {
                            (
                                horizontal::Body {
                                    text: self.index.body(pos.block),
                                    layout,
                                    direction: Some(self.index.direction(pos.block)),
                                },
                                pos.offset,
                            )
                        };
                        horizontal::selection_direction(
                            endpoint(
                                start,
                                first
                                    .as_ref()
                                    .and_then(|l| l.shape.as_ref())
                                    .map(|s| &s.paragraph),
                            ),
                            endpoint(
                                end,
                                last.as_ref()
                                    .and_then(|l| l.shape.as_ref())
                                    .map(|s| &s.paragraph),
                            ),
                            body.block_direction(),
                        )
                    };
                    return downstream(if horizontal::backwards(movement, direction) {
                        start
                    } else {
                        end
                    });
                }
                let layout = self
                    .layouts
                    .get(position.block)
                    .map(|layout| layout.borrow());
                let paragraph = layout
                    .as_ref()
                    .and_then(|layout| layout.shape.as_ref())
                    .map(|shape| &shape.paragraph);
                let next = horizontal::character(
                    horizontal::Body {
                        layout: paragraph,
                        ..body
                    },
                    position.offset,
                    ArrowAction::new(extend, collapse.then_some(selection.anchor.offset)),
                    movement,
                );
                if !collapse && next == position.offset {
                    let backwards = horizontal::backwards(
                        movement,
                        body.arrow_direction(position.offset, extend),
                    );
                    if (backwards && position.offset == 0)
                        || (!backwards && position.offset == body.text.len())
                    {
                        return downstream(self.index.step(position, backwards));
                    }
                }
                downstream(Position {
                    offset: next,
                    ..position
                })
            }
            Movement::WordLeft | Movement::WordRight => {
                let base = body.arrow_direction(position.offset, extend);
                let target =
                    self.index
                        .step_word(position, horizontal::backwards(movement, base), POLICY);

                downstream(if extend {
                    POLICY.extended_focus(selection.anchor, position, target)
                } else {
                    target
                })
            }
            Movement::DocumentStart => downstream(Position::default()),
            Movement::DocumentEnd => downstream(self.index.end()),
            Movement::ParagraphStart => downstream(Position {
                offset: 0,
                ..position
            }),
            Movement::ParagraphEnd => downstream(Position {
                offset: self.index.body(position.block).len(),
                ..position
            }),
            // AppKit's paragraph stepping: to the block's start or end, and
            // from there to the adjacent block's.
            Movement::ParagraphBackward => downstream(Position {
                block: if position.offset == 0 {
                    position.block.saturating_sub(1)
                } else {
                    position.block
                },
                offset: 0,
            }),
            Movement::ParagraphForward => {
                let end = self.index.end().block;
                let block = if position.offset == self.index.body(position.block).len() {
                    (position.block + 1).min(end)
                } else {
                    position.block
                };

                downstream(Position {
                    block,
                    offset: self.index.body(block).len(),
                })
            }
            Movement::LineStart => self.line_edge(position, self.affinity, LineEdge::Start),
            Movement::LineEnd => self.line_edge(position, self.affinity, LineEdge::End),
            Movement::Up
            | Movement::UpOrStart
            | Movement::Down
            | Movement::DownOrEnd
            | Movement::PageUp
            | Movement::PageDown
            | Movement::ParagraphUp
            | Movement::ParagraphDown => self.vertical_destination(movement, extend),
        }
    }

    /// Line, page and paragraph movement through the laid-out lines, keeping
    /// the column. Past the document's first or last line the caret reaches
    /// its start or end, as in the fields.
    fn vertical_destination(&mut self, movement: Movement, extend: bool) -> (Position, Affinity) {
        let selection = self.view.selection.get();
        let down = matches!(
            movement,
            Movement::Down | Movement::DownOrEnd | Movement::PageDown | Movement::ParagraphDown
        );
        let paging = matches!(movement, Movement::PageUp | Movement::PageDown);

        // Paging from a selection without extending it starts at its edge in
        // that direction, as in Chromium; everything else starts at the focus.
        let (origin, affinity) = if paging && !extend && !selection.is_empty() {
            let (start, end) = selection.ordered();
            (if down { end } else { start }, Affinity::Downstream)
        } else {
            (selection.focus, self.affinity)
        };

        let Some(caret) = self.caret_with(origin, affinity) else {
            return (selection.focus, self.affinity);
        };
        let x = *self.preferred_x.get_or_insert(caret.left);

        let step = match movement {
            Movement::PageUp | Movement::PageDown => {
                let height = self.viewport.unwrap_or(self.rect).height();
                self.page_step(
                    origin,
                    affinity,
                    x,
                    down,
                    edit_bindings::caret_page_distance(height),
                )
            }
            Movement::ParagraphUp | Movement::ParagraphDown => {
                self.paragraph_step(origin, affinity, x, down)
            }
            _ => self.line_step(origin, affinity, x, down),
        };

        step.unwrap_or_else(|| {
            let edge = if down {
                self.index.end()
            } else {
                Position::default()
            };
            (edge, Affinity::Downstream)
        })
    }
}
