//! Native page movement through actual fields and scroll containers, on CPU.
//!
//! Fixtures own fonts, surface and clipboard-free controllers. These tests check
//! command routing, immediate caret reveal and selection; AppKit key delivery and
//! the runtime's native windows are deliberately outside this windowless layer.

use crate::{
    FontContext, PopupCommandQueue,
    graphics::{Color, Rect, Surface, surfaces, text::FontMgr},
    text_input::{
        EditCommand, KillBuffer, Movement, TextInput as Model, TextInputStyle,
        controller_without_clipboard,
    },
    theme::{Appearance, FONT_SIZE_TEXT_BOX},
    widgets::{
        Event, Insets, ScrollPanel, ScrollViewport, Spacer, TableViewport, TableViewportColors,
        Widget,
        text_input::{TextInput, TextInputChrome, TextInputHandle},
    },
};

// Logical window units: enough visible rows for a page, with many more rows in
// the field. A nonzero origin catches content-local/window-local mixups.
const WIDTH: i32 = 400;
const HEIGHT: i32 = 200;
const HEADER_HEIGHT: f32 = 30.0;
const LINE: &str = "abé🔒中 xyz";
const COLUMN: &str = "abé";
const ROWS: usize = 40;

struct Chrome;

impl TextInputChrome for Chrome {
    fn label(&self) -> &str {
        ""
    }

    fn placeholder(&self) -> &str {
        ""
    }

    fn style(&self, _: &Model) -> TextInputStyle {
        Appearance::Dark.text_input_style(FONT_SIZE_TEXT_BOX)
    }
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Viewport,
    Panel,
    Table,
}

#[track_caller]
fn paint(widget: &mut dyn Widget<()>, surface: &mut Surface, fonts: &FontContext, bounds: Rect) {
    widget.layout(fonts, bounds).unwrap();
    widget.draw(surface.canvas(), fonts, true).unwrap();
}

#[test]
fn caret_page_commands_reveal_the_new_position_and_keep_the_selection_anchor() {
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_xywh(7.0, 11.0, WIDTH as f32 - 20.0, HEIGHT as f32 - 20.0);
    let queue = PopupCommandQueue::new();
    let buffer = KillBuffer::default();

    for kind in [Kind::Viewport, Kind::Panel, Kind::Table] {
        for extend in [false, true] {
            let model = TextInputHandle::new(Chrome, vec![LINE; ROWS].join("\n"), true);

            let mut input = TextInput::with_controller(
                model.clone(),
                &queue.producer(),
                controller_without_clipboard(),
            );

            assert!(Widget::<()>::focus_first(&mut input));
            let start = 3 * (LINE.len() + 1) + COLUMN.len();
            model.with_field_mut(|field| field.input.set_caret(start, false));
            let mut style = Appearance::Dark.panel_style();
            style.viewport_padding = 0.0;
            style.content_padding = Insets::default();

            let mut widget: Box<dyn Widget<()>> = match kind {
                Kind::Viewport => Box::new(ScrollViewport::new(style, input)),
                Kind::Panel => Box::new(ScrollPanel::new(style, input)),
                Kind::Table => Box::new(TableViewport::new(
                    style,
                    0.0,
                    Spacer::new(HEADER_HEIGHT),
                    input,
                    || TableViewportColors {
                        fill: Color::TRANSPARENT,
                        border: Color::TRANSPARENT,
                    },
                )),
            };

            let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT)).unwrap();
            paint(&mut *widget, &mut surface, &fonts, bounds);
            let before = widget.ime_cursor_area().unwrap();

            for (movement, later) in [(Movement::PageDown, true), (Movement::PageUp, false)] {
                let update = widget.handle_event(Event::Edit {
                    command: EditCommand::Move { movement, extend },
                    repeat: false,
                    kill_buffer: &buffer,
                    viewport: None,
                });
                assert!(update.needs_redraw, "{kind:?}");
                assert!(update.scroll_request.is_none());

                if later {
                    // Native bindings may deliver several commands before a
                    // frame; key repeat can also outpace painting. This round
                    // trip must not accumulate an extra scroll from old geometry.
                    for movement in [Movement::PageDown, Movement::PageUp] {
                        let update = widget.handle_event(Event::Edit {
                            command: EditCommand::Move { movement, extend },
                            repeat: true,
                            kill_buffer: &buffer,
                            viewport: None,
                        });
                        assert!(update.needs_redraw);
                        assert!(update.scroll_request.is_none());
                    }
                }

                model.with_field_mut(|field| {
                    let caret = field.input.display_caret().unwrap();
                    assert_eq!(caret > start, later);
                    assert_eq!(field.input.anchor(), if extend { start } else { caret });
                });
                paint(&mut *widget, &mut surface, &fonts, bounds);
                let area = widget.ime_cursor_area().unwrap();
                assert!(area.position.y >= bounds.top);
                assert!(area.position.y + area.size.1 <= bounds.bottom);

                // Line rounding may shift by part of one line. Merely revealing
                // the caret at the bottom would fail this relative-position check.
                assert!(
                    (area.position.y - before.position.y).abs() <= before.size.1,
                    "{kind:?} {movement:?}: {} -> {} (caret height {})",
                    before.position.y,
                    area.position.y,
                    before.size.1
                );
            }

            model.with_field_mut(|field| field.input.set_preedit("한".into(), Some((0, 3))));
            let update = widget.handle_event(Event::Edit {
                command: EditCommand::Move {
                    movement: Movement::PageDown,
                    extend,
                },
                repeat: false,
                kill_buffer: &buffer,
                viewport: None,
            });
            assert!(!update.needs_redraw);
            assert!(update.scroll_request.is_none());
            model.with_field_mut(|field| assert!(field.input.has_active_preedit()));
        }
    }
}

/// Windows and Linux deliver the Page keys as raw key presses, not as
/// interpreted commands; macOS fields interpret them natively instead.
#[cfg(not(target_os = "macos"))]
#[test]
fn raw_page_keys_reveal_the_caret_like_page_commands() {
    use crate::input::{ElementState, Key, KeyEvent, KeyLocation, NamedKey, PhysicalKey};

    let key = |named| {
        let logical_key = Key::Named(named);
        KeyEvent {
            physical_key: PhysicalKey::Unidentified,
            key_without_modifiers: logical_key.clone(),
            logical_key,
            text: None,
            location: KeyLocation::Standard,
            state: ElementState::Pressed,
            repeat: false,
            text_with_all_modifiers: None,
        }
    };
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_xywh(7.0, 11.0, WIDTH as f32 - 20.0, HEIGHT as f32 - 20.0);
    let queue = PopupCommandQueue::new();

    for kind in [Kind::Viewport, Kind::Panel, Kind::Table] {
        let model = TextInputHandle::new(Chrome, vec![LINE; ROWS].join("\n"), true);
        let mut input = TextInput::with_controller(
            model.clone(),
            &queue.producer(),
            controller_without_clipboard(),
        );
        assert!(Widget::<()>::focus_first(&mut input));
        let start = 3 * (LINE.len() + 1) + COLUMN.len();
        model.with_field_mut(|field| field.input.set_caret(start, false));
        let mut style = Appearance::Dark.panel_style();
        style.viewport_padding = 0.0;
        style.content_padding = Insets::default();

        let mut widget: Box<dyn Widget<()>> = match kind {
            Kind::Viewport => Box::new(ScrollViewport::new(style, input)),
            Kind::Panel => Box::new(ScrollPanel::new(style, input)),
            Kind::Table => Box::new(TableViewport::new(
                style,
                0.0,
                Spacer::new(HEADER_HEIGHT),
                input,
                || TableViewportColors {
                    fill: Color::TRANSPARENT,
                    border: Color::TRANSPARENT,
                },
            )),
        };

        // Each frame publishes the visible area through the containers, as
        // the window does, which a raw key press relies on.
        let window = Rect::from_wh(WIDTH as f32, HEIGHT as f32);
        let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT)).unwrap();
        paint(&mut *widget, &mut surface, &fonts, bounds);
        widget.set_viewport(window);

        // A few pages down the tall field: the caret moves a page at a time,
        // never to the field's end, and stays in view.
        for _ in 0..3 {
            let event = key(NamedKey::PageDown);
            let update = widget.handle_event(Event::KeyboardInput(&event));
            assert!(update.needs_redraw, "{kind:?}");
            assert!(update.scroll_request.is_none(), "{kind:?}");
            paint(&mut *widget, &mut surface, &fonts, bounds);
            widget.set_viewport(window);
            let area = widget.ime_cursor_area().unwrap();
            assert!(area.position.y >= bounds.top, "{kind:?}");
            assert!(area.position.y + area.size.1 <= bounds.bottom, "{kind:?}");
        }

        model.with_field_mut(|field| {
            let caret = field.input.display_caret().unwrap();
            assert!(
                caret > start && caret < field.input.text().len(),
                "{kind:?}"
            );
        });
    }
}

/// Linux kills with Ctrl+Shift+Backspace into the session's shared kill
/// buffer; Windows has no kill binding and macOS fields interpret keys
/// natively.
#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
#[test]
fn raw_page_keys_keep_the_shared_kill_buffer() {
    use crate::input::{
        ElementState, Key, KeyEvent, KeyLocation, ModifiersState, NamedKey, PhysicalKey,
    };

    let key = |named| {
        let logical_key = Key::Named(named);
        KeyEvent {
            physical_key: PhysicalKey::Unidentified,
            key_without_modifiers: logical_key.clone(),
            logical_key,
            text: None,
            location: KeyLocation::Standard,
            state: ElementState::Pressed,
            repeat: false,
            text_with_all_modifiers: None,
        }
    };
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_xywh(7.0, 11.0, WIDTH as f32 - 20.0, HEIGHT as f32 - 20.0);
    let queue = PopupCommandQueue::new();
    let shared = KillBuffer::default();
    let model = TextInputHandle::new(Chrome, vec![LINE; ROWS].join("\n"), true);
    let mut input = TextInput::with_controller(
        model.clone(),
        &queue.producer(),
        controller_without_clipboard(),
    )
    .with_kill_buffer(shared.clone());
    assert!(Widget::<()>::focus_first(&mut input));
    let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT)).unwrap();
    paint(&mut input, &mut surface, &fonts, bounds);

    // A page down, then a kill back to the line's start.
    let page = key(NamedKey::PageDown);
    assert!(Widget::<()>::handle_event(&mut input, Event::KeyboardInput(&page)).needs_redraw);
    let line_start = model.with_field_mut(|field| {
        let caret = field.input.display_caret().unwrap();
        field
            .input
            .set_caret(caret - caret % (LINE.len() + 1) + COLUMN.len(), false);
        caret - caret % (LINE.len() + 1)
    });
    Widget::<()>::handle_event(
        &mut input,
        Event::ModifiersChanged(ModifiersState::CONTROL | ModifiersState::SHIFT),
    );
    let kill = key(NamedKey::Backspace);
    assert!(Widget::<()>::handle_event(&mut input, Event::KeyboardInput(&kill)).needs_redraw);
    model.with_field_mut(|field| assert_eq!(field.input.display_caret(), Some(line_start)));

    // The killed text went to the shared buffer.
    let mut yanked = Model::new(String::new(), false);
    assert!(shared.yank_into(&mut yanked));
    assert_eq!(yanked.text(), COLUMN);
}
