//! Scrolls a dropdown and its owner independently through the Windows runner.
//!
//! The parent harness waits for native presentation and eventual dismissal.
//! Only the fixture windows receive the scripted pointer events.

use crate::{
    AccessibilityBuilder, AccessibilityTreeState, PopupCommandProducer, WindowKey,
    appearance::theme::Appearance,
    graphics::Rect,
    interaction::events::{ElementState, MouseButton, MouseScrollDelta, ScrollSource, TouchPhase},
    platform::{
        backend::EventLoop,
        windowing::{EventHandler, WindowEvent},
    },
    popup::PopupAccessibilityInputs,
    runtime::application::{Runner, tests::windows::MenuApp},
    widgets::{Column, Dropdown, DropdownHandle, ScrollViewport, Spacer, Widget},
};
use accesskit::Role;
use dpi::{LogicalPosition, PhysicalPosition};

pub(crate) fn panel(commands: &PopupCommandProducer) -> ScrollViewport<()> {
    // Overflow the list and the owner independently, even at standard DPI.
    let options = (0..40).map(|index| index.to_string());
    let dropdown = Dropdown::new_with_style(
        DropdownHandle::new(options, Some(0)),
        "",
        Appearance::Dark.dropdown_style(),
        commands,
    );
    let mut style = Appearance::Dark.panel_style();
    style.viewport_padding = 0.0;
    style.content_padding = Default::default();
    ScrollViewport::new(style, Column::new().push(dropdown).push(Spacer::new(500.0)))
}

#[track_caller]
pub(crate) fn control_bounds(runner: &Runner<MenuApp>) -> accesskit::Rect {
    let mut builder = AccessibilityBuilder::new("", Rect::new_empty());
    let mut nodes = Vec::new();
    runner
        .app
        .scroll_panel
        .as_ref()
        .unwrap()
        .append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    first_bounds(builder.finish(nodes), Role::ComboBox)
}

#[track_caller]
fn first_bounds(tree: AccessibilityTreeState, role: Role) -> accesskit::Rect {
    tree.into_parts()
        .0
        .nodes
        .into_iter()
        .find(|(_, node)| node.role() == role)
        .and_then(|(_, node)| node.bounds())
        .expect("the painted control exposes its bounds")
}

#[track_caller]
pub(crate) fn open(runner: &mut Runner<MenuApp>, event_loop: &EventLoop) {
    let owner = runner.windows.get(&WindowKey::new(1)).unwrap();
    let id = owner.id();
    let bounds = control_bounds(runner);
    let position =
        LogicalPosition::new((bounds.x0 + bounds.x1) / 2.0, (bounds.y0 + bounds.y1) / 2.0)
            .to_physical(owner.scale_factor);
    runner.window_event(event_loop, id, WindowEvent::PointerMoved(position));
    for state in [ElementState::Pressed, ElementState::Released] {
        runner.window_event(
            event_loop,
            id,
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                position,
            },
        );
    }
    assert!(
        !runner.popups.is_empty(),
        "clicking the dropdown at {position:?} with logical bounds {bounds:?} did not open it"
    );
}

#[track_caller]
fn first_option_top(runner: &Runner<MenuApp>) -> f64 {
    let popup = runner.popups.iter().next().unwrap();
    let state = &popup.window_state;
    let tree = popup.popup.accessibility_tree(
        state.size.0 as f32 / state.scale_factor as f32,
        state.size.1 as f32 / state.scale_factor as f32,
        PopupAccessibilityInputs {
            text_input_menu_labels: &runner.text_input_menu_labels,
        },
    );
    first_bounds(tree, Role::ListBoxOption).y0
}

#[track_caller]
pub(crate) fn scroll_list_then_owner(runner: &mut Runner<MenuApp>, event_loop: &EventLoop) {
    let popup = runner.popups.iter().next().unwrap().id();
    let owner = runner.windows.get(&WindowKey::new(1)).unwrap().id();
    let wheel = || WindowEvent::MouseWheel {
        delta: MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -48.0)),
        phase: TouchPhase::Moved,
        source: ScrollSource::Touchpad,
    };
    let position = WindowEvent::PointerMoved(PhysicalPosition::new(10.0, 10.0));
    runner.window_event(event_loop, popup, position);
    let top = first_option_top(runner);
    runner.window_event(event_loop, popup, wheel());
    assert!(
        first_option_top(runner) < top,
        "the option list did not scroll"
    );
    assert_eq!(runner.popups.iter().next().unwrap().id(), popup);

    // Wheel the owner's panel without clicking it. Its next ordinary redraw
    // must retire the popup.
    runner.window_event(
        event_loop,
        owner,
        WindowEvent::PointerMoved(PhysicalPosition::new(10.0, 40.0)),
    );
    runner.window_event(event_loop, owner, wheel());
}
