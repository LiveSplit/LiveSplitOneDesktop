//! Shared editor shell, footer, tabbed panels and decorative style constants.
//!
//! Embedding windows supply content, localized actions and captured shell appearance;
//! this module owns composition, not commands or preference selection. Callers keep
//! widget handles on the UI thread; buttons clone actions when reporting activation.

use livesplit_gui::{
    theme::Appearance,
    widgets::{
        Align, ButtonData, ButtonWidget, Card, Column, Flexible, HorizontalAlign, IconDefinition,
        IconElement, Row, ScrollPanel, SegmentedControlHandle, SegmentedControlStyle,
        SegmentedControlWidget, Widget, dialog_footer,
    },
};

#[cfg(test)]
pub mod tests;

pub const TRASH_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"),
    IconElement::path("M3 6h18"),
    IconElement::path("M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"),
]);

/// Captures one resolved appearance for scroll chrome and footer controls.
/// The owning window decides when to reconstruct this tree; composing it does
/// not change focus routing, publish preferences or request a frame.
pub fn editor_shell<Message: ButtonData + Clone + 'static>(
    content: impl Widget<Message> + 'static,
    confirm_action: Message,
    cancel_action: Message,
    appearance: Appearance,
) -> Column<Message> {
    Column::new()
        .push(
            Flexible::new(ScrollPanel::new(appearance.dialog_scroll_style(), content))
                .grow(1.0)
                .shrink(1.0)
                .min_height(0.0),
        )
        .push(editor_footer(confirm_action, cancel_action, appearance))
}

pub fn editor_tabbed_panel<Message>(
    tabs: SegmentedControlHandle,
    content: impl Widget<Message> + 'static,
    appearance: Appearance,
) -> Column<Message> {
    Column::new()
        .push(SegmentedControlWidget::new_with_style(
            tabs,
            editor_tabs_style(appearance),
        ))
        .push(content)
}

/// Captures tab colors from the same choice as the owner's surrounding chrome.
/// Square lower corners and the open lower border join the adjacent content panel.
pub fn editor_tabs_style(appearance: Appearance) -> SegmentedControlStyle {
    let mut style = appearance.segmented_control_style();
    style.bottom_border_radius = 0.0;
    style.draw_bottom_border = false;
    style
}

fn editor_footer<Message: ButtonData + Clone + 'static>(
    confirm_action: Message,
    cancel_action: Message,
    appearance: Appearance,
) -> Card<Message> {
    // Editor chrome shares the dialog's styles, while retaining its ordinary
    // Column routing. Using DialogScaffold here would add footer arrow-key policy.
    dialog_footer(
        Align::new(
            Row::new()
                .spacing(12.0)
                .push(editor_footer_button(confirm_action, appearance))
                .push(editor_footer_button(cancel_action, appearance)),
        )
        .horizontal(HorizontalAlign::End),
        appearance.dialog_footer_style(),
    )
}

fn editor_footer_button<Message: ButtonData + Clone + 'static>(
    action: Message,
    appearance: Appearance,
) -> ButtonWidget<Message> {
    ButtonWidget::with_style(action, appearance.dialog_button_style())
}
