//! Shared editor shell, footer, tabbed panels and decorative style constants.
//!
//! Embedding windows supply content, localized actions and captured shell appearance;
//! this module owns composition, not commands or preference selection. Callers keep
//! widget handles on the UI thread; buttons clone actions when reporting activation.

use livesplit_gui::{
    PopupCommandProducer,
    skia_safe::Color,
    theme::{Appearance, AppearanceHandle},
    widgets::{
        ActionButton, Align, Button, ButtonColors, ButtonData, ButtonStyle, Card, Column, Flexible,
        HorizontalAlign, IconDefinition, IconElement, IconStyle, Row, ScrollPanel,
        SegmentedControl, SegmentedControlHandle, SegmentedControlStyle, Widget, dialog_footer,
    },
};

#[cfg(test)]
pub mod tests;

pub const TRASH_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"),
    IconElement::path("M3 6h18"),
    IconElement::path("M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"),
]);

/// Compact inline removal with transparent paint and a visible keyboard outline.
/// The row keeps its original logical-pixel size and stroke scaling; only the
/// control's interaction/help/accessibility is shared. Press activation preserves
/// existing removal timing, including rows that are destroyed by their action.
pub fn compact_remove_button<Message: ButtonData + Clone + 'static>(
    action: Message,
    appearance: AppearanceHandle,
    size: f32,
    absolute_stroke_width: bool,
    popups: &PopupCommandProducer,
) -> ActionButton<Message> {
    let captured = appearance.get();
    let paint = appearance.clone();
    ActionButton::new(
        Button::with_style(action, compact_remove_style(captured, size)).activate_on_press(),
        ButtonData::label,
        captured.tooltip_style(),
        popups,
    )
    .with_style_reader(move || compact_remove_style(paint.get(), size))
    .with_icon(&TRASH_ICON, move |state, _| {
        let appearance = appearance.get();
        IconStyle {
            size,
            color: if state.hovered {
                appearance.text_color()
            } else {
                appearance.muted_text_color()
            },
            // Keep the existing compact trash stroke in logical pixels.
            stroke_width: 2.5,
            absolute_stroke_width,
        }
    })
    .expect("the compact remove icon has valid static vector geometry")
}

fn compact_remove_style(appearance: Appearance, size: f32) -> ButtonStyle {
    ButtonStyle {
        padding_x: 0.0,
        padding_y: 0.0,
        border_radius: 0.0,
        border_width: 0.0,
        // This outline matches the existing variable-removal keyboard affordance.
        focused_border_width: 2.0,
        min_width: size,
        min_height: size,
        colors: ButtonColors {
            fill_top: Color::TRANSPARENT,
            fill_bottom: Color::TRANSPARENT,
            hover_fill_top: Color::TRANSPARENT,
            hover_fill_bottom: Color::TRANSPARENT,
            pressed_fill_top: Color::TRANSPARENT,
            pressed_fill_bottom: Color::TRANSPARENT,
            disabled_fill_top: Color::TRANSPARENT,
            disabled_fill_bottom: Color::TRANSPARENT,
            border: Color::TRANSPARENT,
            focused_border: appearance.focus_border_color(),
            ..appearance.icon_button_style().colors
        },
        ..appearance.icon_button_style()
    }
}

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
        .push(SegmentedControl::new_with_style(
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
) -> Button<Message> {
    Button::with_style(action, appearance.dialog_button_style())
}
