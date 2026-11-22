//! Windowless list construction, captured paint and reorder ownership compatibility.
//!
//! Fixtures own independent UI-thread models and CPU fonts/surfaces. Existing
//! private drag state supplies reorder scenes without native mouse events; tests
//! publish no preferences and add no runtime or production testing API.

use crate::{
    FrameRequest,
    appearance::theme::Appearance,
    graphics::{AlphaType, ColorType, ImageInfo, surfaces, text::FontMgr},
    interaction::events::{KeyEvent, KeyLocation, PhysicalKey},
    widgets::controls::selectable_list::*,
};
use std::{cell::Cell, ptr};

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
        let update = widget.handle_event(Event::KeyboardInput(&event));
        assert_eq!(widget.handle.selected(), Some(expected));
        assert_eq!(update.needs_redraw, initial != Some(expected));
        assert!(update.message.is_none());
    }

    let home = key(NamedKey::Home);

    assert!(
        !widget
            .handle_event(Event::KeyboardInput(&home))
            .needs_redraw
    );

    assert_eq!(widget.handle.selected(), Some(5));
    widget.handle.set_items_and_selected([], None);
    let down = key(NamedKey::ArrowDown);

    assert!(
        !widget
            .handle_event(Event::KeyboardInput(&down))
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
) -> SelectableList<usize> {
    let handle = SelectableListHandle::new(
        if empty {
            Vec::new()
        } else {
            Vec::from(items())
        },
        selected,
    );

    if explicit {
        SelectableList::new_with_style(handle, style(appearance))
            .with_reorder_message(|target| target)
    } else {
        // Keep callback-before-style replacement observable. The initial fixture
        // palette is explicit; the final supplied style must replace it completely.
        SelectableList::new_with_style(handle, Appearance::Dark.selectable_list_style())
            .with_reorder_message(|target| target)
            .with_style(style(appearance))
    }
}

fn paint(widget: &mut SelectableList<usize>, fonts: &FontContext) -> Vec<u8> {
    let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT))
        .expect("the bounded list CPU surface allocates");
    surface.canvas().clear(Color::TRANSPARENT);
    widget
        .draw(surface.canvas(), fonts, false)
        .expect("the list draws on CPU");
    let mut pixels = vec![0; ROW_BYTES * HEIGHT as usize];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new((WIDTH, HEIGHT), ColorType::RGBA8888, AlphaType::Premul),
        &mut pixels,
        ROW_BYTES,
        (0, 0),
    ));
    pixels
}

fn assert_same(
    actual: &mut SelectableList<usize>,
    reference: &mut SelectableList<usize>,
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
        physical_key: PhysicalKey::Unidentified,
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
                let update = widget.handle_event(Event::PointerPosition {
                    position: row.center(),
                });
                assert!(update.message.is_none());

                assert_eq!(
                    widget.handle.selected(),
                    selected,
                    "pointer refresh does not select a row"
                );

                assert_eq!(widget.hovered_index, (!empty).then_some(1));
                assert_eq!(widget.handle.drag_state(), Drag::Idle);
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
                let actual_update = actual.handle_event(Event::KeyboardInput(&key));
                let expected_update = reference.handle_event(Event::KeyboardInput(&key));
                assert_eq!(actual_update.needs_redraw, expected_update.needs_redraw);
                assert!(actual_update.message.is_none() && expected_update.message.is_none());
                assert_eq!(actual.handle.selected(), (!empty).then_some(selected));
                assert_same(&mut actual, &mut reference, &fonts);
            }

            for widget in [&mut actual, &mut reference] {
                widget.handle_event(Event::CursorLeft);
                assert!(widget.clear_focus());
            }

            assert_same(&mut actual, &mut reference, &fonts);
        }
    }
}

#[test]
fn dropping_on_a_group_heading_moves_beside_the_group_in_the_layout() {
    use livesplit_core::{
        Lang, Layout, LayoutEditor,
        component::{group, separator, timer},
        settings::ImageCache,
    };

    // The last visible row of a group can itself be an empty group's
    // placeholder. Passing that row to core explicitly requests nesting.
    for empty in [false, true] {
        let mut group = group::Component::new();
        if !empty {
            group.components.push(separator::Component::new().into());
            group.components.push(group::Component::new().into());
        }
        let mut layout = Layout::new();
        layout.push(timer::Component::new());
        layout.push(group);
        let mut editor = LayoutEditor::new(layout).unwrap();
        let mut images = ImageCache::new();
        let state = editor.state(&mut images, Lang::English);
        let rows = state.components.iter().enumerate().map(|(index, label)| {
            SelectableListItem::new(label.clone())
                .with_indent(state.indent_levels[index] as usize)
                .placeholder(state.is_placeholder[index])
        });
        let mut list = SelectableList::new_with_style(
            SelectableListHandle::new(rows, Some(0)),
            style(Appearance::Dark),
        )
        .with_reorder_message(|target| target);
        list.layout(&FontContext::new(FontMgr::empty()), bounds())
            .unwrap();
        list.handle_primary_button(ElementState::Pressed, Some(list.row_rect(0).center()));
        list.handle_cursor_moved(list.row_rect(1).center());

        let marker = list.reorder_indicator_rect(list.reorder_target().unwrap());
        assert_eq!(
            marker.center().y,
            list.row_rect(state.components.len() - 1).bottom
        );
        let target = list
            .handle_primary_button(ElementState::Released, Some(list.row_rect(1).center()))
            .message
            .unwrap();
        editor.move_component(target);
        let moved = editor.state(&mut images, Lang::English);
        let timer_index = moved.selected_component as usize;
        assert_eq!(
            moved.indent_levels[timer_index], 0,
            "the timer belongs beside the group"
        );
        assert_eq!(timer_index, moved.components.len() - 1);
        assert_eq!(moved.components[timer_index], state.components[0]);
    }
}

#[test]
fn the_drop_uses_the_release_row_and_shows_its_nesting_level() {
    let mut list = list(true, Appearance::Light, false, None);
    list.layout(&FontContext::new(FontMgr::empty()), bounds())
        .unwrap();
    // Rows 2 and 3 are a group and its last child. Both drops draw at the
    // child's bottom edge, but the child target is one level deeper.
    list.handle_event(Event::PointerPosition {
        position: list.row_rect(5).center(),
    });
    list.handle_primary_button(ElementState::Pressed, Some(list.row_rect(0).center()));
    assert_eq!(list.handle.selected(), Some(0));
    list.handle_cursor_moved(list.row_rect(3).center());
    let child = list.reorder_target().unwrap();
    assert_eq!(child.row, 3);
    let child_marker = list.reorder_indicator_rect(child);
    list.handle_cursor_moved(list.row_rect(2).center());
    let group_marker = list.reorder_indicator_rect(list.reorder_target().unwrap());
    assert_eq!(child_marker.top, group_marker.top);
    assert_eq!(
        child_marker.left,
        group_marker.left + list.style.indent_width
    );
    let released =
        list.handle_primary_button(ElementState::Released, Some(list.row_rect(3).center()));
    assert_eq!(released.message, Some(3));

    list.handle_primary_button(ElementState::Pressed, Some(list.row_rect(0).center()));
    list.handle_cursor_moved(list.row_rect(2).center());
    let outside = Point::new(list.rect.right + 1.0, list.row_rect(2).center().y);
    assert!(
        list.handle_primary_button(ElementState::Released, Some(outside))
            .message
            .is_none()
    );
}

#[test]
fn placeholders_and_a_groups_own_descendants_cannot_be_reordered() {
    let mut list = list(true, Appearance::Dark, false, None);
    list.layout(&FontContext::new(FontMgr::empty()), bounds())
        .unwrap();
    for (source, target) in [(2, 3), (4, 0), (3, 3)] {
        list.handle_primary_button(ElementState::Pressed, Some(list.row_rect(source).center()));
        list.handle_cursor_moved(list.row_rect(target).center());
        assert!(list.reorder_target().is_none());
        assert!(
            list.handle_primary_button(ElementState::Released, None)
                .message
                .is_none()
        );
    }
}

#[test]
fn replacing_the_dragged_row_or_changing_selection_cancels_the_drop() {
    let mut list = list(true, Appearance::Dark, false, Some(0));
    list.layout(&FontContext::new(FontMgr::empty()), bounds())
        .unwrap();
    for replace_row in [false, true] {
        list.handle_primary_button(ElementState::Pressed, Some(list.row_rect(0).center()));
        list.handle_cursor_moved(list.row_rect(5).center());
        assert!(!list.handle.set_items_and_selected(items(), Some(0)));
        assert!(list.reorder_target().is_some());
        if replace_row {
            let mut replacement = items();
            replacement[0] = SelectableListItem::new("replacement");
            list.handle.set_items_and_selected(replacement, Some(0));
        } else {
            list.handle.set_selected(Some(1));
        }
        assert_ne!(list.cursor_icon(), CursorIcon::Grabbing);
        assert!(
            list.handle_primary_button(ElementState::Released, None)
                .message
                .is_none()
        );
    }
}

#[test]
fn explicit_style_preserves_before_after_descendants_and_placeholder_reorder_paint() {
    let fonts = FontContext::new(FontMgr::new());

    for appearance in [Appearance::Dark, Appearance::Light] {
        // Moving before the first row, after a group including its child, and
        // into a placeholder exercise all three marker shapes.
        for (source, hovered, target) in [(5, 0, 0), (0, 2, 2), (0, 4, 4)] {
            let mut actual = list(true, appearance, false, Some(source));
            let mut reference = list(false, appearance, false, Some(source));

            for widget in [&mut actual, &mut reference] {
                widget
                    .layout(&fonts, bounds())
                    .expect("the reorder fixture lays out");
                widget.focus_first();
                widget.handle.set_drag(Drag::Dragging { row: source });
                let drag = widget.handle.drag_state();
                let update = widget.handle_event(Event::PointerPosition {
                    position: widget.row_rect(hovered).center(),
                });
                assert!(update.message.is_none());
                assert_eq!(widget.handle.drag_state(), drag);
                assert_eq!(widget.reorder_target().map(|drop| drop.row), Some(target));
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
        handle.set_drag(Drag::Dragging { row: 1 });
        let drag = handle.drag_state();
        let retained = handle.clone();

        let mut widget: SelectableList<usize> = {
            // Construction must not borrow or reset a model the caller currently
            // owns, including an interaction already shared with an older tree.
            let _state = handle.0.borrow_mut();

            if explicit {
                SelectableList::new_with_style(retained, style(Appearance::Dark))
            } else {
                SelectableList::new_with_style(retained, Appearance::Dark.selectable_list_style())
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
        widget.handle_event(Event::PointerPosition {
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
            .reorder_target()
            .expect("the drag targets the placeholder")
            .row;
        let message = widget.on_drop.as_ref().expect("the callback is retained")(target);
        assert_eq!(message, MESSAGE_OFFSET + 4);
        assert_eq!(calls.get(), 1);
        handle.set_items_and_selected([SelectableListItem::new("module.changed")], Some(0));
        assert_eq!(widget.handle.selected(), Some(0));
        assert_eq!(widget.handle.drag_state(), Drag::Idle);
        let update = widget.handle_event(Event::PointerPosition {
            position: widget.row_rect(0).center(),
        });
        assert!(update.needs_redraw && update.message.is_none());
        assert_eq!(widget.hovered_index, Some(0));
        assert_eq!(widget.frame_request(), FrameRequest::default());
        drop(widget);
        assert_eq!(drops.get(), 1);
    }
}
