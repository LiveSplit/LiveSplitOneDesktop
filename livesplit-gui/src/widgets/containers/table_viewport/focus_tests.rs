//! Windowless header/body focus traversal and accessibility identity.
//! Real buttons supply focus behavior; native menu opening is tested separately.

use crate::{
    theme::Appearance,
    widgets::{Button, ButtonData, containers::table_viewport::*},
};
use accesskit::{Action, ActionRequest, Role, TreeId};
use skia_safe::FontMgr;

#[derive(Clone)]
struct Target(&'static str);
impl ButtonData for Target {
    fn label(&self) -> &str {
        self.0
    }
}

#[test]
fn header_and_body_traverse_as_distinct_focus_groups_with_unique_accessible_paths() {
    let appearance = Appearance::Dark;

    let mut panel = TableViewport::new(
        appearance.panel_style(),
        320.0,
        Button::with_style(Target("fixture.header"), appearance.button_style()).opens_menu(),
        Button::with_style(Target("fixture.body"), appearance.button_style()).opens_menu(),
        || TableViewportColors {
            fill: Color::TRANSPARENT,
            border: Color::TRANSPARENT,
        },
    );

    let rect = Rect::from_wh(320.0, 160.0);
    panel
        .layout(&FontContext::new(FontMgr::new()), rect)
        .unwrap();
    assert!(panel.focus_first());
    assert!(panel.header.has_focus() && !panel.body.has_focus());
    assert!(panel.advance_focus_within(false));
    assert!(!panel.header.has_focus() && panel.body.has_focus());
    assert!(!panel.advance_focus_within(false));
    assert!(!panel.has_focus());
    panel.focus_last();
    assert!(panel.advance_focus_within(true));
    assert!(panel.header.has_focus() && !panel.body.has_focus());
    assert!(!panel.advance_focus_within(true));
    assert!(!panel.has_focus());

    let mut builder = AccessibilityBuilder::new("fixture", rect);
    let mut nodes = Vec::new();
    panel.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    let (tree, paths) = builder.finish(nodes).into_parts();
    let buttons: Vec<_> = tree
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::Button)
        .collect();
    assert_eq!(buttons.len(), 2);
    assert_ne!(paths.get(&buttons[0].0), paths.get(&buttons[1].0));

    for (index, (id, _)) in buttons.into_iter().enumerate() {
        let request = ActionRequest {
            action: Action::Focus,
            target_node: *id,
            target_tree: TreeId::ROOT,
            data: None,
        };

        if index == 1 {
            // Activating an ordinary unfocused button does not acquire focus;
            // the already focused header must remain the keyboard target.
            panel.handle_accessibility_action(
                paths.get(id).unwrap(),
                &ActionRequest {
                    action: Action::Click,
                    ..request.clone()
                },
            );
            assert!(panel.header.has_focus() && !panel.body.has_focus());
        }

        panel.handle_accessibility_action(paths.get(id).unwrap(), &request);
        assert_eq!(panel.header.has_focus(), index == 0);
        assert_eq!(panel.body.has_focus(), index == 1);
    }
}
