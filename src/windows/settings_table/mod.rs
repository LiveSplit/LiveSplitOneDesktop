//! Settings-table assembly and the existing editor-facing panel/binding contracts.
//!
//! Signatures, value extraction and row construction live in private submodules;
//! embedding windows still own apply/rebuild workflows and dynamic run context.
//! Preserve field order between descriptions, rows and binding indices. Existing
//! child widgets receive localized labels and caller-provided content, and retain
//! their UI-thread handles for value extraction.
//! Callers resolve Automatic before assembly; rows never choose a language.
//! Custom hotkey/image buttons retain the caller's appearance reader for live
//! painting; ordinary row styles capture the caller's resolved appearance.

mod background;
mod binding;
mod dropdown;
mod dropdown_selection_visibility;
mod font;
mod gradient;
mod hotkey_button;
mod image_select_button;
mod layout_background;
mod optional_text;
mod rows;
mod signature;
mod text;
mod toggle_visibility;
mod tooltip_label;

#[cfg(test)]
mod appearance_tests;
#[cfg(test)]
mod color_controller_tests;
#[cfg(test)]
mod optional_font_tests;
#[cfg(test)]
mod snapshot_tests;
#[cfg(test)]
mod widget_contract_tests;

use crate::{
    hotkey::{HotkeyDisplayResolver, hotkey_from_key_event},
    localization::{Label, resolve},
    windows::EditorControls,
};
use dropdown_selection_visibility::DropdownSelectionVisibility;
use hotkey_button::{HotkeyButtonHandle, HotkeyButtonWidget, HotkeyClearWidget};
pub use image_select_button::{ImageSelectButtonHandle, background_image_chooser};
use livesplit_core::{
    Lang, TimingMethod,
    component::{
        detailed_timer::IconDisplayMode,
        splits::{ColumnStartWith, ColumnUpdateTrigger, ColumnUpdateWith, SubsplitDisplayMode},
        timer::DeltaGradient as SettingsDeltaGradient,
    },
    hotkey::Hotkey,
    layout::LayoutDirection,
    settings::{
        Alignment, BackgroundImage as SettingsBackgroundImage, Color as SettingsColor, ColumnKind,
        Field, FieldHint, Font as SettingsFont, FontStretch as SettingsFontStretch,
        FontStyle as SettingsFontStyle, FontWeight as SettingsFontWeight,
        Gradient as SettingsGradient, Image as SettingsImage, ImageCache, ImageId,
        LayoutBackground as SettingsLayoutBackground, ListGradient as SettingsListGradient,
        SettingsDescription, Value,
    },
    timing::formatter::{Accuracy, DigitsFormat},
};
use livesplit_gui::{
    AccessibilityBuilder, FontContext, GuiResult,
    accesskit::ActionRequest,
    graphics::{Canvas, Color, Paint, Point, Rect},
    input::{CursorIcon, ElementState, Key, ModifiersState, MouseButton, NamedKey},
    text_input::{TextInputSpinButtons, TextInputSpinDirection, TextInputStyle},
    theme::{Appearance, AppearanceHandle, FONT_SIZE_CONTROL, FONT_SIZE_HIDDEN},
    widgets::{
        Align, ButtonProps, ButtonVisualState, ColorPicker, ColorPickerHandle, ColorValue, Column,
        Dropdown, DropdownHandle, Event, Flexible, HorizontalAlign, Measure, Row, Table, TextBlock,
        TextBlockAlign, TextBlockStyle, TextInputChrome, TextInputHandle, Toggle, ToggleHandle,
        Tooltip, Update, VerticalAlign, Widget, draw_button, measure_button,
    },
};
use rows::{build_setting_row, empty_setting_value_cell, value_text_style};
use std::rc::Rc;
use tooltip_label::TooltipLabel;

pub use toggle_visibility::ToggleVisibility;

pub use binding::{ImageRow, SettingBinding, image_row, select_image};
pub use dropdown::DropdownSettingKind;
pub use signature::{SettingsPanelSignature, settings_panel_signature};
pub use text::{SettingTextChrome, TextSettingKind};

/// Explicit outputs of controls that either apply a value or report a chooser
/// error. The owner supplies the translation into its own command vocabulary.
/// The callback allocation is bounded to panel construction, never layout/paint.
#[derive(Clone)]
pub struct SettingsPanelMessages<Message> {
    apply: Message,
    /// Asks the embedding window for a chooser whose image the row of this
    /// handle shows. The application selects it there once it was chosen.
    choose_image: Rc<dyn Fn(ImageSelectButtonHandle) -> Message>,
}

impl<Message> SettingsPanelMessages<Message> {
    pub fn new(
        apply: Message,
        choose_image: impl Fn(ImageSelectButtonHandle) -> Message + 'static,
    ) -> Self {
        Self {
            apply,
            choose_image: Rc::new(choose_image),
        }
    }
}

pub struct BuiltSettingsPanel<Message> {
    pub panel: Table<Message>,
    pub bindings: Vec<SettingBinding>,
}

/// Row styles are snapshots, while custom buttons already observe live colors.
/// Keep both inputs explicit so a row rebuild cannot freeze those buttons or make
/// cached controls change during painting. This borrows no window or runtime.
pub struct SettingsPanelAppearance<'a> {
    captured: Appearance,
    live: &'a AppearanceHandle,
}

impl<'a> SettingsPanelAppearance<'a> {
    /// Sample once before row construction; readers cloned into live buttons
    /// continue observing their owner independently of this captured value.
    pub fn capture(live: &'a AppearanceHandle) -> Self {
        Self {
            captured: live.get(),
            live,
        }
    }
}

pub struct SettingsUiContext<'a> {
    pub controls: &'a EditorControls,
    // Hints intentionally let the setting description ask for richer controls
    // than the raw serialized value alone can describe. Comparison-backed
    // settings need the current run's comparison list from the embedding
    // window, and custom-variable-backed settings need the current run's
    // known custom variable names. The reusable settings table accepts that
    // dynamic data as context.
    pub comparisons: &'a [String],
    pub custom_variables: &'a [String],
    // Only font-row construction enumerates families. Borrow the embedding
    // editor's manager without looking up a runtime or scanning on each layout.
    pub fonts: Option<&'a FontContext>,
    // Saved backgrounds reference encoded images by ID in the editor's cache.
    pub images: Option<&'a ImageCache>,
}

impl<'a> SettingsUiContext<'a> {
    pub fn new(controls: &'a EditorControls) -> Self {
        Self {
            controls,
            comparisons: &[],
            custom_variables: &[],
            fonts: None,
            images: None,
        }
    }
}

pub fn build_settings_panel<Message: Clone + 'static>(
    description: &SettingsDescription,
    messages: SettingsPanelMessages<Message>,
    hotkey_display_resolver: Option<HotkeyDisplayResolver>,
    lang: Lang,
    context: &SettingsUiContext<'_>,
    appearance: SettingsPanelAppearance<'_>,
) -> BuiltSettingsPanel<Message> {
    let mut bindings = Vec::new();
    let mut content = Table::with_style(appearance.captured.table_style());

    if description.fields.is_empty() {
        content = content.push_row(
            Align::new(TextBlock::new(
                tr(Label::NoSettingsAvailable, lang),
                value_text_style(appearance.captured),
            ))
            .vertical(VerticalAlign::Center),
            empty_setting_value_cell(appearance.captured),
        );
    } else {
        for (index, field) in description.fields.iter().enumerate() {
            let (row, binding) = build_setting_row(
                index,
                field,
                &messages,
                hotkey_display_resolver.clone(),
                lang,
                context,
                &appearance,
            );

            content = content.push_row_boxed(row.label, row.value);

            if let Some(binding) = binding {
                bindings.push(binding);
            }
        }
    }

    BuiltSettingsPanel {
        panel: content,
        bindings,
    }
}

fn tr(label: Label, lang: Lang) -> &'static str {
    resolve(label, lang)
}
