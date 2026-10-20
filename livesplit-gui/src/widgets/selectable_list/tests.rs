//! Windowless list construction, captured paint and reorder ownership compatibility.
//!
//! Fixtures own independent UI-thread models and CPU fonts/surfaces. Existing
//! private drag state supplies reorder scenes without native mouse events; tests
//! publish no preferences and add no runtime or production testing API.

use crate::{FrameRequest, theme::Appearance, widgets::selectable_list::*};
use skia_safe::{AlphaType, ColorType, FontMgr, ImageInfo, surfaces};
use std::{cell::Cell, ptr};
use winit::{
    event::KeyEvent,
    keyboard::{KeyLocation, NativeKeyCode, PhysicalKey},
};

// Bounded logical viewport and fractional list bounds contain six custom-height
// rows, exposing indentation and marker clipping without a native display.
const WIDTH: i32 = 480;
const HEIGHT: i32 = 240;
const ROW_BYTES: usize = WIDTH as usize * 4;
const INSET: f32 = 8.25;
const LIST_WIDTH: f32 = 407.5;
const LIST_HEIGHT: f32 = 210.5;
const ROW_HEIGHT: f32 = 31.5;
// Distinct fixture message values expose a lost or replaced callback capture.
const MESSAGE_OFFSET: usize = 100;

#[test]
fn row_navigation_clamps_and_preserves_first_arrow_and_placeholder_selection() {
    let mut widget = list(true, Appearance::Dark, false, None);
    widget.focus_first();

    for (initial, named, expected) in [
        (None, NamedKey::ArrowUp, 0),
        (None, NamedKey::ArrowDown, 1),
        (Some(0), NamedKey::ArrowUp, 0),
        (Some(5), NamedKey::ArrowDown, 5),
        (Some(3), NamedKey::ArrowDown, 4),
        (Some(4), NamedKey::ArrowDown, 5),
    ] {
        widget.handle.set_selected(initial);
        let event = key(named);
        let update = widget.handle_event(WidgetEvent::KeyboardInput(&event));
        assert_eq!(widget.handle.selected(), Some(expected));
        assert_eq!(update.needs_redraw, initial != Some(expected));
        assert!(update.message.is_none());
    }

    let home = key(NamedKey::Home);
    assert!(
        !widget
            .handle_event(WidgetEvent::KeyboardInput(&home))
            .needs_redraw
    );
    assert_eq!(widget.handle.selected(), Some(5));
    widget.handle.set_items_and_selected([], None);
    let down = key(NamedKey::ArrowDown);
    assert!(
        !widget
            .handle_event(WidgetEvent::KeyboardInput(&down))
            .needs_redraw
    );
    assert_eq!(widget.handle.selected(), None);
}

fn bounds() -> Rect {
    Rect::from_xywh(INSET, INSET, LIST_WIDTH, LIST_HEIGHT)
}

fn items() -> [SelectableListItem; 6] {
    [
        SelectableListItem::new("module.first"),
        SelectableListItem::new("module.選択").with_indent(1),
        SelectableListItem::new("module.group"),
        SelectableListItem::new("module.child").with_indent(1),
        SelectableListItem::new("module.slot").placeholder(true),
        SelectableListItem::new("module.last"),
    ]
}

fn style(appearance: Appearance) -> SelectableListStyle {
    let mut style = appearance.selectable_list_style();
    // Logical-pixel metrics distinguish supplied styles from themed defaults.
    style.font_size = 17.0;
    style.row_height = ROW_HEIGHT;
    style.padding_x = 11.0;
    style.indent_width = 19.0;
    style.border_width = 1.5;
    style.focused_border_width = 2.5;
    style.border_radius = 7.0;
    style
}

fn list(
    explicit: bool,
    appearance: Appearance,
    empty: bool,
    selected: Option<usize>,
) -> SelectableListWidget<usize> {
    let handle = SelectableListHandle::new(
        if empty {
            Vec::new()
        } else {
            Vec::from(items())
        },
        selected,
    );

    if explicit {
        SelectableListWidget::new_with_style(handle, style(appearance))
            .with_reorder_message(|target| target)
    } else {
        // Keep callback-before-style replacement observable. The initial fixture
        // palette is explicit; the final supplied style must replace it completely.
        SelectableListWidget::new_with_style(handle, Appearance::Dark.selectable_list_style())
            .with_reorder_message(|target| target)
            .with_style(style(appearance))
    }
}

fn paint(widget: &mut SelectableListWidget<usize>, fonts: &FontContext) -> Vec<u8> {
    let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT))
        .expect("the bounded list CPU surface allocates");
    surface.canvas().clear(Color::TRANSPARENT);
    widget
        .draw(surface.canvas(), fonts, false)
        .expect("the list draws on CPU");
    let mut pixels = vec![0; ROW_BYTES * HEIGHT as usize];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new(
            (WIDTH, HEIGHT),
            ColorType::RGBA8888,
            AlphaType::Premul,
            None
        ),
        &mut pixels,
        ROW_BYTES,
        (0, 0),
    ));
    pixels
}

fn assert_same(
    actual: &mut SelectableListWidget<usize>,
    reference: &mut SelectableListWidget<usize>,
    fonts: &FontContext,
) {
    assert!(
        paint(actual, fonts) == paint(reference, fonts),
        "list paint matches the fluent replacement path"
    );
    assert!(actual.handle.items() == reference.handle.items());
    assert_eq!(actual.handle.selected(), reference.handle.selected());
    assert_eq!(actual.handle.drag_state(), reference.handle.drag_state());
    assert_eq!(actual.hovered_index, reference.hovered_index);
    assert_eq!(actual.rect, reference.rect);
    assert_eq!(actual.focused_rect(), reference.focused_rect());
    assert_eq!(actual.cursor_icon(), reference.cursor_icon());
    assert_eq!(actual.frame_request(), FrameRequest::default());
    assert_eq!(reference.frame_request(), FrameRequest::default());
}

fn key(named: NamedKey) -> KeyEvent {
    KeyEvent {
        physical_key: PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
        logical_key: Key::Named(named),
        text: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
        key_without_modifiers: Key::Named(named),
        text_with_all_modifiers: None,
    }
}

#[test]
fn explicit_style_matches_original_measurement_paint_hover_and_keyboard_selection() {
    let fonts = FontContext::new(FontMgr::new());

    for appearance in [Appearance::Dark, Appearance::Light] {
        for (empty, selected) in [
            (false, None),
            (false, Some(1)),
            (false, Some(usize::MAX)),
            (true, None),
        ] {
            let mut actual = list(true, appearance, empty, selected);
            let mut reference = list(false, appearance, empty, selected);
            let measure = actual
                .measure(&fonts, WIDTH as f32)
                .expect("the explicit list measures");
            let expected = reference
                .measure(&fonts, WIDTH as f32)
                .expect("the replacement list measures");
            assert_eq!(
                (measure.width, measure.height),
                (expected.width, expected.height)
            );

            for widget in [&mut actual, &mut reference] {
                widget.layout(&fonts, bounds()).expect("the list lays out");
            }

            assert_same(&mut actual, &mut reference, &fonts);

            for widget in [&mut actual, &mut reference] {
                assert!(widget.focus_first());
                let selected = widget.handle.selected();
                let row = widget.row_rect(1);
                let update = widget.handle_event(WidgetEvent::PointerPosition {
                    position: row.center(),
                });
                assert!(update.message.is_none());
                assert_eq!(
                    widget.handle.selected(),
                    selected,
                    "pointer refresh does not select a row"
                );
                assert_eq!(widget.hovered_index, (!empty).then_some(1));
                assert_eq!(widget.handle.drag_state(), (false, None, None, None));
                widget.handle.set_selected(Some(0));
            }

            assert_same(&mut actual, &mut reference, &fonts);

            for (named, selected) in [
                (NamedKey::ArrowUp, 0),
                (NamedKey::ArrowDown, 1),
                (NamedKey::ArrowDown, 2),
                (NamedKey::ArrowDown, 3),
                (NamedKey::ArrowDown, 4),
                (NamedKey::ArrowDown, 5),
                (NamedKey::ArrowDown, 5),
                (NamedKey::ArrowUp, 4),
            ] {
                let key = key(named);
                let actual_update = actual.handle_event(WidgetEvent::KeyboardInput(&key));
                let expected_update = reference.handle_event(WidgetEvent::KeyboardInput(&key));
                assert_eq!(actual_update.needs_redraw, expected_update.needs_redraw);
                assert!(actual_update.message.is_none() && expected_update.message.is_none());
                assert_eq!(actual.handle.selected(), (!empty).then_some(selected));
                assert_same(&mut actual, &mut reference, &fonts);
            }

            for widget in [&mut actual, &mut reference] {
                widget.handle_event(WidgetEvent::CursorLeft);
                assert!(widget.clear_focus());
            }

            assert_same(&mut actual, &mut reference, &fonts);
        }
    }
}

#[test]
fn explicit_style_preserves_before_after_descendants_and_placeholder_reorder_paint() {
    let fonts = FontContext::new(FontMgr::new());

    for appearance in [Appearance::Dark, Appearance::Light] {
        // Moving before the first row, after a group including its child, and
        // into a placeholder exercise all three marker shapes.
        for (source, hovered, target) in [(5, 0, 0), (0, 2, 3), (0, 4, 4)] {
            let mut actual = list(true, appearance, false, Some(source));
            let mut reference = list(false, appearance, false, Some(source));

            for widget in [&mut actual, &mut reference] {
                widget
                    .layout(&fonts, bounds())
                    .expect("the reorder fixture lays out");
                widget.focus_first();
                widget
                    .handle
                    .begin_press(source, widget.row_rect(source).center());
                widget.handle.set_drag_origin(Some(source));
                let drag = widget.handle.drag_state();
                let update = widget.handle_event(WidgetEvent::PointerPosition {
                    position: widget.row_rect(hovered).center(),
                });
                assert!(update.message.is_none());
                assert_eq!(widget.handle.drag_state(), drag);
                assert_eq!(widget.reorder_drop_target(), Some(target));
                assert_eq!(widget.cursor_icon(), CursorIcon::Grabbing);
            }

            assert_same(&mut actual, &mut reference, &fonts);
        }
    }
}

// Callback observations belong to the fixture on one UI thread. The capture has
// no model/widget reference, so retaining it cannot form a strong ownership cycle.
struct ReorderCapture {
    calls: Rc<Cell<usize>>,
    drops: Rc<Cell<usize>>,
}

impl ReorderCapture {
    fn message(&self, target: usize) -> usize {
        self.calls.set(self.calls.get() + 1);
        MESSAGE_OFFSET + target
    }
}

impl Drop for ReorderCapture {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

#[test]
fn constructors_and_style_replacement_preserve_drag_model_and_reorder_callback_lifetime() {
    let fonts = FontContext::new(FontMgr::new());

    for explicit in [false, true] {
        let handle = SelectableListHandle::new(items(), Some(1));
        handle.begin_press(1, Point::new(INSET, INSET));
        handle.set_drag_origin(Some(1));
        let drag = handle.drag_state();
        let retained = handle.clone();
        let mut widget: SelectableListWidget<usize> = {
            // Construction must not borrow or reset a model the caller currently
            // owns, including an interaction already shared with an older tree.
            let _state = handle.0.borrow_mut();

            if explicit {
                SelectableListWidget::new_with_style(retained, style(Appearance::Dark))
            } else {
                SelectableListWidget::new_with_style(
                    retained,
                    Appearance::Dark.selectable_list_style(),
                )
                .with_style(style(Appearance::Dark))
            }
        };

        assert!(Rc::ptr_eq(&handle.0, &widget.handle.0));
        assert_eq!(widget.handle.drag_state(), drag);
        assert!(widget.on_drop.is_none() && widget.rect.is_empty());
        assert!(!widget.focused && !widget.focus_visible && widget.hovered_index.is_none());
        let calls = Rc::new(Cell::new(0));
        let drops = Rc::new(Cell::new(0));
        let capture = ReorderCapture {
            calls: calls.clone(),
            drops: drops.clone(),
        };
        widget = widget.with_reorder_message(move |target| capture.message(target));
        widget
            .layout(&fonts, bounds())
            .expect("the retained list lays out");
        widget.focus_first();
        widget.handle_event(WidgetEvent::PointerPosition {
            position: widget.row_rect(4).center(),
        });
        let cursor = widget.cursor_position;
        let callback = ptr::from_ref(
            widget
                .on_drop
                .as_ref()
                .expect("the fixture installed a callback")
                .as_ref(),
        );
        widget = widget.with_style(style(Appearance::Light));
        assert!(ptr::eq(
            callback,
            widget
                .on_drop
                .as_ref()
                .expect("style replacement retains the callback")
                .as_ref()
        ));
        assert!(Rc::ptr_eq(&handle.0, &widget.handle.0));
        assert_eq!(widget.handle.drag_state(), drag);
        assert_eq!(widget.rect, bounds());
        assert_eq!(widget.cursor_position, cursor);
        assert_eq!(widget.hovered_index, Some(4));
        assert!(widget.focused && widget.focus_visible);
        assert_eq!(calls.get(), 0);
        assert_eq!(drops.get(), 0);
        let target = widget
            .reorder_drop_target()
            .expect("the drag targets the placeholder");
        let message = widget.on_drop.as_ref().expect("the callback is retained")(target);
        assert_eq!(message, MESSAGE_OFFSET + 4);
        assert_eq!(calls.get(), 1);
        handle.set_items_and_selected([SelectableListItem::new("module.changed")], Some(0));
        assert_eq!(widget.handle.selected(), Some(0));
        assert_eq!(widget.handle.drag_state(), (false, None, None, None));
        let update = widget.handle_event(WidgetEvent::PointerPosition {
            position: widget.row_rect(0).center(),
        });
        assert!(update.needs_redraw && update.message.is_none());
        assert_eq!(widget.hovered_index, Some(0));
        assert_eq!(widget.frame_request(), FrameRequest::default());
        drop(widget);
        assert_eq!(drops.get(), 1);
    }
}
