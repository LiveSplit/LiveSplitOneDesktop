//! Windowless collection-routing contracts through the actual container widgets.
//!
//! Each probe owns UI-thread state shared only with its test. Assertions observe
//! focus, delivered actions, accessibility paths, frame requests and hover after
//! layout; they do not pin the private sequence of helper queries. CPU surfaces
//! supply a Canvas for render's pointer refresh without native input or windows.

use crate::{
    AccessibilityBuilder, ClickSettings, EditingContext, FontContext, FrameRequest, GuiResult,
    ImeCursorArea, PopupCommandQueue, RichClipboard, Window,
    appearance::theme::Appearance,
    graphics::{Point, Rect, surfaces, text::FontMgr},
    interaction::events::{
        CursorIcon, ElementState, Ime, ImeHint, Key, KeyEvent, KeyLocation, ModifiersState,
        MouseButton, NamedKey, PhysicalKey,
    },
    text::{
        editor::{EditCommand, ScrollTarget, editing},
        markdown::Document,
    },
    widgets::{
        Event, Markdown, MarkdownImageHandle, MarkdownLabels, Measure, RenderState, ScrollRequest,
        Slot, SlotHandle, Update, Widget, WrapLayoutStyle,
        containers::{Column, Row, Table, Wrap},
    },
};
use accesskit::{Action, ActionRequest, Node, NodeId, Role, TreeId};
use std::{
    array,
    cell::RefCell,
    io,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

// Logical pixels: two horizontal controls fit comfortably, while growing the
// preceding row moves a later control away from a stationary pointer.
const CONTROL_WIDTH: f32 = 40.0;
const CONTROL_HEIGHT: f32 = 20.0;
const VIEWPORT: f32 = 200.0;
const SURFACE_SIDE: i32 = 256;
const ROW_GAP: f32 = 6.0;
const HEIGHT_CHANGE: f32 = 60.0;
// Distinct deadlines exercise animation + earliest-deadline aggregation.
const EARLY: Duration = Duration::from_millis(10);
const LATE: Duration = Duration::from_millis(30);

struct State {
    edit_focus: editing::Focus,
    focused: bool,
    focusable: bool,
    focus_on_click: bool,
    redraw_on_focus: bool,
    accept_tab: bool,
    tabs: usize,
    commits: usize,
    edits: usize,
    redraw: bool,
    hovered: bool,
    rect: Rect,
    height: f32,
    viewport: Rect,
    capture: bool,
    request: FrameRequest,
    ime: bool,
}

#[derive(Clone)]
struct Control {
    id: usize,
    state: Rc<RefCell<State>>,
}

impl Control {
    fn new(id: usize) -> Self {
        Self {
            id,
            state: Rc::new(RefCell::new(State {
                edit_focus: editing::Focus::default(),
                focused: false,
                focusable: true,
                focus_on_click: false,
                redraw_on_focus: true,
                accept_tab: false,
                tabs: 0,
                commits: 0,
                edits: 0,
                redraw: false,
                hovered: false,
                rect: Rect::new_empty(),
                height: CONTROL_HEIGHT,
                viewport: Rect::new_empty(),
                capture: false,
                request: FrameRequest::default(),
                ime: false,
            })),
        }
    }
}

impl Widget<usize> for Control {
    fn handle_event(&mut self, event: Event<'_>) -> Update<usize> {
        let mut state = self.state.borrow_mut();

        match event {
            Event::Edit { command, .. } => {
                state.edits += 1;

                if let EditCommand::Scroll(target) = command {
                    let mut update = Update::scroll(target);
                    update.message = Some(self.id);
                    return update.map_message(|id| id + 1);
                }

                if matches!(command, EditCommand::NextField { .. }) {
                    state.tabs += 1;
                }

                Update::with_message(self.id)
            }
            Event::KeyboardInput(key) => {
                if key.state == ElementState::Pressed
                    && key.logical_key == Key::Named(NamedKey::Tab)
                {
                    state.tabs += 1;
                }

                Update::with_message(self.id)
            }
            Event::Ime(Ime::Commit(_)) => {
                state.commits += 1;
                Update {
                    needs_redraw: state.redraw,
                    message: Some(self.id),
                    ..Update::none()
                }
            }
            Event::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                position: Some(position),
                ..
            } if state.focus_on_click && state.focusable && state.rect.contains(position) => {
                state.focused = true;
                Update::redraw()
            }
            Event::PointerPosition { position } => {
                let hovered = state.rect.contains(position);
                let changed = state.hovered != hovered;
                state.hovered = hovered;
                Update::redraw_if(changed)
            }
            Event::CursorLeft => {
                let changed = state.hovered;
                state.hovered = false;
                Update::redraw_if(changed)
            }
            _ => Update::none(),
        }
    }

    fn set_viewport(&mut self, viewport: Rect) {
        self.state.borrow_mut().viewport = viewport;
    }

    fn captures_pointer(&self) -> bool {
        self.state.borrow().capture
    }

    fn has_focus(&self) -> bool {
        self.state.borrow().focused
    }

    fn clear_focus(&mut self) -> bool {
        let mut state = self.state.borrow_mut();
        let changed = state.focused;
        state.focused = false;
        state.edit_focus.reset();
        changed
    }

    fn focus_first(&mut self) -> bool {
        let mut state = self.state.borrow_mut();

        if !state.focusable {
            return false;
        }

        state.focused = true;
        true
    }

    fn should_dispatch_tab_to_focused_child(&self, _: bool) -> bool {
        self.state.borrow().accept_tab
    }

    fn frame_request(&self) -> FrameRequest {
        self.state.borrow().request
    }

    fn measure(&mut self, _: &FontContext, _: f32) -> GuiResult<Measure> {
        Ok(Measure {
            width: CONTROL_WIDTH,
            height: self.state.borrow().height,
        })
    }

    fn layout(&mut self, _: &FontContext, rect: Rect) -> GuiResult<()> {
        self.state.borrow_mut().rect = rect;
        Ok(())
    }

    fn ime_allowed(&self) -> bool {
        let state = self.state.borrow();
        state.focused && state.ime
    }

    fn editing(&self) -> Option<EditingContext> {
        let state = self.state.borrow();
        (state.focused && state.ime).then(|| {
            EditingContext::new(
                state.edit_focus.token(),
                editing::Availability {
                    can_select_all: true,
                    ..editing::Availability::default()
                },
            )
        })
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        let state = self.state.borrow();
        (state.focused && state.ime).then_some(ImeCursorArea {
            position: Point::new(state.rect.left, state.rect.top),
            size: (state.rect.width(), state.rect.height()),
            hint: ImeHint::SENSITIVE_DATA,
            surrounding: None,
        })
    }

    fn focused_rect(&self) -> Option<Rect> {
        let state = self.state.borrow();
        state.focused.then_some(state.rect)
    }

    fn cursor_icon(&self) -> CursorIcon {
        if !self.state.borrow().hovered {
            CursorIcon::Default
        } else if self.id == 0 {
            CursorIcon::Pointer
        } else {
            CursorIcon::Crosshair
        }
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        let focused = self.state.borrow().focused;
        let mut node = Node::new(Role::Button);
        node.set_label(format!("control.{}", self.id));
        let id = builder.push_node(path, node, Vec::new());

        if focused {
            builder.set_focus(id);
        }

        nodes.push(id);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<usize> {
        // A removed inner control can leave a stale suffix at this leaf.
        // Decline it like the real text input rather than acquiring focus.
        if !path.is_empty() {
            return Update::none();
        }

        let mut state = self.state.borrow_mut();

        match request.action {
            Action::Focus if state.focusable => {
                let changed = !state.focused;
                state.focused = true;
                Update::redraw_if(changed && state.redraw_on_focus)
            }
            Action::Click => {
                let changed = state.focus_on_click && state.focusable && !state.focused;
                state.focused |= changed;
                let mut update = Update::with_message(self.id);
                update.needs_redraw = changed && state.redraw_on_focus;
                update
            }
            _ => Update::none(),
        }
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Column,
    Row,
    Wrap,
    Table,
}
const KINDS: [Kind; 4] = [Kind::Column, Kind::Row, Kind::Wrap, Kind::Table];

fn container(kind: Kind, controls: &[Control; 4]) -> Slot<usize> {
    Slot::new(match kind {
        Kind::Column => SlotHandle::new(
            controls
                .iter()
                .fold(Column::new(), |parent, child| parent.push(child.clone())),
        ),
        Kind::Row => SlotHandle::new(
            controls
                .iter()
                .fold(Row::new(), |parent, child| parent.push(child.clone())),
        ),
        Kind::Wrap => SlotHandle::new(
            controls
                .iter()
                .fold(Wrap::new(WrapLayoutStyle::default()), |parent, child| {
                    parent.push(child.clone())
                }),
        ),
        Kind::Table => SlotHandle::new(
            Table::with_style(Appearance::Dark.table_style())
                .push_row(controls[0].clone(), controls[1].clone())
                .push_row(controls[2].clone(), controls[3].clone()),
        ),
    })
}

fn key(name: NamedKey, state: ElementState) -> KeyEvent {
    KeyEvent {
        physical_key: PhysicalKey::Unidentified,
        logical_key: Key::Named(name),
        text: None,
        location: KeyLocation::Standard,
        state,
        repeat: false,
        key_without_modifiers: Key::Named(name),
        text_with_all_modifiers: None,
    }
}

fn focused(controls: &[Control]) -> Vec<usize> {
    controls
        .iter()
        .filter(|control| control.has_focus())
        .map(|control| control.id)
        .collect()
}

#[test]
fn markdown_focus_reversal_keeps_one_focused_branch() {
    let before = Control::new(0);
    let after = Control::new(1);
    let document = SlotHandle::new(Markdown::with_overlays(
        Arc::new(Document::parse(
            "Read [the rules](https://example.org/rules).",
        )),
        MarkdownImageHandle::default(),
        Appearance::Dark.markdown_style(),
        &PopupCommandQueue::new().producer(),
        MarkdownLabels {
            link: crate::widgets::LinkMenuLabels {
                open: "fixture.open",
                copy_address: "fixture.address",
            },
            document: "fixture.rules",
            copy: "fixture.copy",
            select_all: "fixture.select_all",
        },
        RichClipboard::default(),
        |_, _| 2,
    ));
    let mut root = Column::new()
        .push(before.clone())
        .push(Slot::new(document.clone()))
        .push(after.clone());

    assert!(root.focus_first());

    // Enter the rules, reverse out, and enter again before crossing the footer.
    // Stale document focus previously skipped its link and left several branches
    // focused after the next reversal.
    for (backwards, expected) in [
        (false, [false, true, false]),
        (true, [true, false, false]),
        (false, [false, true, false]),
        (false, [false, false, true]),
        (true, [false, true, false]),
        (true, [true, false, false]),
        (true, [false, false, true]),
        (false, [true, false, false]),
    ] {
        root.handle_event(Event::Edit {
            command: EditCommand::NextField { backwards },
            repeat: false,
            kill_buffer: &Default::default(),
            viewport: None,
        });

        assert_eq!(
            [before.has_focus(), document.has_focus(), after.has_focus()],
            expected,
            "backwards={backwards}"
        );
    }
}

#[track_caller]
fn click(parent: &mut dyn Widget<usize>, position: Option<Point>) {
    let window = Window::for_widget_test();
    for state in [ElementState::Pressed, ElementState::Released] {
        parent.handle_event(Event::MouseInput {
            state,
            button: MouseButton::Left,
            position,
            window: &window,
            click_settings: ClickSettings::SINGLE,
        });
    }
}

#[track_caller]
fn tab(parent: &mut dyn Widget<usize>, backwards: bool) {
    parent.handle_event(Event::ModifiersChanged(if backwards {
        ModifiersState::SHIFT
    } else {
        ModifiersState::empty()
    }));
    assert!(
        parent
            .handle_event(Event::KeyboardInput(&key(
                NamedKey::Tab,
                ElementState::Pressed,
            )))
            .needs_redraw
    );
}

#[track_caller]
fn check_label_click(backwards: bool) {
    let fonts = FontContext::new(FontMgr::new());
    for kind in KINDS {
        let controls = array::from_fn(Control::new);
        controls[2].state.borrow_mut().focusable = false;

        let mut root = Column::new()
            .push(Control::new(4))
            .push(container(kind, &controls))
            .push(Control::new(5));
        root.layout(&fonts, Rect::from_wh(VIEWPORT, VIEWPORT))
            .unwrap();
        assert!(root.focus_last());
        let label = controls[2].state.borrow().rect.center();
        click(&mut root, Some(label));
        assert!(!root.has_focus());
        tab(&mut root, backwards);
        assert_eq!(focused(&controls), [if backwards { 1 } else { 3 }]);
    }
}

#[test]
fn tab_after_label_click_stays_in_nested_group() {
    check_label_click(false);
}

#[test]
fn shift_tab_after_label_click_stays_in_nested_group() {
    check_label_click(true);
}

#[derive(Clone, Copy)]
enum ClickedWidget {
    Label,
    Button,
    Group,
}

#[track_caller]
fn check_removed_click(backwards: bool, insert_replacement: bool, clicked: ClickedWidget) {
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(VIEWPORT, VIEWPORT);
    let controls = array::from_fn(Control::new);
    let takes_focus = matches!(clicked, ClickedWidget::Button);
    controls[2].state.borrow_mut().focusable = takes_focus;
    controls[2].state.borrow_mut().focus_on_click = takes_focus;
    let slot = match clicked {
        ClickedWidget::Label | ClickedWidget::Button => SlotHandle::new(controls[2].clone()),
        ClickedWidget::Group => SlotHandle::new(container(Kind::Table, &controls)),
    };
    let neighbors: [Control; 3] = array::from_fn(Control::new);
    let [before, inserted, after] = &neighbors;
    let group = Column::new()
        .push(before.clone())
        .push(Slot::new(slot.clone()))
        .push(after.clone());
    // The outer controls distinguish the nearest surviving parent from a
    // restart at either end of the window.
    let mut root = Column::new()
        .push(Control::new(3))
        .push(group)
        .push(Control::new(4));
    root.layout(&fonts, bounds).unwrap();
    let point = controls[2].state.borrow().rect.center();
    click(&mut root, Some(point));
    assert_eq!(root.has_focus(), takes_focus);
    slot.set_child(Column::new());
    if insert_replacement {
        slot.set_child(Row::new().push(inserted.clone()));
    }
    root.layout(&fonts, bounds).unwrap();
    assert!(!root.has_focus());
    tab(&mut root, backwards);
    let expected = if backwards {
        before
    } else if insert_replacement {
        inserted
    } else {
        after
    };
    assert_eq!(focused(&neighbors), [expected.id]);
}

#[test]
fn removing_the_clicked_widget_keeps_the_gap_in_its_parent() {
    for backwards in [false, true] {
        for clicked in [
            ClickedWidget::Label,
            ClickedWidget::Button,
            ClickedWidget::Group,
        ] {
            check_removed_click(backwards, false, clicked);
        }
    }
}

#[test]
fn inserting_controls_in_the_gap_enters_them_only_going_forward() {
    for backwards in [false, true] {
        for clicked in [
            ClickedWidget::Label,
            ClickedWidget::Button,
            ClickedWidget::Group,
        ] {
            check_removed_click(backwards, true, clicked);
        }
    }
}

#[test]
fn replacing_a_slot_from_its_own_press_keeps_the_gap() {
    struct OnPress<F>(F);

    impl<F: Fn()> Widget<usize> for OnPress<F> {
        fn handle_event(&mut self, event: Event<'_>) -> Update<usize> {
            if matches!(
                event,
                Event::MouseInput {
                    state: ElementState::Pressed,
                    ..
                }
            ) {
                (self.0)();
            }
            Update::none()
        }
    }

    let inserted = Control::new(0);
    let handle = Rc::new(SlotHandle::new(Row::new()));
    let target = Rc::downgrade(&handle);
    let replacement = inserted.clone();
    handle.set_child(OnPress(move || {
        target.upgrade().unwrap().set_child(replacement.clone());
    }));
    let mut slot = Slot::new((*handle).clone());
    let bounds = Rect::from_wh(VIEWPORT, VIEWPORT);
    slot.layout(&FontContext::new(FontMgr::new()), bounds)
        .unwrap();
    click(&mut slot, Some(bounds.center()));
    assert!(slot.advance_focus_within(false));
    assert!(inserted.has_focus());
}

#[test]
fn a_new_press_or_real_focus_supersedes_the_label() {
    let fonts = FontContext::new(FontMgr::new());
    let controls = array::from_fn(Control::new);
    controls[1].state.borrow_mut().focusable = false;
    controls[2].state.borrow_mut().focus_on_click = true;
    let mut root = container(Kind::Row, &controls);
    root.layout(&fonts, Rect::from_wh(VIEWPORT, VIEWPORT))
        .unwrap();
    let label = controls[1].state.borrow().rect.center();
    let button = controls[2].state.borrow().rect.center();

    for backwards in [false, true] {
        click(&mut root, Some(label));
        click(&mut root, None);
        tab(&mut root, backwards);
        assert_eq!(focused(&controls), [if backwards { 3 } else { 0 }]);
    }

    click(&mut root, Some(label));
    click(&mut root, Some(button));
    assert_eq!(focused(&controls), [2]);
    tab(&mut root, false);
    assert_eq!(focused(&controls), [3]);

    click(&mut root, Some(label));
    controls[3].clone().focus_first();
    tab(&mut root, false);
    assert_eq!(focused(&controls), [0]);
}

#[test]
fn tab_from_a_scrolled_form_label_uses_the_row_at_press_time() {
    use crate::widgets::ScrollViewport;

    // More rows than the viewport can display. Reveal a middle row through
    // normal keyboard navigation and use its actual laid-out label position.
    let rows: [(Control, Control); 16] = array::from_fn(|i| {
        let label = Control::new(i);
        label.state.borrow_mut().focusable = false;
        (label, Control::new(i))
    });
    let table = rows.iter().fold(
        Table::with_style(Appearance::Dark.table_style()),
        |table, (label, field)| table.push_row(label.clone(), field.clone()),
    );
    let mut root = ScrollViewport::new(Appearance::Dark.panel_style(), table);
    let bounds = Rect::from_wh(VIEWPORT, VIEWPORT);
    let fonts = FontContext::new(FontMgr::new());
    let middle = rows.len() / 2;
    root.layout(&fonts, bounds).unwrap();
    assert!(!bounds.contains(rows[middle].0.state.borrow().rect.center()));
    for _ in 0..=middle {
        tab(&mut root, false);
        root.layout(&fonts, bounds).unwrap();
    }

    for backwards in [true, false] {
        let label = rows[middle].0.state.borrow().rect.center();
        assert!(bounds.contains(label));
        click(&mut root, Some(label));
        assert!(!root.has_focus());
        // Relayout at a different origin and refresh hover. Neither is another
        // press, so neither should change the starting point.
        root.layout(&fonts, bounds.with_offset((0.0, CONTROL_HEIGHT)))
            .unwrap();
        root.handle_event(Event::PointerPosition {
            position: bounds.center(),
        });
        tab(&mut root, backwards);
        assert!(rows[middle - usize::from(backwards)].1.has_focus());
        root.layout(&fonts, bounds).unwrap();
    }
}

#[test]
fn the_row_background_precedes_its_controls_in_tree_order() {
    let before = Control::new(0);
    let first = Control::new(1);
    let second = Control::new(2);
    let mut root = Column::new()
        .push(before.clone())
        .push(
            Row::new()
                .spacing(ROW_GAP)
                .push(first.clone())
                .push(second.clone()),
        )
        .push(Control::new(3));
    root.layout(
        &FontContext::new(FontMgr::new()),
        Rect::from_wh(VIEWPORT, VIEWPORT),
    )
    .unwrap();
    let first_rect = first.state.borrow().rect;
    let gap = Point::new(first_rect.right + ROW_GAP / 2.0, first_rect.center_y());
    for backwards in [false, true] {
        click(&mut root, Some(gap));
        tab(&mut root, backwards);
        assert_eq!(
            (before.has_focus(), first.has_focus()),
            (backwards, !backwards)
        );
    }
}

#[test]
fn traversal_leaves_a_clicked_group_at_its_edge() {
    let fonts = FontContext::new(FontMgr::new());
    let controls = array::from_fn(Control::new);
    controls[0].state.borrow_mut().focusable = false;
    controls[3].state.borrow_mut().focusable = false;
    let before = Control::new(4);
    let after = Control::new(5);
    let mut root = Column::new()
        .push(before.clone())
        .push(container(Kind::Wrap, &controls))
        .push(after.clone());
    root.layout(&fonts, Rect::from_wh(VIEWPORT, VIEWPORT))
        .unwrap();

    for (backwards, index) in [(true, 0), (false, 3)] {
        let label = controls[index].state.borrow().rect.center();
        click(&mut root, Some(label));
        root.handle_event(Event::Edit {
            command: EditCommand::NextField { backwards },
            repeat: false,
            kill_buffer: &Default::default(),
            viewport: None,
        });
        assert_eq!(
            (before.has_focus(), after.has_focus()),
            (backwards, !backwards)
        );
        assert!(focused(&controls).is_empty());
    }
}

#[test]
fn containers_traverse_tab_skip_unfocusable_children_and_forward_consumed_tab() {
    let tab = key(NamedKey::Tab, ElementState::Pressed);

    for kind in KINDS {
        let controls = array::from_fn(Control::new);
        controls[1].state.borrow_mut().focusable = false;
        let mut parent = container(kind, &controls);

        for next in [0, 2, 3, 0] {
            assert!(parent.handle_event(Event::KeyboardInput(&tab)).needs_redraw);
            assert_eq!(focused(&controls), [next]);
        }

        parent.handle_event(Event::ModifiersChanged(ModifiersState::SHIFT));

        for next in [3, 2, 0, 3] {
            parent.handle_event(Event::KeyboardInput(&tab));
            assert_eq!(focused(&controls), [next]);
        }

        parent.handle_event(Event::ModifiersChanged(ModifiersState::empty()));
        parent.clear_focus();
        assert!(parent.focus_first());
        controls[0].state.borrow_mut().accept_tab = true;
        let update = parent.handle_event(Event::KeyboardInput(&tab));
        assert_eq!(update.message, Some(0));
        assert_eq!(focused(&controls), [0]);
        assert_eq!(controls[0].state.borrow().tabs, 1);
        // Released Tab and ordinary keys are forwarded rather than traversing.
        let released = key(NamedKey::Tab, ElementState::Released);

        assert_eq!(
            parent.handle_event(Event::KeyboardInput(&released)).message,
            Some(0)
        );

        let enter = key(NamedKey::Enter, ElementState::Pressed);

        assert_eq!(
            parent.handle_event(Event::KeyboardInput(&enter)).message,
            Some(0)
        );

        assert!(parent.handle_event(Event::Focused(false)).needs_redraw);
        assert!(focused(&controls).is_empty());
        assert!(!parent.handle_event(Event::Focused(false)).needs_redraw);
    }
}

#[test]
fn collection_routing_and_message_mapping_preserve_scroll_requests() {
    for kind in KINDS {
        let controls = array::from_fn(Control::new);
        let mut parent = container(kind, &controls);
        assert!(parent.focus_first());
        let update = parent.handle_event(Event::Edit {
            command: EditCommand::Scroll(ScrollTarget::DocumentEnd),
            repeat: false,
            kill_buffer: &Default::default(),
            viewport: None,
        });

        assert_eq!(
            update.scroll_request,
            Some(ScrollRequest::To(ScrollTarget::DocumentEnd))
        );

        assert_eq!(update.message, Some(1));
        assert!(!update.needs_redraw);
        assert_eq!(controls[0].state.borrow().edits, 1);

        assert!(
            controls[1..]
                .iter()
                .all(|control| control.state.borrow().edits == 0)
        );
    }
}

#[test]
fn interpreted_edits_follow_focus_and_native_tab_direction_without_broadcasting() {
    for kind in KINDS {
        let controls = array::from_fn(Control::new);
        controls[1].state.borrow_mut().focusable = false;
        let mut parent = container(kind, &controls);

        // The selector's direction owns traversal, regardless of the raw key's
        // modifiers. Custom native bindings need not use the physical Tab key.
        parent.handle_event(Event::ModifiersChanged(ModifiersState::SHIFT));

        for next in [0, 2, 3, 0] {
            parent.handle_event(Event::Edit {
                command: EditCommand::NextField { backwards: false },
                repeat: false,
                kill_buffer: &Default::default(),
                viewport: None,
            });
            assert_eq!(focused(&controls), [next]);
        }

        parent.handle_event(Event::Edit {
            command: EditCommand::NextField { backwards: true },
            repeat: false,
            kill_buffer: &Default::default(),
            viewport: None,
        });
        assert_eq!(focused(&controls), [3]);

        let update = parent.handle_event(Event::Edit {
            command: EditCommand::Copy,
            repeat: false,
            kill_buffer: &Default::default(),
            viewport: None,
        });
        assert_eq!(update.message, Some(3));

        assert_eq!(
            controls
                .iter()
                .map(|control| control.state.borrow().edits)
                .collect::<Vec<_>>(),
            [0, 0, 0, 1]
        );

        controls[3].state.borrow_mut().accept_tab = true;
        parent.handle_event(Event::Edit {
            command: EditCommand::NextField { backwards: false },
            repeat: false,
            kill_buffer: &Default::default(),
            viewport: None,
        });
        assert_eq!(focused(&controls), [3]);
        assert_eq!(controls[3].state.borrow().tabs, 1);
    }
}

#[test]
fn editing_snapshot_follows_only_the_focused_child_in_every_collection() {
    for kind in KINDS {
        let controls = array::from_fn(Control::new);
        controls[1].state.borrow_mut().ime = true;
        let mut parent = container(kind, &controls);
        assert!(parent.focus_first());
        assert!(parent.editing().is_none());
        assert!(parent.advance_focus_within(false));
        let field = parent.editing().unwrap();
        assert!(field.availability.can_select_all);
        assert!(field.target.matches(&parent.editing().unwrap().target));
        assert!(parent.advance_focus_within(false));
        assert!(parent.editing().is_none());
        assert!(!field.target.is_live());
    }
}

#[test]
fn broadcast_keeps_first_message_and_collects_later_redraw_and_effects() {
    for kind in KINDS {
        let controls = array::from_fn(Control::new);
        controls[3].state.borrow_mut().redraw = true;
        let mut parent = container(kind, &controls);
        let update = parent.handle_event(Event::Ime(Ime::Commit("module.value".into())));
        assert_eq!(update.message, Some(0));
        assert!(update.needs_redraw);

        assert!(
            controls
                .iter()
                .all(|control| control.state.borrow().commits == 1)
        );
    }
}

#[test]
fn accessibility_paths_focus_and_actions_survive_container_routing() {
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(VIEWPORT, VIEWPORT);
    for kind in KINDS {
        let controls = array::from_fn(Control::new);
        let mut parent = container(kind, &controls);
        parent.layout(&fonts, bounds).unwrap();
        assert!(parent.focus_first());
        // A nonempty caller prefix must survive appending the collection.
        let prefix = vec![KINDS.len()];
        let mut path = prefix.clone();
        let mut nodes = Vec::new();
        let mut builder = AccessibilityBuilder::new("", bounds);
        parent.append_accessibility(&mut builder, &mut path, &mut nodes);
        assert_eq!(path, prefix);
        let (_, paths) = builder.finish(nodes).into_parts();

        for index in 0..controls.len() {
            assert!(paths.values().any(|path| *path == [prefix[0], index]));
        }

        let selected = 2;
        let target_node = *paths
            .iter()
            .find(|(_, path)| **path == [prefix[0], selected])
            .expect("the fixture publishes every control path")
            .0;

        let mut request = ActionRequest {
            action: Action::Focus,
            target_tree: TreeId::ROOT,
            target_node,
            data: None,
        };

        assert!(
            parent
                .handle_accessibility_action(&[selected], &request)
                .needs_redraw
        );

        assert_eq!(focused(&controls), [selected]);
        request.action = Action::Click;

        assert_eq!(
            parent
                .handle_accessibility_action(&[selected], &request)
                .message,
            Some(selected)
        );

        assert!(
            parent
                .handle_accessibility_action(&[controls.len()], &request)
                .message
                .is_none()
        );

        assert_eq!(focused(&controls), [selected]);
    }
}

#[test]
fn accessibility_activation_without_focus_preserves_the_current_editor() {
    for kind in KINDS {
        let controls = array::from_fn(Control::new);
        let mut parent = container(kind, &controls);
        assert!(parent.focus_first());
        let request = ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: NodeId(0),
            data: None,
        };

        // A button action need not claim keyboard focus. Preserve that choice
        // instead of treating every accessible activation as a focus request.
        let update = parent.handle_accessibility_action(&[1], &request);
        assert_eq!(update.message, Some(1));
        assert_eq!(focused(&controls), [0]);
    }
}

#[test]
fn table_groups_reject_stale_cell_indices_and_share_keyboard_focus() {
    let controls: [Control; 4] = array::from_fn(Control::new);
    let mut table = Table::with_style(Appearance::Dark.table_style())
        .push_row(controls[0].clone(), controls[1].clone())
        .start_row_group()
        .start_row_group()
        .push_row(controls[2].clone(), controls[3].clone());
    let request = ActionRequest {
        action: Action::Focus,
        target_tree: TreeId::ROOT,
        target_node: NodeId(0),
        data: None,
    };

    assert!(table.focus_first());
    // An index past an earlier group, even an empty one, must not address a
    // subsequent row at the same flat offset.
    for path in [[0, 2], [1, 0], [3, 0], [usize::MAX, usize::MAX]] {
        assert!(
            !table
                .handle_accessibility_action(&path, &request)
                .needs_redraw
        );
        assert_eq!(focused(&controls), [0]);
    }

    assert!(
        table
            .handle_accessibility_action(&[2, 1], &request)
            .needs_redraw
    );
    assert_eq!(focused(&controls), [3]);
}

#[test]
fn stale_accessibility_focus_routes_preserve_focus_and_keyboard_input() {
    let request = ActionRequest {
        action: Action::Focus,
        target_tree: TreeId::ROOT,
        target_node: NodeId(0),
        data: None,
    };

    let enter = key(NamedKey::Enter, ElementState::Pressed);

    for kind in KINDS {
        let controls = array::from_fn(Control::new);
        let mut parent = container(kind, &controls);
        let selected = 2;
        controls[selected].state.borrow_mut().ime = true;

        assert!(
            parent
                .handle_accessibility_action(&[selected], &request)
                .needs_redraw
        );

        // An absent route or an index from an older, larger tree must be a
        // no-op. In particular, it must not blur an unrelated live text field.
        for path in [&[][..], &[controls.len()], &[usize::MAX]] {
            let update = parent.handle_accessibility_action(path, &request);
            assert!(!update.needs_redraw);
            assert!(update.message.is_none());
            assert_eq!(focused(&controls), [selected]);
            assert!(parent.ime_allowed());

            assert_eq!(
                parent.handle_event(Event::KeyboardInput(&enter)).message,
                Some(selected)
            );
        }
    }
}

#[test]
fn collection_queries_preserve_animation_deadlines_caret_privacy_and_cursor_order() -> GuiResult<()>
{
    let fonts = FontContext::new(FontMgr::new());
    let now = Instant::now();

    for kind in KINDS {
        let controls = array::from_fn(Control::new);
        controls[0].state.borrow_mut().request = FrameRequest::animation();
        controls[1].state.borrow_mut().request = FrameRequest::deadline(Some(now + LATE));
        controls[3].state.borrow_mut().request = FrameRequest::deadline(Some(now + EARLY));
        controls[2].state.borrow_mut().ime = true;
        let mut parent = container(kind, &controls);
        parent.layout(&fonts, Rect::from_wh(VIEWPORT, VIEWPORT))?;
        controls[2].clone().focus_first();

        assert_eq!(
            parent.frame_request(),
            FrameRequest::new(true, Some(now + EARLY))
        );

        assert!(parent.ime_allowed());
        let area = parent
            .ime_cursor_area()
            .expect("the focused fixture control enables IME");
        assert_eq!(area.hint, ImeHint::SENSITIVE_DATA);

        assert_eq!(
            area.position,
            Point::new(
                controls[2].state.borrow().rect.left,
                controls[2].state.borrow().rect.top
            )
        );

        assert_eq!(parent.focused_rect(), Some(controls[2].state.borrow().rect));
        controls[3].state.borrow_mut().hovered = true;
        assert_eq!(parent.cursor_icon(), CursorIcon::Crosshair);
        controls[0].state.borrow_mut().hovered = true;
        assert_eq!(parent.cursor_icon(), CursorIcon::Pointer);
        parent.clear_focus();
        assert!(!parent.ime_allowed());
        assert!(parent.ime_cursor_area().is_none());
    }

    Ok(())
}

#[test]
fn nested_traversal_and_stationary_pointer_refresh_follow_final_layout() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());
    let controls: [Control; 4] = array::from_fn(Control::new);
    let mut parent = Column::new()
        .spacing(ROW_GAP)
        .push(
            Row::new()
                .push(controls[0].clone())
                .push(controls[1].clone()),
        )
        .push(
            Wrap::new(WrapLayoutStyle::default())
                .push(controls[2].clone())
                .push(controls[3].clone()),
        );

    let tab = key(NamedKey::Tab, ElementState::Pressed);

    for next in [0, 1, 2, 3, 0] {
        parent.handle_event(Event::KeyboardInput(&tab));
        assert_eq!(focused(&controls), [next]);
    }

    let mut surface = surfaces::raster_n32_premul((SURFACE_SIDE, SURFACE_SIDE))
        .ok_or_else(|| io::Error::other("pointer fixture allocation failed"))?;
    parent.render(
        surface.canvas(),
        &fonts,
        VIEWPORT,
        VIEWPORT,
        RenderState::default(),
    )?;
    let point = controls[2].state.borrow().rect.center();

    let state = RenderState {
        selection_active: true,
        caret_visible: false,
        pointer_position: Some(point),
    };

    parent.render(surface.canvas(), &fonts, VIEWPORT, VIEWPORT, state)?;
    assert!(controls[2].state.borrow().hovered);
    controls[0].state.borrow_mut().height += HEIGHT_CHANGE;
    parent.render(surface.canvas(), &fonts, VIEWPORT, VIEWPORT, state)?;
    assert!(!controls[2].state.borrow().hovered);
    assert!(controls[0].state.borrow().hovered);
    assert_eq!(parent.cursor_icon(), CursorIcon::Pointer);
    parent.render(
        surface.canvas(),
        &fonts,
        VIEWPORT,
        VIEWPORT,
        RenderState::default(),
    )?;

    assert!(
        controls
            .iter()
            .all(|control| !control.state.borrow().hovered)
    );

    Ok(())
}

#[test]
fn collapsible_sections_forward_visible_clips_and_capture_only_expanded_content() {
    use crate::widgets::{
        CollapsibleHandle, CollapsibleSection, CollapsibleSectionStyle, IconStyle, Insets,
    };

    let appearance = Appearance::Dark;
    let header = Control::new(0);
    let body = Control::new(1);
    body.state.borrow_mut().capture = true;
    let expanded = CollapsibleHandle::new(true);

    let mut section = CollapsibleSection::with_style(
        "fixture.section",
        expanded.clone(),
        header.clone(),
        body.clone(),
        CollapsibleSectionStyle {
            button_style: appearance.button_style(),
            icon_style: IconStyle::default(),
            header_spacing: ROW_GAP,
            content_padding: Insets::default(),
        },
    );

    let viewport = Rect::from_xywh(5.0, 10.0, 100.0, 80.0);
    section.set_viewport(viewport);

    assert_eq!(header.state.borrow().viewport, viewport);
    assert_eq!(body.state.borrow().viewport, viewport);
    assert!(section.captures_pointer());

    expanded.set(false);
    section.set_viewport(viewport);

    assert!(body.state.borrow().viewport.is_empty());
    assert!(!section.captures_pointer());
    header.state.borrow_mut().capture = true;
    assert!(section.captures_pointer());
}

#[test]
fn retained_scroll_containers_publish_their_padded_content_area_as_the_child_clip() {
    use crate::widgets::{ScrollPanel, ScrollViewport};

    // Without a native scroll region (every platform but macOS, and unbound
    // panels there), children keep the padded content area as their viewport:
    // they use it for selection autoscroll and paging, not only for clipping.
    // While AppKit scrolls a panel, the whole panel is published instead; that
    // needs an AppKit window and is not covered here.
    let style = Appearance::Dark.panel_style();
    assert!(style.content_padding.top > 0.0 && style.content_padding.bottom > 0.0);
    let rect = Rect::from_wh(VIEWPORT, VIEWPORT);
    let content_top = rect.top + style.viewport_padding + style.content_padding.top;
    let content_bottom = rect.bottom - style.viewport_padding - style.content_padding.bottom;
    let fonts = FontContext::new(FontMgr::new());

    let child = Control::new(0);
    child.state.borrow_mut().height = VIEWPORT * 2.0;
    let mut viewport = ScrollViewport::new(style.clone(), child.clone());
    viewport.layout(&fonts, rect).unwrap();
    viewport.set_viewport(rect);
    let clip = child.state.borrow().viewport;
    assert_eq!((clip.top, clip.bottom), (content_top, content_bottom));

    let child = Control::new(1);
    child.state.borrow_mut().height = VIEWPORT * 2.0;
    let mut scroll_panel = ScrollPanel::new(style, child.clone());
    scroll_panel.layout(&fonts, rect).unwrap();
    scroll_panel.set_viewport(rect);
    let clip = child.state.borrow().viewport;
    assert_eq!((clip.top, clip.bottom), (content_top, content_bottom));

    // An enclosing clip still bounds the published one.
    let outer = Rect::from_xywh(0.0, 0.0, VIEWPORT, VIEWPORT / 2.0);
    scroll_panel.set_viewport(outer);
    assert_eq!(child.state.borrow().viewport.bottom, outer.bottom);
}

#[test]
fn table_viewports_publish_each_child_clip_and_retain_child_capture() {
    use crate::widgets::{TableViewport, TableViewportColors};

    let appearance = Appearance::Dark;
    let header = Control::new(0);
    let body = Control::new(1);
    body.state.borrow_mut().height = VIEWPORT * 2.0;

    let mut panel = TableViewport::new(
        appearance.panel_style(),
        VIEWPORT,
        header.clone(),
        body.clone(),
        || TableViewportColors {
            fill: appearance.panel_background_color(),
            border: appearance.border_color(),
        },
    );

    let fonts = FontContext::new(FontMgr::new());
    panel
        .layout(&fonts, Rect::from_wh(VIEWPORT, VIEWPORT))
        .unwrap();
    let outer_clip = Rect::from_xywh(5.0, 5.0, VIEWPORT / 2.0, VIEWPORT / 2.0);
    panel.set_viewport(outer_clip);
    let header_clip = header.state.borrow().viewport;
    let body_clip = body.state.borrow().viewport;

    assert!(!header_clip.is_empty() && !body_clip.is_empty());
    assert!(outer_clip.contains(header_clip));
    assert!(outer_clip.contains(body_clip));
    assert!(body_clip.top >= header.state.borrow().rect.bottom);
    assert!(!panel.captures_pointer());

    for captured in [&header, &body] {
        captured.state.borrow_mut().capture = true;
        assert!(panel.captures_pointer());
        captured.state.borrow_mut().capture = false;
    }

    panel.set_viewport(Rect::new_empty());
    assert!(header.state.borrow().viewport.is_empty());
    assert!(body.state.borrow().viewport.is_empty());
}

#[test]
fn accessible_click_focus_acquisition_preserves_sibling_only_redraw() {
    for kind in KINDS {
        let controls = array::from_fn(Control::new);
        controls[0].state.borrow_mut().ime = true;
        controls[1].state.borrow_mut().ime = true;
        controls[1].state.borrow_mut().focus_on_click = true;
        // Model a leaf whose action has no visual update of its own. The old
        // sibling's focus ring still has to be repainted when its lease ends.
        controls[1].state.borrow_mut().redraw_on_focus = false;
        let mut parent = container(kind, &controls);
        assert!(parent.focus_first());
        let previous = parent.editing().unwrap().target;
        let request = ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: NodeId(0),
            data: None,
        };

        let update = parent.handle_accessibility_action(&[1], &request);
        assert!(update.needs_redraw);
        assert_eq!(update.message, Some(1));
        assert_eq!(focused(&controls), [1]);
        assert!(!previous.is_live());
        assert!(!previous.matches(&parent.editing().unwrap().target));

        assert!(
            !parent
                .handle_accessibility_action(&[1], &request)
                .needs_redraw
        );
    }
}

#[test]
fn declined_and_stale_inner_focus_actions_preserve_the_previous_editor() {
    for kind in KINDS {
        let controls = array::from_fn(Control::new);
        controls[0].state.borrow_mut().ime = true;
        let mut parent = container(kind, &controls);
        assert!(parent.focus_first());
        let previous = parent.editing().unwrap().target;
        let request = ActionRequest {
            action: Action::Focus,
            target_tree: TreeId::ROOT,
            target_node: NodeId(0),
            data: None,
        };

        controls[1].state.borrow_mut().focusable = false;
        assert!(
            !parent
                .handle_accessibility_action(&[1], &request)
                .needs_redraw
        );

        controls[1].state.borrow_mut().focusable = true;
        assert!(
            !parent
                .handle_accessibility_action(&[1, 0], &request)
                .needs_redraw
        );

        assert_eq!(focused(&controls), [0]);
        assert!(previous.matches(&parent.editing().unwrap().target));

        let enter = key(NamedKey::Enter, ElementState::Pressed);
        assert_eq!(
            parent.handle_event(Event::KeyboardInput(&enter)).message,
            Some(0)
        );
    }
}
