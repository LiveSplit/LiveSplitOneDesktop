//! Shared editor shell, footer, tabbed panels and decorative style constants.
//!
//! Embedding windows supply content, localized actions and captured shell appearance;
//! this module owns composition, not commands or preference selection. Callers keep
//! widget handles on the UI thread; buttons clone actions when reporting activation.

pub mod images;

use crate::ui::windows::dialogs::buttons::confirmation_row;
pub mod fixed_size;
pub mod image_target;

use livesplit_gui::{
    PopupCommandProducer, RichClipboard, TextClipboard,
    graphics::Color,
    theme::{Appearance, AppearanceHandle, COMPACT_ICON_PADDING, COMPACT_ICON_STROKE_WIDTH},
    widgets::{
        ActionButton, Align, Button, ButtonColors, ButtonData, ButtonStyle, Card, Column, Flexible,
        HorizontalAlign, IconDefinition, IconElement, IconFit, IconStyle, LinkStyle,
        RetainedTextInput, ScrollPanel, SegmentedControl, SegmentedControlHandle,
        SegmentedControlStyle, TextInput, TextInputChrome, TextInputHandle, Widget, dialog_footer,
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
/// The target and glyph keep their requested logical-pixel size. Its host leaves
/// the shared icon-action gutter clear for an outline that does not affect layout.
/// The button completes on release so moving off its compact target cancels
/// the removal before it destroys the row.
pub fn compact_remove_button<Message: ButtonData + Clone + 'static>(
    action: Message,
    appearance: AppearanceHandle,
    size: f32,
    popups: &PopupCommandProducer,
) -> ActionButton<Message> {
    let captured = appearance.get();
    let paint = appearance.clone();
    ActionButton::new(
        Button::with_style(action, compact_action_style(captured, size)),
        ButtonData::label,
        captured.tooltip_style(),
        popups,
    )
    .with_style_reader(move || compact_action_style(paint.get(), size))
    .with_icon(&TRASH_ICON, move |state, _| {
        let appearance = appearance.get();
        compact_action_icon_style(
            size,
            if state.hovered {
                appearance.text_color()
            } else {
                appearance.muted_text_color()
            },
        )
    })
    .expect("the compact remove icon has valid static vector geometry")
}

/// Compact navigation and removal actions share a logical-pixel stroke, so
/// changing a glyph's view-box scale does not silently change its line weight.
pub fn compact_action_icon_style(size: f32, color: Color) -> IconStyle {
    IconStyle {
        size,
        color,
        // Match the existing compact action weight, independent of glyph size.
        stroke_width: COMPACT_ICON_STROKE_WIDTH,
        absolute_stroke_width: true,
        fit: IconFit::Geometry,
    }
}

/// Navigation links and compact removal actions leave the same visual gutter
/// around their glyphs. Links keep their existing padded hit target; fixed row
/// actions paint the equivalent outline outside their unchanged target instead.
pub fn compact_action_link_style(appearance: Appearance) -> LinkStyle {
    let mut style = appearance.link_style();
    style.padding_x = COMPACT_ICON_PADDING;
    style.padding_y = COMPACT_ICON_PADDING;
    style.colors.text = appearance.muted_text_color();
    style.colors.hover_text = appearance.text_color();
    style
}

pub fn compact_action_style(appearance: Appearance, size: f32) -> ButtonStyle {
    let base = appearance.icon_button_style();
    ButtonStyle {
        padding_x: 0.0,
        padding_y: 0.0,
        // Settings and variable rows already leave a gutter around this target.
        // Paint into it, just as a padded standalone icon link does, without
        // making rows taller or reducing the requested glyph size.
        focus_outset: COMPACT_ICON_PADDING,
        border_width: 0.0,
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
            ..base.colors
        },
        // Transparent paint does not make this a different kind of action.
        // Inherit the same keyboard outline as the other icon buttons, including
        // its rounded corners, rather than overriding it for removal controls.
        ..base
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
    scroll_shell(
        ScrollPanel::new(appearance.dialog_scroll_style(), content),
        confirm_action,
        cancel_action,
        appearance,
    )
}

/// Keep an editor's footer fixed while forwarding window-level scrolling to
/// the supplied viewport, including when a footer action has keyboard focus.
pub fn scroll_shell<M: ButtonData + Clone + 'static>(
    panel: ScrollPanel<M>,
    confirm_action: M,
    cancel_action: M,
    appearance: Appearance,
) -> Column<M> {
    Column::with_scroll_body(Flexible::new(panel).grow(1.0).shrink(1.0).min_height(0.0))
        .push(editor_footer(confirm_action, cancel_action, appearance))
}

pub fn editor_tabbed_panel<Message>(
    tabs: SegmentedControlHandle,
    content: impl Widget<Message> + 'static,
    appearance: Appearance,
) -> impl Widget<Message> {
    Column::tabbed(
        SegmentedControl::new_with_style(tabs, editor_tabs_style(appearance)),
        content,
    )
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
        Align::new(confirmation_row(
            editor_footer_button(confirm_action, appearance),
            editor_footer_button(cancel_action, appearance),
        ))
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

/// Application-owned services for constructing editable fields. Windows and
/// transient popups share the clipboard so the X11 selection still has an owner
/// after the field that published it closes. The popup producer stays weak.
#[derive(Clone)]
pub struct EditorControls {
    pub popups: PopupCommandProducer,
    pub clipboard: TextClipboard,
    /// Links and selected documents share ownership of X11/Wayland clipboard
    /// offers across window closure and editor replacement.
    pub rich_clipboard: RichClipboard,
}

impl EditorControls {
    /// Create one editing session per application and share it across windows.
    pub fn new(popups: PopupCommandProducer) -> Self {
        Self {
            popups,
            clipboard: TextClipboard::default(),
            rich_clipboard: RichClipboard::default(),
        }
    }

    /// Windowless fixtures using an unmounted popup producer. Tests dispatching
    /// actual popup commands must pass a producer from their own live queue.
    #[cfg(test)]
    pub fn for_tests() -> Self {
        Self::new(livesplit_gui::PopupCommandQueue::new().producer())
    }

    /// Mount a field with this session's clipboard and context menus.
    pub fn input<T: TextInputChrome>(&self, model: TextInputHandle<T>) -> TextInput<T> {
        TextInput::with_clipboard(model, &self.popups, &self.clipboard)
    }

    /// Reuse the model's mounted view when rebuilding within this session.
    pub fn retained_input<T: TextInputChrome>(
        &self,
        model: TextInputHandle<T>,
    ) -> RetainedTextInput<T> {
        TextInput::retained_with_clipboard(model, &self.popups, &self.clipboard)
    }
}

pub fn sync_text_input<T>(handle: &TextInputHandle<T>, text: &str) {
    if handle.text() == text {
        return;
    }

    handle.with_field_mut(|field| {
        field.input.set_text_and_reset_history(text.to_owned());
    });
}
