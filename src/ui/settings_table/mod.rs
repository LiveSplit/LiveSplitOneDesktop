//! Settings-table assembly and the existing editor-facing panel/binding contracts.
//!
//! Signatures, value extraction and row construction live in private submodules;
//! embedding windows still own apply/rebuild workflows and dynamic run context.
//! The panel builds one row per description field, in order, and pairs each
//! control with that field's position; a binding is only meaningful against the
//! description its panel was built from. Existing child widgets receive localized labels and caller-provided content, and retain
//! their UI-thread handles for value extraction.
//! Callers resolve Automatic before assembly; rows never choose a language.
//! Custom hotkey/image buttons retain the caller's appearance reader for live
//! painting; ordinary row styles capture the caller's resolved appearance.

pub mod bindings;
pub mod controls;
pub mod fills;

mod rows;
mod signature;

#[cfg(test)]
mod tests;

use crate::ui::settings_table::controls::hotkey_button::{
    HotkeyButtonHandle, HotkeyButtonWidget, HotkeyClearWidget,
};
pub use crate::ui::settings_table::controls::image_select_button::{
    ImageSelectButtonHandle, background_image_chooser,
};
use crate::ui::settings_table::controls::tooltip_label::TooltipLabel;
use crate::{
    localization::{Label, resolve},
    timer::hotkeys::{HotkeyDisplayResolver, hotkey_from_key_event},
    ui::editor_controls::EditorControls,
};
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
    graphics::{Canvas, Color, Paint, Rect},
    input::{CursorIcon, ElementState, ModifiersState},
    text_input::{TextInputSpinButtons, TextInputSpinDirection, TextInputStyle},
    theme::{Appearance, AppearanceHandle, FONT_SIZE_CONTROL, FONT_SIZE_HIDDEN},
    widgets::{
        Align, ButtonProps, ColorPicker, ColorPickerHandle, ColorValue, Column, Dropdown,
        DropdownHandle, Event, Flexible, HorizontalAlign, Measure, Row, Spacer, Table, TableColumn,
        TextBlock, TextBlockAlign, TextBlockStyle, TextInputChrome, TextInputHandle, Toggle,
        ToggleHandle, Tooltip, Update, VerticalAlign, Widget, draw_button, measure_button,
    },
};
use rows::build_setting_row;
use std::{path::PathBuf, rc::Rc};

pub use crate::ui::settings_table::controls::toggle_visibility::ToggleVisibility;

pub use crate::ui::settings_table::bindings::{
    ImageRow, SettingBinding, SettingControl,
    dropdown::DropdownSettingKind,
    image_row,
    text::{SettingTextChrome, TextSettingKind},
};
pub use crate::ui::settings_table::fills::layout_background::LayoutBackgroundBinding;
pub use signature::{SettingsPanelSignature, settings_panel_signature};

/// Explicit outputs of controls that either apply a value or report a chooser
/// error. The owner supplies the translation into its own command vocabulary.
/// The callback allocation is bounded to panel construction, never layout/paint.
#[derive(Clone)]
pub struct SettingsPanelMessages<Message> {
    apply: Message,
    /// The handle identifies the destination even if the panel is rebuilt.
    /// A supplied path comes from a drop; otherwise the owner opens a chooser.
    choose_image: Rc<dyn Fn(ImageSelectButtonHandle, Option<PathBuf>) -> Message>,
}

impl<Message> SettingsPanelMessages<Message> {
    pub fn new(
        apply: Message,
        choose_image: impl Fn(ImageSelectButtonHandle, Option<PathBuf>) -> Message + 'static,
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
    let mut style = appearance.captured.table_style();
    if description.fields.is_empty() {
        // The message describes the whole panel. Give it both outer insets
        // and the space normally reserved for the setting's value.
        style.constrained_column = TableColumn::Right(0.0);
        style.left_cell_padding.right = style.right_cell_padding.right;
        let message = TextBlock::new(
            tr(Label::NoSettingsAvailable, lang),
            appearance.captured.body_text_style(),
        );
        return BuiltSettingsPanel {
            panel: Table::with_style(style).for_layout_only().push_row(
                Align::new(message)
                    .horizontal(HorizontalAlign::Stretch)
                    .vertical(VerticalAlign::Center),
                Spacer::new(0.0),
            ),
            bindings: Vec::new(),
        };
    }

    let mut content = Table::with_style(style);
    let mut bindings = Vec::new();
    for (index, field) in description.fields.iter().enumerate() {
        let (row, control) = build_setting_row(
            field,
            &messages,
            hotkey_display_resolver.clone(),
            lang,
            context,
            &appearance,
        );

        content = content.push_row_boxed(row.label, row.value);
        if let Some(control) = control {
            bindings.push(SettingBinding { index, control });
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
