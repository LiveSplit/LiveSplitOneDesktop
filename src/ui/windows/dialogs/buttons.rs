//! Shared confirm/cancel row composition for dialogs and editor windows.
//!
//! Callers provide configured, localized buttons; platform policy chooses their
//! order. This module does not change focus routing, styles or command meanings.

use crate::platform::dialog::{BUTTON_ORDER, ButtonOrder};
use livesplit_gui::widgets::{Button, ButtonData, Row};

// Logical pixels between adjacent footer actions, preserving existing geometry.
pub const BUTTON_SPACING: f32 = 12.0;

/// Place already-configured controls in the selected platform's visual order.
/// Enabled handles and retained action identity travel with each whole button.
pub fn confirmation_row<Message: ButtonData + Clone + 'static>(
    confirm: Button<Message>,
    cancel: Button<Message>,
) -> Row<Message> {
    confirmation_row_with_order(confirm, cancel, BUTTON_ORDER)
}

fn confirmation_row_with_order<Message: ButtonData + Clone + 'static>(
    confirm: Button<Message>,
    cancel: Button<Message>,
    order: ButtonOrder,
) -> Row<Message> {
    order
        .pair(confirm.wrap_label(), cancel.wrap_label())
        .into_iter()
        .fold(Row::new().spacing(BUTTON_SPACING), Row::push)
}

#[cfg(test)]
mod tests {
    use crate::{
        localization::{Label, SUPPORTED_LANGUAGES, resolve},
        platform::dialog::ButtonOrder,
        ui::windows::dialogs::buttons::*,
    };

    use livesplit_gui::{
        AccessibilityBuilder, FontContext,
        accesskit::{Action, ActionRequest, Role, TreeId},
        graphics::{Rect, text::FontMgr},
        theme::Appearance,
        widgets::{ButtonEnabledHandle, Widget},
    };

    #[derive(Clone)]
    struct Response {
        label: &'static str,
        confirms: bool,
    }

    impl ButtonData for Response {
        fn label(&self) -> &str {
            self.label
        }
    }

    #[test]
    fn reordered_pairs_retain_labels_commands_geometry_and_enabled_handles() {
        let fonts = FontContext::new(FontMgr::new());
        // A bounded CPU footer spans the production prompt's logical width.
        let bounds = Rect::from_wh(420.0, 60.0);

        for &lang in SUPPORTED_LANGUAGES {
            for appearance in [Appearance::Light, Appearance::Dark] {
                for (order, expected) in [
                    (ButtonOrder::Declared, [true, false]),
                    (ButtonOrder::DefaultLast, [false, true]),
                ] {
                    let enabled = ButtonEnabledHandle::new(true);

                    let mut row = confirmation_row_with_order(
                        Button::with_style(
                            Response {
                                label: resolve(Label::Ok, lang),
                                confirms: true,
                            },
                            appearance.dialog_button_style(),
                        )
                        .with_enabled_handle(enabled.clone()),
                        Button::with_style(
                            Response {
                                label: resolve(Label::Cancel, lang),
                                confirms: false,
                            },
                            appearance.dialog_button_style(),
                        ),
                        order,
                    );

                    row.layout(&fonts, bounds).unwrap();
                    let mut builder = AccessibilityBuilder::new("fixture.footer", bounds);
                    let mut nodes = Vec::new();
                    row.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
                    let (tree, paths) = builder.finish(nodes).into_parts();
                    let buttons: Vec<_> = tree
                        .nodes
                        .iter()
                        .filter(|(_, node)| node.role() == Role::Button)
                        .collect();
                    assert_eq!(buttons.len(), expected.len());

                    for ((id, node), confirms) in buttons.iter().zip(expected) {
                        let label = if confirms { Label::Ok } else { Label::Cancel };
                        assert_eq!(node.label(), Some(resolve(label, lang)));

                        let request = ActionRequest {
                            action: Action::Click,
                            target_tree: TreeId::ROOT,
                            target_node: *id,
                            data: None,
                        };

                        let response = row
                            .handle_accessibility_action(&paths[id], &request)
                            .message
                            .unwrap();
                        assert_eq!(response.confirms, confirms);
                        let button_bounds = node.bounds().unwrap();

                        assert!(
                            button_bounds.x0 >= 0.0
                                && button_bounds.x1 <= f64::from(bounds.width())
                        );

                        if confirms {
                            enabled.set(false);

                            assert!(
                                row.handle_accessibility_action(&paths[id], &request)
                                    .message
                                    .is_none()
                            );
                        }
                    }

                    assert!(buttons[0].1.bounds().unwrap().x1 < buttons[1].1.bounds().unwrap().x0);
                }
            }
        }
    }
}
