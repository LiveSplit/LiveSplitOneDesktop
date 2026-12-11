//! Windowless UIA contracts for menus, visibility and landmark navigation.
//! Fixtures retain the same COM interfaces across publications. The runner's
//! focus and popup lifecycle are tested separately from provider dispatch.

use crate::{
    AccessibilityBuilder, AccessibilityTreeState, FontContext, PopupCommandQueue, PopupSourceId,
    WindowId,
    accessibility::{context_menu_button, rect_to_accesskit, set_popup_expansion},
    appearance::theme::{Appearance, LiveAppearance},
    graphics::{Color, Point, Rect, text::FontMgr},
    host::window::anchor::{PopupAnchor, RectAnchor},
    interaction::events::{MouseScrollDelta, ScrollSource, TouchPhase},
    platform::{
        accessibility::Request,
        windowing::win32::accessibility::{context::Context, events::Changes, minimized_from_size},
    },
    popup::{PopupAccessibilityInputs, PopupWindow},
    text::editor::test_context_menu_labels,
    widgets::{
        Button, ButtonData, Column, DropdownPopupRequest, Event, PopupMenuEntry,
        PopupMenuInitialSelection, PopupMenuPopupRequest, ScrollPanel, TableViewport,
        TableViewportColors, Widget,
    },
};
use accesskit::{Action, ActionRequest, Node, NodeId, Role, TreeId};
use accesskit_consumer::{FilterResult, FullNodeId};
use dpi::PhysicalPosition;
use std::{
    collections::HashMap,
    sync::{
        Arc,
        mpsc::{self, Receiver},
    },
};
use windows::{
    Win32::{
        Foundation::HWND,
        System::Variant::{VARIANT, VT_BOOL},
        UI::{
            Accessibility::*,
            WindowsAndMessaging::{
                SIZE_MAXHIDE, SIZE_MAXIMIZED, SIZE_MAXSHOW, SIZE_MINIMIZED, SIZE_RESTORED,
            },
        },
    },
    core::{BSTR, Interface},
};

struct Fixture {
    ctx: Arc<Context>,
    requests: Receiver<Request>,
}

impl Fixture {
    #[track_caller]
    fn new() -> Self {
        let (sender, requests) = mpsc::channel();
        let empty = AccessibilityBuilder::new("", Rect::new_empty())
            .finish(vec![])
            .into_parts()
            .0;
        // The channel lives for the fixture's lifetime, including callbacks
        // made through retained COM references after their node was removed.
        let ctx = Context::new(
            HWND::default(),
            Arc::new(move |r| sender.send(r).unwrap()),
            empty,
            true,
            true,
        );
        Self { ctx, requests }
    }

    #[track_caller]
    fn publish(&self, tree: AccessibilityTreeState) -> (Changes<'_>, HashMap<NodeId, Vec<usize>>) {
        let (update, paths, native) = tree.into_physical_parts(1.5);
        (self.ctx.apply(update, native, true), paths)
    }

    #[track_caller]
    fn id(&self, id: NodeId) -> FullNodeId {
        self.ctx
            .state
            .read()
            .unwrap()
            .tree
            .state()
            .node_by_tree_local_id(id, TreeId::ROOT)
            .unwrap()
            .id()
    }

    #[track_caller]
    fn element(&self, id: NodeId) -> IRawElementProviderSimple {
        self.ctx.element(self.id(id)).into_interface()
    }

    #[track_caller]
    fn logical_bounds(&self, id: NodeId) -> accesskit::Rect {
        let state = self.ctx.state.read().unwrap();
        state
            .tree
            .state()
            .node_by_tree_local_id(id, TreeId::ROOT)
            .unwrap()
            .raw_bounds()
            .unwrap()
    }

    #[track_caller]
    fn hit(&self, x: f64, y: f64) -> Option<NodeId> {
        let state = self.ctx.state.read().unwrap();
        let tree = state.tree.state();
        let client = tree.root().direct_transform() * accesskit::Point::new(x, y);
        state
            .visibility
            .node_at_point(tree, &state.viewports, client)
            .map(|hit| tree.node_by_id(hit).unwrap().locate().0)
    }

    #[track_caller]
    fn named(&self, label: &str) -> NodeId {
        self.ctx
            .state
            .read()
            .unwrap()
            .tree
            .state()
            .root()
            .filtered_children(|node| {
                if node.data().label() == Some(label) {
                    FilterResult::Include
                } else {
                    FilterResult::ExcludeNode
                }
            })
            .next()
            .unwrap()
            .locate()
            .0
    }

    #[track_caller]
    fn focus(&self, id: NodeId) -> ActionRequest {
        let target = self
            .element(id)
            .cast::<IRawElementProviderFragment>()
            .unwrap();
        // SAFETY: The provider and its windowless semantic tree are live.
        unsafe { target.SetFocus() }.unwrap();
        self.take_action(id, Action::Focus)
    }

    #[track_caller]
    fn take_action(&self, target: NodeId, action: Action) -> ActionRequest {
        let Request::Action(request) = self.requests.try_recv().unwrap() else {
            panic!("expected an action")
        };
        assert_eq!(
            (request.target_tree, request.target_node, request.action),
            (TreeId::ROOT, target, action)
        );
        assert!(
            self.requests.try_iter().next().is_none(),
            "one request per invocation"
        );
        request
    }
}

#[track_caller]
fn property(element: &IRawElementProviderSimple, id: UIA_PROPERTY_ID) -> VARIANT {
    // SAFETY: Each call borrows a live in-process provider.
    unsafe { element.GetPropertyValue(id) }.unwrap()
}

#[track_caller]
fn offscreen(element: &IRawElementProviderSimple) -> bool {
    let value = property(element, UIA_IsOffscreenPropertyId);
    assert_eq!(value.vt(), VT_BOOL, "UIA must receive an explicit boolean");
    bool::try_from(&value).unwrap()
}

#[test]
fn context_menu_uses_the_nearest_eligible_uia_element_once() {
    let fixture = Fixture::new();
    let bounds = Rect::from_wh(200.0, 100.0);
    let mut b = AccessibilityBuilder::new("", bounds);
    let caption = b.push_node(&[0, 0, 0, 0], Node::new(Role::Label), vec![]);
    let mut transparent = Node::new(Role::GenericContainer);
    transparent.add_action(Action::ShowContextMenu);
    let transparent = b.push_node(&[0, 0, 0], transparent, vec![caption]);
    let mut button = context_menu_button("fixture.button", bounds).unwrap();
    set_popup_expansion(&mut button, false, true);
    let button = b.push_node(&[0, 0], button, vec![transparent]);
    let mut disabled = context_menu_button("fixture.disabled", bounds).unwrap();
    disabled.set_disabled();
    let disabled = b.push_node(&[0, 1], disabled, vec![]);
    let mut group = Node::new(Role::Group);
    group.add_action(Action::ShowContextMenu);
    let group = b.push_node(&[0], group, vec![button, disabled]);
    let other = b.push_node(&[1], Node::new(Role::Group), vec![]);
    fixture.publish(b.finish(vec![group, other]));

    let provider = fixture.element(button);
    let direct = provider.cast::<IRawElementProviderSimple2>().unwrap();
    let child = fixture
        .element(caption)
        .cast::<IRawElementProviderSimple2>()
        .unwrap();
    let disabled = fixture
        .element(disabled)
        .cast::<IRawElementProviderSimple2>()
        .unwrap();
    let absent = fixture
        .element(other)
        .cast::<IRawElementProviderSimple2>()
        .unwrap();
    // SAFETY: All interfaces are retained by the fixture. The second call
    // starts on a child and must stop before reaching the outer menu owner.
    unsafe {
        for caller in [direct, child] {
            caller.ShowContextMenu().unwrap();
            fixture.take_action(button, Action::ShowContextMenu);
        }
        disabled.ShowContextMenu().unwrap();
        fixture.take_action(group, Action::ShowContextMenu);
        assert_eq!(
            absent.ShowContextMenu().unwrap_err().code().0,
            UIA_E_INVALIDOPERATION as i32
        );
        assert!(fixture.requests.try_iter().next().is_none());
        let pattern: IExpandCollapseProvider = provider
            .GetPatternProvider(UIA_ExpandCollapsePatternId)
            .unwrap()
            .cast()
            .unwrap();
        pattern.Expand().unwrap();
        fixture.take_action(button, Action::Expand);
        pattern.Collapse().unwrap();
        fixture.take_action(button, Action::Collapse);
    }
}

#[test]
fn landmark_properties_follow_resolved_names_and_localized_roles() {
    let fixture = Fixture::new();
    let tree = |heading: &str, region_type: &'static str| {
        let mut b = AccessibilityBuilder::new("", Rect::from_wh(200.0, 100.0));
        let mut label = Node::new(Role::Heading);
        label.set_label(heading);
        let label = b.push_node(&[2, 0], label, vec![]);
        let mut region = Node::new(Role::Region);
        region.push_labelled_by(label);
        AccessibilityBuilder::set_region_type(&mut region, region_type);
        let mut form = Node::new(Role::Form);
        form.set_label("fixture.form");
        let mut named = Node::new(Role::Region);
        named.set_label("fixture.sidebar");
        AccessibilityBuilder::set_region_type(&mut named, region_type);
        let mut unnamed = Node::new(Role::Region);
        AccessibilityBuilder::set_region_type(&mut unnamed, region_type);
        let ids = [
            b.push_node(&[0], Node::new(Role::Main), vec![]),
            b.push_node(&[1], form, vec![]),
            b.push_node(&[2], region, vec![label]),
            b.push_node(&[3], named, vec![]),
            b.push_node(&[4], Node::new(Role::Group), vec![]),
            b.push_node(&[5], unnamed, vec![]),
            b.push_node(&[6], Node::new(Role::Form), vec![]),
        ];
        (b.finish(ids.to_vec()), ids)
    };
    let (state, ids) = tree("fixture.heading.one", "fixture.role.one");
    fixture.publish(state);
    let elements = ids.map(|id| fixture.element(id));
    for (element, role) in elements.iter().zip([
        "main", "form", "region", "region", "group", "region", "form",
    ]) {
        assert_eq!(
            i32::try_from(&property(element, UIA_ControlTypePropertyId)).unwrap(),
            UIA_GroupControlTypeId.0
        );
        assert_eq!(
            BSTR::try_from(&property(element, UIA_AriaRolePropertyId)).unwrap(),
            role
        );
    }
    for (element, expected) in elements.iter().zip([
        UIA_MainLandmarkTypeId,
        UIA_FormLandmarkTypeId,
        UIA_CustomLandmarkTypeId,
        UIA_CustomLandmarkTypeId,
    ]) {
        assert_eq!(
            i32::try_from(&property(element, UIA_LandmarkTypePropertyId)).unwrap(),
            expected.0
        );
    }
    for element in &elements[4..] {
        assert!(property(element, UIA_LandmarkTypePropertyId).is_empty());
    }
    for i in [0, 1, 4, 5, 6] {
        assert!(property(&elements[i], UIA_LocalizedLandmarkTypePropertyId).is_empty());
    }
    for (index, label) in [(1, "fixture.form"), (3, "fixture.sidebar")] {
        assert_eq!(
            BSTR::try_from(&property(&elements[index], UIA_NamePropertyId)).unwrap(),
            label
        );
    }
    let region = fixture.id(ids[2]);
    let (changes, _) = fixture.publish(tree("fixture.heading.two", "fixture.role.two").0);
    let mut localized = changes.property_changes(region, UIA_LocalizedLandmarkTypePropertyId);
    let (old, new) = localized.next().unwrap();
    assert_eq!(BSTR::try_from(old).unwrap(), "fixture.role.one");
    assert_eq!(BSTR::try_from(new).unwrap(), "fixture.role.two");
    assert!(localized.next().is_none());
    assert!(
        changes
            .property_changes(region, UIA_LandmarkTypePropertyId)
            .next()
            .is_none()
    );
    assert_eq!(
        changes.property_changes(region, UIA_NamePropertyId).count(),
        1
    );
    assert_eq!(
        BSTR::try_from(&property(&elements[2], UIA_LocalizedLandmarkTypePropertyId)).unwrap(),
        "fixture.role.two"
    );
    let (changes, _) = fixture.publish(tree("fixture.heading.three", "fixture.role.two").0);
    assert_eq!(
        changes.property_changes(region, UIA_NamePropertyId).count(),
        1
    );
    assert_eq!(
        BSTR::try_from(&property(&elements[2], UIA_NamePropertyId)).unwrap(),
        "fixture.heading.three"
    );

    // Removing the accessible name retires just the landmark, while the
    // same group remains available for ordinary navigation.
    let (changes, _) = fixture.publish(tree("", "fixture.role.two").0);
    let mut types = changes.property_changes(region, UIA_LandmarkTypePropertyId);
    let (old, new) = types.next().unwrap();
    assert_eq!(i32::try_from(old).unwrap(), UIA_CustomLandmarkTypeId.0);
    assert!(new.is_empty() && types.next().is_none());
    assert!(property(&elements[2], UIA_LandmarkTypePropertyId).is_empty());
}

#[test]
fn clip_only_and_minimize_transitions_notify_the_same_discoverable_element() {
    let fixture = Fixture::new();
    let tree = |edge| {
        let mut b = AccessibilityBuilder::new("", Rect::from_wh(150.0, 100.0));
        let mut button = Node::new(Role::Button);
        button.set_bounds(rect_to_accesskit(Rect::from_xywh(50.0, 20.0, 40.0, 20.0)));
        button.add_action(Action::Focus);
        let button = b.push_node(&[0, 0], button, vec![]);
        let parent = b.push_node(&[0], Node::new(Role::Group), vec![button]);
        // Both viewports overlap the button individually. At edge 60 their
        // intersection only touches, so no area of the button can be painted.
        b.clip_children(parent, Rect::new(60.0, 0.0, 100.0, 100.0));
        b.clip_subtrees(&[parent], Rect::from_wh(edge, 100.0));
        (b.finish(vec![parent]), button, parent)
    };
    let (initial, button, parent) = tree(80.0);
    fixture.publish(initial);
    let element = fixture.element(button);
    let id = fixture.id(button);
    assert!(!offscreen(&element));
    // The button is partially visible. Only its painted portion can be hit.
    assert_eq!(fixture.hit(61.0, 25.0), Some(button));
    assert_ne!(fixture.hit(59.0, 25.0), Some(button));
    assert_ne!(fixture.hit(80.0, 25.0), Some(button));
    fixture
        .publish(tree(60.0).0)
        .0
        .assert_offscreen_changes(id, &[(false, true)]);
    assert!(offscreen(&element));
    let parent = fixture
        .element(parent)
        .cast::<IRawElementProviderFragment>()
        .unwrap();
    // SAFETY: The clipped child remains a live navigable fragment.
    unsafe {
        let child = parent.Navigate(NavigateDirection_FirstChild).unwrap();
        assert_eq!(child.cast::<IRawElementProviderSimple>().unwrap(), element);
        child.SetFocus().unwrap();
    }
    fixture.take_action(button, Action::Focus);
    fixture
        .ctx
        .set_minimized(true, true)
        .assert_offscreen_changes(id, &[]);
    fixture
        .publish(tree(61.0).0)
        .0
        .assert_offscreen_changes(id, &[]);
    assert!(offscreen(&element));
    fixture
        .ctx
        .set_minimized(false, true)
        .assert_offscreen_changes(id, &[(true, false)]);
    assert!(!offscreen(&element));
    fixture
        .ctx
        .set_minimized(true, true)
        .assert_offscreen_changes(id, &[(false, true)]);
    fixture
        .ctx
        .set_minimized(false, true)
        .assert_offscreen_changes(id, &[(true, false)]);
    fixture
        .publish(tree(60.0).0)
        .0
        .assert_offscreen_changes(id, &[(false, true)]);
    fixture
        .publish(tree(61.0).0)
        .0
        .assert_offscreen_changes(id, &[(true, false)]);
    fixture
        .publish(tree(80.0).0)
        .0
        .assert_offscreen_changes(id, &[]);
    // Another window taking the foreground only changes keyboard ownership.
    fixture.ctx.set_focus(false);
    assert!(!offscreen(&element));
}

#[test]
fn only_the_host_window_size_changes_minimization() {
    assert_eq!(minimized_from_size(SIZE_MINIMIZED), Some(true));
    assert_eq!(minimized_from_size(SIZE_RESTORED), Some(false));
    assert_eq!(minimized_from_size(SIZE_MAXIMIZED), Some(false));
    assert_eq!(minimized_from_size(SIZE_MAXSHOW), None);
    assert_eq!(minimized_from_size(SIZE_MAXHIDE), None);
}

#[test]
fn empty_containers_follow_their_content_and_text_positions_respect_clips() {
    let fixture = Fixture::new();
    let tree = |edge| {
        let mut b = AccessibilityBuilder::new("", Rect::from_wh(100.0, 100.0));
        let mut line = Node::new(Role::Label);
        line.set_bounds(accesskit::Rect::new(40.0, 20.0, 40.0, 30.0));
        let line = b.push_node(&[0, 0], line, vec![]);
        let missing = b.push_node(&[0, 1], Node::new(Role::Label), vec![]);
        let mut group = Node::new(Role::Group);
        group.set_bounds(accesskit::Rect::ZERO);
        let group = b.push_node(&[0], group, vec![line, missing]);
        b.clip_subtrees(&[group], Rect::from_wh(edge, 100.0));
        (b.finish(vec![group]), [group, line, missing])
    };
    let (state, ids) = tree(41.0);
    fixture.publish(state);
    let [group, line, missing] = ids.map(|id| fixture.element(id));
    assert!(!offscreen(&group) && !offscreen(&line) && offscreen(&missing));
    fixture.publish(tree(40.0).0);
    assert!(offscreen(&group) && offscreen(&line) && offscreen(&missing));
}

#[derive(Clone)]
struct Label(String);

impl ButtonData for Label {
    fn label(&self) -> &str {
        &self.0
    }
}

#[test]
fn focusing_clipped_rows_reveals_them_and_keeps_the_table_header_visible() {
    let style = Appearance::Dark;
    let button = |label: String| Button::with_style(Label(label), style.button_style());
    let rows = || {
        (0..12).fold(Column::new(), |column, i| {
            column.push(button(format!("row{i}")))
        })
    };
    let table = TableViewport::new(
        style.panel_style(),
        200.0,
        button("header".into()),
        rows(),
        || TableViewportColors {
            fill: Color::TRANSPARENT,
            border: Color::TRANSPARENT,
        },
    );
    let panel = ScrollPanel::new(style.panel_style(), rows());
    let fonts = FontContext::new(FontMgr::new());
    // The paint viewport is strictly inside the window. Clipping only to the
    // window would incorrectly report the lower rows as visible.
    let window = Rect::from_wh(400.0, 1000.0);
    let frame = Rect::from_xywh(50.0, 400.0, 240.0, 130.0);
    for (mut widget, has_header) in [
        (Box::new(table) as Box<dyn Widget<Label>>, true),
        (Box::new(panel), false),
    ] {
        let fixture = Fixture::new();
        let publish = |widget: &mut dyn Widget<Label>| {
            widget.layout(&fonts, frame).unwrap();
            let mut builder = AccessibilityBuilder::new("", window);
            let mut roots = vec![];
            widget.append_accessibility(&mut builder, &mut vec![], &mut roots);
            fixture.publish(builder.finish(roots))
        };
        let (_, paths) = publish(widget.as_mut());
        let first_id = fixture.named("row0");
        let first = fixture.element(first_id);
        let last_id = fixture.named("row11");
        let last = fixture.element(last_id);
        let header = has_header.then(|| fixture.element(fixture.named("header")));
        assert!(!offscreen(&first) && offscreen(&last));
        if has_header {
            // Put the first body row exactly behind the frozen header. It is
            // still inside both the table and the window, but outside its clip.
            let header_box = fixture.logical_bounds(fixture.named("header"));
            let shift = header_box.y0 - fixture.logical_bounds(first_id).y0;
            widget.handle_event(Event::PointerPosition {
                position: frame.center(),
            });
            widget.handle_event(Event::MouseWheel {
                delta: &MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, shift)),
                phase: TouchPhase::Moved,
                source: ScrollSource::Touchpad,
            });
            publish(widget.as_mut());
            assert!(
                !header_box
                    .intersect(fixture.logical_bounds(first_id))
                    .is_empty()
            );
            assert!(offscreen(&first));
            assert_eq!(
                fixture.hit(header_box.x0 + 1.0, header_box.y0 + 1.0),
                Some(fixture.named("header")),
            );
        }
        let request = fixture.focus(last_id);
        widget.handle_accessibility_action(&paths[&last_id], &request);
        publish(widget.as_mut())
            .0
            .assert_offscreen_changes(fixture.id(last_id), &[(true, false)]);
        assert!(offscreen(&first) && !offscreen(&last));
        if let Some(header) = header {
            assert!(!offscreen(&header));
        }
    }
}

#[test]
fn menu_and_dropdown_rows_remain_reachable_across_scrolls() {
    // Twelve rows overflow the dropdown's ten-row limit and the menu's
    // explicit height. The large fixture window isolates each popup's clip.
    let items = || (0..12).map(|i| format!("row{i}"));
    let appearance = LiveAppearance::new(Appearance::Dark).reader();
    let queue = PopupCommandQueue::new();
    // Both popup owners are logical IDs. Neither fixture creates an HWND.
    let owner = WindowId::from_raw(1);
    let menu = PopupWindow::menu(
        PopupSourceId::new(),
        owner,
        PopupMenuPopupRequest {
            entries: items()
                .enumerate()
                .map(|(i, label)| PopupMenuEntry::action(i, label))
                .collect(),
            anchor: PopupAnchor::Point(Point::default()),
            screen_position: Default::default(),
            logical_width: 200.0,
            max_logical_height: Some(100.0),
            initial_selection: PopupMenuInitialSelection::None,
        },
        None,
        appearance.clone(),
        queue.producer(),
        false,
    );
    let dropdown = PopupWindow::dropdown(
        PopupSourceId::new(),
        owner,
        DropdownPopupRequest {
            items: items().collect(),
            selected: Some(0),
            hints: Default::default(),
            anchor: RectAnchor {
                rect: Rect::from_wh(200.0, 30.0),
                screen_position: Default::default(),
            },
            style: Appearance::Dark.dropdown_style(),
        },
        None,
        appearance,
    );
    for mut popup in [menu, dropdown] {
        check_popup_scroll(&mut popup);
    }
}

#[track_caller]
fn check_popup_scroll(popup: &mut PopupWindow) {
    let fixture = Fixture::new();
    let labels = test_context_menu_labels();
    let publish = |popup: &PopupWindow| {
        fixture.publish(popup.accessibility_tree(
            300.0,
            1000.0,
            PopupAccessibilityInputs {
                text_input_menu_labels: &labels,
            },
        ))
    };
    let (_, paths) = publish(popup);
    let first_id = fixture.named("row0");
    let first = fixture.element(first_id);
    let last_id = fixture.named("row11");
    let last = fixture.element(last_id);
    assert!(!offscreen(&first) && offscreen(&last));
    // At exactly one row of scroll, a menu row still reaches into the top
    // padding of its HWND. Only the row viewport gives the right answer.
    popup.handle_mouse_wheel(
        &MouseScrollDelta::PixelDelta(PhysicalPosition::new(
            0.0,
            -fixture.logical_bounds(first_id).height(),
        )),
        TouchPhase::Moved,
        ScrollSource::Touchpad,
    );
    publish(popup)
        .0
        .assert_offscreen_changes(fixture.id(first_id), &[(false, true)]);
    assert!(offscreen(&first));
    let scrolled = fixture.logical_bounds(first_id);
    if scrolled.y1 > 0.0 {
        // The menu keeps a strip of padding above the rows. The dropdown
        // has no padding and its scrolled row ends at the window edge.
        assert_ne!(
            fixture.hit(scrolled.x0 + 1.0, scrolled.y1 / 2.0),
            Some(first_id)
        );
    }
    let request = fixture.focus(last_id);
    popup.handle_accessibility_action(&paths[&last_id], &request);
    publish(popup)
        .0
        .assert_offscreen_changes(fixture.id(last_id), &[(true, false)]);
    assert!(offscreen(&first) && !offscreen(&last));
}
