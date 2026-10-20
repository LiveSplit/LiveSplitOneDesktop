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
    skia_safe::{Canvas, Color, Paint, Point, Rect},
    text_input::{TextInput, TextInputSpinButtons, TextInputSpinDirection, TextInputStyle},
    theme::{Appearance, AppearanceHandle, FONT_SIZE_CONTROL, FONT_SIZE_HIDDEN},
    widgets::{
        Align, ButtonProps, ButtonVisualState, ColorPickerHandle, ColorPickerWidget, ColorValue,
        Column, DropdownHandle, DropdownWidget, Flexible, HorizontalAlign, IconStyle, IconWidget,
        Row, Table, TextBlockAlign, TextBlockStyle, TextBlockWidget, TextInputChrome,
        TextInputHandle, TextInputWidget, ToggleHandle, ToggleWidget, TooltipWidget, VerticalAlign,
        Widget, WidgetEvent, WidgetMeasure, WidgetUpdate, draw_button, measure_button,
    },
    winit::{
        cursor::CursorIcon,
        event::{ElementState, MouseButton},
        keyboard::{Key, ModifiersState, NamedKey},
    },
};
use std::rc::Rc;

use crate::{
    hotkey::{HotkeyDisplayResolver, hotkey_from_key_event},
    localization::{Label, resolve},
};

use crate::windows::editor_common::TRASH_ICON;
use dropdown_selection_visibility::DropdownSelectionVisibility;
use hotkey_button::{HotkeyButtonHandle, HotkeyButtonWidget, HotkeyClearWidget};
use image_select_button::{ImageSelectButtonHandle, ImageSelectButtonWidget};
pub use toggle_visibility::ToggleVisibility;
use tooltip_label::TooltipLabel;

pub use binding::SettingBinding;
pub use dropdown::DropdownSettingKind;
use rows::{build_setting_row, empty_setting_value_cell, value_text_style};
pub use signature::{SettingsPanelSignature, settings_panel_signature};
pub use text::{SettingTextChrome, TextSettingKind};

/// Explicit outputs of controls that either apply a value or report a chooser
/// error. The owner supplies the translation into its own command vocabulary.
/// The callback allocation is bounded to panel construction, never layout/paint.
#[derive(Clone)]
pub struct SettingsPanelMessages<Message> {
    apply: Message,
    image_error: Rc<dyn Fn(String) -> Message>,
}

impl<Message> SettingsPanelMessages<Message> {
    pub fn new(apply: Message, image_error: impl Fn(String) -> Message + 'static) -> Self {
        Self {
            apply,
            image_error: Rc::new(image_error),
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
    pub popups: &'a livesplit_gui::PopupCommandProducer,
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
}

impl<'a> SettingsUiContext<'a> {
    pub fn new(popups: &'a livesplit_gui::PopupCommandProducer) -> Self {
        Self {
            popups,
            comparisons: &[],
            custom_variables: &[],
            fonts: None,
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
            Align::new(TextBlockWidget::new(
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
