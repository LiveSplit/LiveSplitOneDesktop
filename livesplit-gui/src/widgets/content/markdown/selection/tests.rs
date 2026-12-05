//! Hermetic document selection and injected clipboard effects.

use crate::{
    PopupCommandQueue, RichClipboard,
    interaction::clipboard::RichText,
    text::{
        editor::EditCommand,
        markdown::{
            Document,
            selection::{Position, Selection},
        },
        words::platform_policy::POLICY,
    },
    widgets::{
        Column, Widget,
        content::markdown::selection::{Labels, State},
    },
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[track_caller]
fn laid_out(source: &str) -> State {
    use crate::{
        FontContext,
        appearance::theme::Appearance,
        graphics::{Rect, text::FontMgr},
        widgets::{MarkdownImageHandle, content::markdown::paragraph::ParagraphView},
    };

    let document = Arc::new(Document::parse(source));
    let queue = PopupCommandQueue::new();

    let mut state = State::new(
        document.clone(),
        Labels {
            link: crate::widgets::LinkMenuLabels {
                open: "fixture.open",
                copy_address: "fixture.address",
            },
            document: "fixture.doc",
            copy: "fixture.copy",
            select_all: "fixture.all",
        },
        RichClipboard::default(),
    );

    let fonts = FontContext::new(FontMgr::new());
    let mut y = 0.0;

    for block in 0..document.blocks.len() {
        let mut paragraph = ParagraphView::new(
            document.clone(),
            block,
            MarkdownImageHandle::default(),
            Appearance::Dark.markdown_style(),
            &queue.producer(),
            &mut |_, _| (),
        )
        .with_selection(state.block(block));
        let height = paragraph.measure(&fonts, 300.0).unwrap().height;
        paragraph
            .layout(&fonts, Rect::from_xywh(0.0, y, 300.0, height))
            .unwrap();
        y += height + 10.0;
    }

    state.rect = Rect::from_wh(300.0, y);
    state.set_viewport(Rect::from_wh(300.0, y));
    state
}

#[test]
fn each_markdown_block_aligns_at_its_reading_start_across_spans_and_line_breaks() {
    use crate::graphics::text::TextDirection;

    let state = laid_out(
        "Latin אבג\n\n123 **שלום** [abc](https://example.org/)  \nEnglish\n\nالعربية\n\n123\n\n- שלום",
    );
    let expected = [
        TextDirection::LTR,
        TextDirection::RTL,
        TextDirection::RTL,
        TextDirection::LTR,
        TextDirection::RTL,
    ];
    assert_eq!(state.layouts.len(), expected.len());

    for (block, direction) in expected.into_iter().enumerate() {
        let layout = state.layouts[block].borrow();
        let shape = layout.shape.as_ref().unwrap();
        let paragraph = &shape.paragraph;
        assert_eq!(state.index.direction(block), direction);
        assert_eq!(paragraph.line_number(), if block == 1 { 2 } else { 1 });
        for line in paragraph.get_line_metrics() {
            let gap = match direction {
                TextDirection::LTR => line.left,
                TextDirection::RTL => f64::from(paragraph.max_width()) - line.left - line.width,
            };
            assert!(
                gap.abs() <= 1.0,
                "block {block}, line {}, gap {gap}",
                line.line_number
            );
        }

        if block == 1 {
            let link = shape.links[0][0];
            assert!(link.left > paragraph.max_width() / 2.0);
            let hit = state.hit(layout.origin + link.center(), false).unwrap();
            let label = state.index.body(block).find("abc").unwrap();
            assert_eq!(hit.caret.block, block);
            assert!((label..=label + "abc".len()).contains(&hit.caret.offset));
        }
        if block == 4 {
            let (_, marker) = shape.positioned_marker(0.0).unwrap();
            assert!(marker.left >= paragraph.max_width());
            assert!(layout.origin.x + marker.right <= layout.rect.right);
        }
    }
}

#[test]
fn pointer_drag_crosses_blocks_and_cannot_activate_a_pending_link() {
    use crate::{ClickSettings, widgets::Event};
    use std::time::Instant;

    let mut state = laid_out("first [link label](https://example.org/)\n\nsecond paragraph");
    let start = state
        .caret(Position {
            block: 0,
            offset: 6,
        })
        .unwrap()
        .center();
    let end = state
        .caret(Position {
            block: 1,
            offset: 6,
        })
        .unwrap()
        .center();
    let mut content = Column::<()>::new();
    assert!(state.press_at(
        &mut content,
        start,
        ClickSettings::SINGLE,
        Instant::now(),
        None
    ));
    assert!(matches!(state.drag, Some(super::Drag::Click { .. })));
    state.drag_to(&mut content, end).unwrap();
    assert!(matches!(state.drag, Some(super::Drag::Selection { .. })));
    let fragment = state
        .index
        .fragment(&state.document, state.view.selection.get());
    assert_eq!(fragment.plain, "link label\n\nsecond");
    assert!(state.captures_pointer());
    let selection = state.view.selection.get();
    state.handle(&mut content, Event::PointerPosition { position: start });

    assert_eq!(
        state.view.selection.get(),
        selection,
        "passive hit refresh cannot drag a selection"
    );

    state.drag = None;
    assert!(!state.frame_request().animation);
    assert!(!state.captures_pointer());
}

#[cfg(not(native_text))]
#[test]
fn bidi_drag_recovers_its_original_anchor_after_crossing_a_block_and_returning() {
    use crate::{ClickSettings, graphics::Point};
    use std::time::Instant;

    let mut state = laid_out("abcאבג\n\nnext");
    let (press, inside) = {
        let layout = state.layouts[0].borrow();
        let shape = layout.shape.as_ref().unwrap();
        let right = layout.origin.x + shape.paragraph.longest_line();
        // Just inside the right edge of the trailing Hebrew run. Reaching
        // its first internal caret must extend from the inner, not outer,
        // insertion point even after Markdown's pending-click threshold.
        let press = Point::new(right - 1.0, layout.rect.center_y());
        let inside = state
            .caret(Position {
                block: 0,
                offset: "abcא".len(),
            })
            .unwrap()
            .center();
        (press, inside)
    };
    let other = state
        .caret(Position {
            block: 1,
            offset: 2,
        })
        .unwrap()
        .center();
    let mut content = Column::<()>::new();
    assert!(state.press_at(
        &mut content,
        press,
        ClickSettings::SINGLE,
        Instant::now(),
        None
    ));
    for (point, anchor) in [(inside, 3), (other, "abcאבג".len()), (inside, 3)] {
        state.drag_to(&mut content, point).unwrap();
        assert_eq!(
            state.view.selection.get().anchor,
            Position {
                block: 0,
                offset: anchor
            }
        );
    }
}

#[test]
fn double_and_triple_click_select_words_and_paragraphs_with_platform_timing() {
    use crate::ClickSettings;
    use std::time::{Duration, Instant};

    let mut state = laid_out("first bold word");
    let point = state
        .caret(Position {
            block: 0,
            offset: 7,
        })
        .unwrap()
        .center();
    let settings = ClickSettings::within_radius(Duration::from_millis(500), 4.0).unwrap();
    let now = Instant::now();
    let mut content = Column::<()>::new();
    state.press_at(&mut content, point, settings, now, None);

    state.press_at(
        &mut content,
        point,
        settings,
        now + Duration::from_millis(100),
        None,
    );

    let selected = |state: &State| {
        state
            .index
            .fragment(&state.document, state.view.selection.get())
            .plain
    };
    // Windows selects the spaces after a double-clicked word as well.
    let trailing = if POLICY.select_trailing_spaces {
        " "
    } else {
        ""
    };
    assert_eq!(selected(&state), format!("bold{trailing}"));

    // The move event itself starts directional extension. It need not reach
    // another character or pass the distance threshold used for link clicks.
    state.drag_to(&mut content, point).unwrap();
    assert_eq!(selected(&state), "bold");

    // Dragging extends by whole words and keeps the double-clicked one.
    let over = |state: &State, offset| state.caret(Position { block: 0, offset }).unwrap().center();
    let word = over(&state, 13);
    state.drag_to(&mut content, word).unwrap();
    assert_eq!(selected(&state), "bold word");
    let first = over(&state, 2);
    state.drag_to(&mut content, first).unwrap();
    assert_eq!(selected(&state), "first bold");
    state.drag_to(&mut content, point).unwrap();
    assert_eq!(selected(&state), "bold");
    assert_eq!(state.view.selection.get().focus.offset, 6);

    state.press_at(
        &mut content,
        point,
        settings,
        now + Duration::from_millis(200),
        None,
    );

    assert_eq!(
        state
            .index
            .fragment(&state.document, state.view.selection.get())
            .plain,
        "first bold word"
    );

    state.press_at(
        &mut content,
        point,
        settings,
        now + Duration::from_millis(300),
        None,
    );
    assert!(state.view.selection.get().is_empty());
    assert!(matches!(state.drag, Some(super::Drag::Click { .. })));
}

#[test]
fn double_click_release_only_extends_a_word_if_it_carries_a_final_move() {
    use crate::ClickSettings;
    use std::time::{Duration, Instant};

    let mut state = laid_out("first **bold** word");
    let point = state
        .caret(Position {
            block: 0,
            offset: 8,
        })
        .unwrap()
        .center();
    let left = state
        .caret(Position {
            block: 0,
            offset: 2,
        })
        .unwrap()
        .center();
    let settings = ClickSettings::within_radius(Duration::from_millis(500), 4.0).unwrap();
    let mut content = Column::<()>::new();
    let now = Instant::now();

    for (i, release) in [point, left].into_iter().enumerate() {
        let start = now + Duration::from_secs(i as u64);
        state.press_at(&mut content, point, settings, start, None);
        state.release_at(&mut content, Some(point));
        state.press_at(
            &mut content,
            point,
            settings,
            start + Duration::from_millis(50),
            None,
        );
        let clicked = state.view.selection.get();
        assert_eq!(
            clicked.focus.offset,
            if POLICY.select_trailing_spaces {
                11
            } else {
                10
            }
        );
        state.release_at(&mut content, Some(release));
        let selection = state.view.selection.get();

        if release == point {
            assert_eq!(selection, clicked);
        } else {
            assert_eq!((selection.anchor.offset, selection.focus.offset), (10, 0));
        }
        assert!(!state.captures_pointer());
    }
}

#[test]
fn selection_autoscroll_runs_only_outside_the_viewport_until_the_document_end() {
    use crate::{
        ClickSettings,
        graphics::{Point, Rect},
        widgets::Event,
    };

    use std::time::Instant;

    let mut state = laid_out("first paragraph\n\nsecond paragraph\n\nlast paragraph");
    let start = state.caret(Position::default()).unwrap().center();
    let first = state.layouts[0].borrow().rect;
    state.set_viewport(first);
    let mut content = Column::<()>::new();
    state.press_at(
        &mut content,
        start,
        ClickSettings::SINGLE,
        Instant::now(),
        None,
    );

    assert!(
        !state.frame_request().animation,
        "a click is not an autoscroll gesture"
    );

    let inside = Point::new(first.right - 1.0, first.center_y());
    state.drag_to(&mut content, inside).unwrap();
    assert!(!state.frame_request().animation);
    assert!(state.drag_frame::<()>().is_none());

    let outside = Point::new(first.center_x(), first.bottom + 5.0);
    state.drag_to(&mut content, outside).unwrap();
    assert!(state.pointer.is_some());
    assert!(state.frame_request().animation);
    assert!(state.drag_frame::<()>().unwrap().scroll_request.is_some());
    state.handle(&mut content, Event::CursorLeft);
    assert!(state.frame_request().animation);
    assert!(state.drag_frame::<()>().unwrap().scroll_request.is_some());

    state.set_viewport(Rect::new_empty());
    assert!(!state.frame_request().animation);
    assert!(state.drag_frame::<()>().is_none());
    state.set_viewport(first);
    assert!(state.frame_request().animation);

    // Layout changes during a scroll, while the physical pointer stays put.
    // Once the last block is under it, no further animation should be scheduled.
    state.layouts.last().unwrap().borrow_mut().rect = Rect::from_wh(300.0, first.bottom);
    let end = state.index.end();
    state.select(Position::default(), end);
    assert!(!state.frame_request().animation);
    state.clear_focus();
    assert!(!state.captures_pointer());
    assert!(!state.frame_request().animation);
}

struct Sink(Rc<RefCell<Vec<(String, String)>>>);

impl RichText for Sink {
    fn write(&mut self, plain: &str, html: Option<&str>) -> bool {
        self.0
            .borrow_mut()
            .push((plain.into(), html.unwrap().into()));
        true
    }
}

#[test]
fn native_context_menu_handoff_preserves_copy_but_logical_blur_discards_the_range() {
    use crate::widgets::Event;

    let mut state = laid_out("selected **formatted** text");
    let copies = Rc::new(RefCell::new(Vec::new()));
    state.clipboard = RichClipboard::with_writer(Sink(copies.clone()));
    let mut content = Column::<()>::new();
    state.select_all();
    let selected = state.view.selection.get();
    let target = state.editing(false).unwrap().target;

    // Publication has succeeded. Native popup activation must not invalidate
    // selection or the editing target before the result comes back to its owner.
    state.handle(&mut content, Event::WindowFocused(false));
    assert_eq!(state.view.selection.get(), selected);
    assert!(state.view.focused.get());
    assert!(target.is_live());
    state.copy();
    assert_eq!(copies.borrow()[0].0, "selected formatted text");
    assert!(copies.borrow()[0].1.contains("<strong>formatted</strong>"));
    state.handle(&mut content, Event::WindowFocused(true));
    assert_eq!(state.view.selection.get(), selected);

    let update = state.handle(&mut content, Event::Focused(false));
    assert!(update.needs_redraw);
    assert!(state.view.selection.get().is_empty());
    assert!(!target.is_live());
    assert!(state.editing(false).is_none());
    state.focus();
    assert!(!state.editing(false).unwrap().availability.can_copy);
    state.copy();
    assert_eq!(copies.borrow().len(), 1);
}

#[test]
fn shift_click_retains_its_origin_across_ancestor_pointer_focus_reconciliation() {
    use crate::{ClickSettings, interaction::events::ModifiersState};
    use std::time::Instant;

    let mut state = laid_out("first second third");

    let anchor = Position {
        block: 0,
        offset: 6,
    };

    state.focus();

    state.select(
        anchor,
        Position {
            block: 0,
            offset: 12,
        },
    );

    state.clear_focus();
    assert!(state.view.selection.get().is_empty());
    state.modifiers = ModifiersState::SHIFT;
    let point = state.caret(state.index.end()).unwrap().center();
    let mut content = Column::<()>::new();
    state.press_at(
        &mut content,
        point,
        ClickSettings::SINGLE,
        Instant::now(),
        None,
    );
    assert_eq!(state.view.selection.get().anchor, anchor);
    assert_eq!(state.view.selection.get().focus, state.index.end());
}

#[test]
fn read_only_commands_offer_rich_copy_but_cannot_change_the_document() {
    let document = Arc::new(Document::parse("# Heading\n\n**bold** and normal"));
    let mut state = State::new(
        document.clone(),
        Labels {
            link: crate::widgets::LinkMenuLabels {
                open: "fixture.open",
                copy_address: "fixture.address",
            },
            document: "fixture.document",
            copy: "fixture.copy",
            select_all: "fixture.all",
        },
        RichClipboard::default(),
    );

    let copies = Rc::new(RefCell::new(Vec::new()));
    state.clipboard = RichClipboard::with_writer(Sink(copies.clone()));
    let mut content = Column::<()>::new();
    state.command(&mut content, EditCommand::SelectAll);

    for command in [
        EditCommand::Cut,
        EditCommand::Paste,
        EditCommand::DeleteSelection,
        EditCommand::Undo,
        EditCommand::Redo,
        EditCommand::InsertNewline,
    ] {
        state.command(&mut content, command);
    }

    state.command(&mut content, EditCommand::Copy);
    assert_eq!(copies.borrow().len(), 1);
    assert_eq!(copies.borrow()[0].0, "Heading\n\nbold and normal");
    assert!(copies.borrow()[0].1.contains("<strong>bold</strong>"));
    assert_eq!(state.index.body(1), "bold and normal");
    let context = state.editing(false).unwrap();
    assert!(context.availability.can_copy && context.availability.can_select_all);

    assert!(
        !context.availability.can_cut
            && !context.availability.can_paste
            && !context.availability.can_delete
    );

    state.view.selection.set(Selection {
        anchor: Position::default(),
        focus: Position::default(),
    });
    state.command(&mut content, EditCommand::Copy);
    assert_eq!(copies.borrow().len(), 1);
}

/// Move the document's focus by `movement` from a collapsed selection at
/// `from`, returning the new focus.
#[track_caller]
fn moved(state: &mut State, from: Position, movement: crate::text::editor::Movement) -> Position {
    let mut content = Column::<()>::new();
    state.select(from, from);
    state.command(
        &mut content,
        EditCommand::Move {
            movement,
            extend: false,
        },
    );
    state.view.selection.get().focus
}

#[cfg(not(native_text))]
#[test]
fn repeated_right_at_oppositely_directed_paragraphs_follows_the_focused_block() {
    use crate::text::editor::Movement;

    let mut state = laid_out("Left to right.\n\nשלום עולם");
    let english_end = Position {
        block: 0,
        offset: "Left to right.".len(),
    };
    let hebrew_start = Position {
        block: 1,
        offset: 0,
    };
    let mut content = Column::<()>::new();
    // Both gestures revisit the break in Chrome's caret browsing. Each
    // paragraph is its own block, unlike the lines in a single textarea.
    for extend in [false, true] {
        state.select(english_end, english_end);
        for expected in [hebrew_start, english_end, hebrew_start] {
            state.command(
                &mut content,
                EditCommand::Move {
                    movement: Movement::Right,
                    extend,
                },
            );
            let selection = state.view.selection.get();
            assert_eq!(selection.focus, expected);
            assert_eq!(
                selection.anchor,
                if extend { english_end } else { expected }
            );
        }
    }
}

#[test]
fn up_and_down_follow_laid_out_lines_across_blocks_and_reach_the_ends() {
    use crate::text::editor::Movement;

    let mut state = laid_out("abcdef\n\nabcdef");
    let in_first = Position {
        block: 0,
        offset: 3,
    };

    // Equal text, so the column lands on the same offset in the next block.
    let below = moved(&mut state, in_first, Movement::Down);
    assert_eq!(
        below,
        Position {
            block: 1,
            offset: 3
        }
    );
    assert_eq!(moved(&mut state, below, Movement::Up), in_first);

    // Past the first and last lines: the document's start and end.
    assert_eq!(
        moved(&mut state, in_first, Movement::Up),
        Position::default()
    );
    assert_eq!(moved(&mut state, below, Movement::Down), state.index.end());
}

#[test]
fn the_end_of_a_wrapped_line_stays_on_it_for_the_next_vertical_move() {
    use crate::text::editor::Movement;

    // One long word wraps mid-word in the 300-pixel column.
    let source = format!("{}\n\nafter", "x".repeat(200));
    let mut state = laid_out(&source);
    let end = moved(&mut state, Position::default(), Movement::LineEnd);
    assert!(
        end.offset > 0 && end.offset < 200,
        "the first line ends inside the word"
    );

    // Down from the first line's end reaches the second line, not the third.
    let mut content = Column::<()>::new();
    state.command(
        &mut content,
        EditCommand::Move {
            movement: Movement::Down,
            extend: false,
        },
    );
    let below = state.view.selection.get().focus;
    assert_eq!(below.block, 0);
    assert!(below.offset > end.offset && below.offset <= 2 * end.offset);

    // Ctrl+Down passes the rest of the wrapped paragraph into the next one.
    let next = moved(&mut state, Position::default(), Movement::ParagraphDown);
    assert_eq!(next.block, 1);
}

#[test]
fn a_line_wrapped_at_a_space_ends_before_it_in_read_only_text() {
    use crate::text::editor::Movement;

    // Read-only text collapses the space a line wraps at, so the line ends
    // at its last word, unlike an editable field.
    let text = "abcd ".repeat(30);
    let mut state = laid_out(text.trim_end());
    let end = moved(&mut state, Position::default(), Movement::LineEnd);
    assert!(end.offset > 0 && end.offset < text.len() - 1, "it wraps");
    assert_eq!(&text[end.offset..end.offset + 1], " ", "before the space");
}

#[test]
fn moving_down_leaves_a_code_block_ending_in_a_line_break() {
    use crate::text::editor::Movement;

    // The code block's text ends in a line break, which opens an empty last
    // line: Down reaches it, then the paragraph after the block.
    let mut state = laid_out("```\nx\n```\n\nafter");
    assert_eq!(state.index.body(0), "x\n");
    let mut focus = Position::default();

    focus = moved(&mut state, focus, Movement::Down);
    assert_eq!(focus.block, 0);
    focus = moved(&mut state, focus, Movement::Down);
    assert_eq!(focus.block, 1);

    // Paragraph and page movement from the block also end.
    assert_eq!(
        moved(&mut state, Position::default(), Movement::ParagraphDown).block,
        1
    );
    assert_eq!(
        moved(&mut state, Position::default(), Movement::PageDown).block,
        1
    );
}

#[test]
fn paragraph_movement_lands_where_line_steps_through_the_block_would() {
    use crate::text::editor::Movement;

    // A paragraph wrapped over many lines: Ctrl+Down walks its lines without
    // placing the caret on each and lands where Down repeated until leaving
    // the paragraph would, in the next one at the same column.
    let source = format!("{}\n\n{}", "word ".repeat(400), "after ".repeat(20));
    let mut state = laid_out(&source);
    let start = Position {
        block: 0,
        offset: 2,
    };

    // One run of Down keeps the first column, as one Ctrl+Down does.
    let mut content = Column::<()>::new();
    state.select(start, start);
    loop {
        state.command(
            &mut content,
            EditCommand::Move {
                movement: Movement::Down,
                extend: false,
            },
        );

        if state.view.selection.get().focus.block != 0 {
            break;
        }
    }

    let by_lines = state.view.selection.get().focus;
    assert_eq!(by_lines.block, 1);
    assert_eq!(moved(&mut state, start, Movement::ParagraphDown), by_lines);
}

#[test]
fn vertical_movement_respects_the_platform_layout_of_a_unicode_line_separator() {
    use crate::text::editor::Movement;

    // AppKit keeps a second line here. Blink paints the separator inline,
    // so the first Down in that convention reaches the following block.
    let mut state = laid_out("x\u{2028}\n\nafter");
    assert!(state.index.body(0).ends_with('\u{2028}'));
    let mut focus = Position::default();

    if cfg!(native_text) {
        focus = moved(&mut state, focus, Movement::Down);
        assert_eq!(focus.block, 0);
    }
    focus = moved(&mut state, focus, Movement::Down);
    assert_eq!(focus.block, 1);
    assert_eq!(
        moved(&mut state, Position::default(), Movement::ParagraphDown).block,
        1
    );
    assert_eq!(
        moved(&mut state, Position::default(), Movement::PageDown).block,
        1
    );

    // Home follows the rendered line, including an empty one after a break.
    let end = Position {
        block: 0,
        offset: state.index.body(0).len(),
    };
    assert_eq!(
        moved(&mut state, end, Movement::LineStart),
        if cfg!(native_text) {
            end
        } else {
            Position::default()
        }
    );
}

#[test]
fn vertical_movement_passes_a_block_without_lines() {
    use crate::text::editor::Movement;

    // Skia lays a thematic break out without lines (Direct2D gives it one
    // empty line, which movement visits like any other). Down, PageDown and
    // Ctrl+Down from the paragraph above it continue below it, at the
    // column, rather than giving up and jumping to the document's end.
    let source = format!("a\n\n---\n\n{}", "after ".repeat(30));
    let mut state = laid_out(&source);
    let below = Position {
        block: 2,
        offset: 0,
    };

    let mut focus = Position::default();
    for _ in 0..2 {
        focus = moved(&mut state, focus, Movement::Down);
        assert_ne!(focus, state.index.end());

        if focus.block == 2 {
            break;
        }
    }
    assert_eq!(focus, below);

    let paragraph = moved(&mut state, Position::default(), Movement::ParagraphDown);
    assert!(
        paragraph.block >= 1 && paragraph.offset == 0,
        "{paragraph:?}"
    );

    let paged = moved(&mut state, Position::default(), Movement::PageDown);
    assert_eq!(paged.block, 2);
    assert!(
        paged.offset < state.index.body(2).len(),
        "not the document's end"
    );

    // And back up past the break.
    assert!(moved(&mut state, below, Movement::Up).block < 2);
}

#[test]
fn upward_movement_passes_blocks_without_lines_to_the_line_above() {
    use crate::{graphics::Rect, text::editor::Movement};

    // Two thematic breaks between "a" and the paragraph below, under more
    // paragraphs, so movement that gave up and fell back to the document's
    // start lands somewhere else than expected.
    let mut state = laid_out("p0\n\np1\n\np2\n\na\n\n---\n\n---\n\nafter");
    let below = Position {
        block: 6,
        offset: 0,
    };

    // Skia passes both breaks in one step; Direct2D gives each an empty
    // line, which Up visits first.
    let mut focus = below;
    for _ in 0..3 {
        focus = moved(&mut state, focus, Movement::Up);

        if focus.block < 4 {
            break;
        }
    }
    assert_eq!(
        focus,
        Position {
            block: 3,
            offset: 0
        }
    );

    // A page shorter than a line still moves one line.
    state.set_viewport(Rect::from_wh(300.0, 10.0));
    for movement in [Movement::ParagraphUp, Movement::PageUp] {
        let mut focus = below;
        for _ in 0..3 {
            focus = moved(&mut state, focus, movement);
            if focus.block < 4 {
                break;
            }
        }
        assert_eq!(
            focus,
            Position {
                block: 3,
                offset: 0
            },
            "{movement:?}"
        );
    }
}

#[test]
fn vertical_movement_starts_from_a_block_without_lines() {
    use crate::{graphics::Rect, text::editor::Movement};

    // The caret can be in a thematic break, as at the document's start or
    // end here. On Skia the break has no line to start from; movement
    // still leaves its row for the nearest line, rather than giving up and
    // jumping to the document's other end. A page shorter than a line
    // moves exactly one line.
    let mut state = laid_out("---\n\nfirst\n\nlast");
    state.set_viewport(Rect::from_wh(300.0, 10.0));

    for movement in [Movement::Down, Movement::PageDown, Movement::ParagraphDown] {
        assert_eq!(
            moved(&mut state, Position::default(), movement),
            Position {
                block: 1,
                offset: 0
            },
            "{movement:?}"
        );
    }

    let mut state = laid_out("first\n\nlast\n\n---");
    state.set_viewport(Rect::from_wh(300.0, 10.0));
    let end = state.index.end();

    for movement in [Movement::Up, Movement::PageUp, Movement::ParagraphUp] {
        assert_eq!(
            moved(&mut state, end, movement),
            Position {
                block: 1,
                offset: 0
            },
            "{movement:?}"
        );
    }
}

#[test]
fn a_page_moves_whole_lines_within_seven_eighths_of_the_view() {
    use crate::{graphics::Rect, text::editor::Movement};

    let source = (0..20)
        .map(|line| format!("line {line}"))
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut state = laid_out(&source);
    let view = 100.0;
    state.set_viewport(Rect::from_wh(300.0, view));
    let start = state.caret(Position::default()).unwrap().center_y();

    let paged = moved(&mut state, Position::default(), Movement::PageDown);
    let travelled = state.caret(paged).unwrap().center_y() - start;
    assert!(paged.block > 0);
    assert!(travelled <= view * 0.875, "{travelled}");

    // The next line would have been further than a page.
    let beyond = state
        .caret(Position {
            block: paged.block + 1,
            offset: 0,
        })
        .unwrap()
        .center_y();
    assert!(beyond - start > view * 0.875);
}

#[test]
fn a_selection_from_outside_starts_a_new_column() {
    use crate::text::editor::Movement;

    let mut state = laid_out("abcdef\n\nabcdef");

    // Down from the fifth column keeps that column for the run.
    let below = moved(
        &mut state,
        Position {
            block: 0,
            offset: 5,
        },
        Movement::Down,
    );
    assert_eq!(
        below,
        Position {
            block: 1,
            offset: 5
        }
    );

    // An assistive technology then selects near the start of the first
    // block: Down continues from there, not from the kept column.
    let mut content = Column::<()>::new();
    let chosen = Position {
        block: 0,
        offset: 1,
    };
    let update = state.select_from_outside::<()>(chosen, chosen);
    assert!(update.scroll_request.is_some(), "the new focus is revealed");
    state.command(
        &mut content,
        EditCommand::Move {
            movement: Movement::Down,
            extend: false,
        },
    );
    assert_eq!(
        state.view.selection.get().focus,
        Position {
            block: 1,
            offset: 1
        }
    );
}

#[test]
fn drag_preview_keeps_the_space_between_selected_glyphs_transparent() {
    use crate::{ClickSettings, graphics::Point, interaction::text_drag::fixtures::Receiver};
    use std::time::Instant;

    // Nonbreaking spaces survive Markdown's whitespace normalization. Grab
    // the middle of the gap so the image hotspot identifies a selected
    // pixel that must be transparent regardless of the font or display scale.
    let text = "M\u{a0}\u{a0}\u{a0}\u{a0}M";
    let mut state = laid_out(text);
    state.select_all();
    let selection = state.view.selection.get();
    let press = state
        .caret(Position {
            block: 0,
            offset: "M\u{a0}\u{a0}".len(),
        })
        .unwrap()
        .center();
    let receiver = Receiver::default();
    state.press_at(
        &mut Column::<()>::new(),
        press,
        ClickSettings::SINGLE,
        Instant::now(),
        Some(&receiver),
    );
    assert!(state.export_drag(press + Point::new(10.0, 0.0), Some(&receiver)));
    assert_eq!(state.view.selection.get(), selection);

    let drops = receiver.0.borrow();
    let image = drops[0].1.as_ref().unwrap();
    let width = image.size().width as usize;
    let gap = image.hotspot().x as usize;
    let pixels = image.pixels().as_chunks::<4>().0;
    assert!(pixels.chunks_exact(width).all(|row| row[gap][3] == 0));
    assert!(
        pixels
            .chunks_exact(width)
            .any(|row| row[..gap].iter().any(|p| p[3] > 0))
    );
    assert!(
        pixels
            .chunks_exact(width)
            .any(|row| row[gap + 1..].iter().any(|p| p[3] > 0))
    );
}

#[test]
fn dragging_a_selected_passage_preserves_text_and_clicking_it_places_the_caret() {
    use crate::{ClickSettings, graphics::Point, interaction::text_drag::fixtures::Receiver};
    use std::time::Instant;

    let mut state = laid_out("[first](https://example.org)\n\nGrüße 🎨");
    let mut content = Column::<()>::new();
    let receiver = Receiver::default();
    state.select_all();
    let press = state
        .caret(Position {
            block: 0,
            offset: 2,
        })
        .unwrap()
        .center();
    assert!(state.selected_at(press));
    assert!(!state.selected_at(Point::new(295.0, press.y)));
    for release in [true, false] {
        state.select_all();
        state.press_at(
            &mut content,
            press,
            ClickSettings::SINGLE,
            Instant::now(),
            Some(&receiver),
        );
        assert!(state.export_drag(press + Point::new(2.0, 1.0), Some(&receiver)));
        assert!(!state.view.selection.get().is_empty());
        if release {
            assert!(matches!(
                state.release_at(&mut content, Some(press)),
                Some(super::Drag::Export { .. })
            ));
            assert!(state.view.selection.get().is_empty());
            assert!(receiver.0.borrow().is_empty());
        } else {
            assert!(state.export_drag(press + Point::new(0.0, 5.0), Some(&receiver)));
            assert!(!state.export_drag(press + Point::new(0.0, 10.0), Some(&receiver)));
            assert!(state.release_at(&mut content, Some(press)).is_none());
            let drops = receiver.0.borrow();
            assert_eq!(drops.len(), 1);
            assert_eq!(drops[0].0, "first\n\nGrüße 🎨");
            let image = drops[0].1.as_ref().unwrap();
            assert!(image.pixels().as_chunks::<4>().0.iter().any(|p| p[3] > 0));
            assert!(image.size().width < 300 && image.size().height > 10);
        }
    }
}
