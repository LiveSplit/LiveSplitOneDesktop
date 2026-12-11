//! Owns settings-panel composition and reconstruction of the runtime's flat title
//! list into nested disclosures. Binding refresh and runtime writes stay outside
//! these builders. Callers supply the active module's ordered bindings and stable
//! UI-thread handles and the application's read-only language reader. Content
//! snapshots use its resolved value; persistent button labels retain the reader.
//! Authored content and application chrome stay distinct without selecting preferences.
//! Styles capture the caller's resolved appearance at panel construction. Existing
//! text models keep their own styles; panel rebuilding must not restyle them.

use crate::{
    localization::{Label, LanguageHandle, resolve},
    ui::{
        auto_splitter_form::{
            AutoSplitterSettingBinding, AutoSplitterSettingTextChrome, AutoSplitterSettingsEditor,
        },
        editor_controls::{EditorControls, file_target::FileTarget, fixed_size::FixedSize},
    },
};
use livesplit_gui::{
    theme::{Appearance, FONT_SIZE_BODY, FONT_SIZE_CONTROL, FONT_SIZE_MENU, FONT_SIZE_TEXT_BOX},
    widgets::{
        Align, Button, ButtonData, CollapsibleSection, CollapsibleSectionStyle, Column, Dropdown,
        DropdownHandle, Flexible, HorizontalAlign, Insets, Padding, Row, TextBlock, TextBlockStyle,
        TextInputHandle, Toggle, ToggleHandle, Tooltip, VerticalAlign,
    },
};
use std::{num::NonZeroUsize, path::PathBuf};

#[cfg(test)]
mod appearance_tests;
mod heading;
pub use heading::SectionCommand;

/// Each owner translates shared form actions into its own window commands.
pub trait SettingsButtons: ButtonData + Clone + 'static {
    fn reset(language: &LanguageHandle) -> Self;

    /// Ask the owner to open a chooser for this setting.
    fn choose_file(key: String, language: &LanguageHandle) -> Self;

    /// Complete a selection for the field under the pointer, independently
    /// of text focus and without opening the chooser.
    fn drop_file(key: String, path: PathBuf, language: &LanguageHandle) -> Self;

    fn set_section(command: SectionCommand, language: &LanguageHandle) -> Self;
}

pub fn build_auto_splitter_settings_panel_content<A: SettingsButtons>(
    auto_splitter_settings: &AutoSplitterSettingsEditor<A>,
    language: LanguageHandle,
    appearance: Appearance,
    controls: &EditorControls,
    section_style: &CollapsibleSectionStyle,
) -> Column<A> {
    if auto_splitter_settings.active_runtime_path.is_none()
        || auto_splitter_settings.bindings.is_empty()
    {
        return Column::new().spacing(16.0);
    }

    let mut index = 0;
    let (content, _) = build_auto_splitter_settings_group_content(
        &auto_splitter_settings.bindings,
        &mut index,
        None,
        &language,
        appearance,
        controls,
        section_style,
    );
    Column::new().spacing(16.0).push(content).push(
        Align::new(
            Button::with_style(A::reset(&language), appearance.dialog_button_style())
                .with_enabled_handle(auto_splitter_settings.reset_enabled.clone()),
        )
        .horizontal(HorizontalAlign::End),
    )
}

fn build_auto_splitter_settings_group_content<A: SettingsButtons>(
    bindings: &[AutoSplitterSettingBinding],
    index: &mut usize,
    parent_heading_level: Option<u32>,
    language: &LanguageHandle,
    appearance: Appearance,
    controls: &EditorControls,
    section_style: &CollapsibleSectionStyle,
) -> (Column<A>, bool) {
    let mut content = Column::new().spacing(16.0);
    // Propagate the presence of Boolean descendants during the existing tree
    // traversal, including through collapsed headings. Each binding is visited once.
    let mut has_booleans = false;
    let current_content_indent_level = 0;
    let nested_section_indent = if parent_heading_level.is_some() {
        auto_splitter_setting_collapsible_body_indent(section_style)
    } else {
        0.0
    };

    // The runtime exposes a flat settings list where titles implicitly define
    // the subtree that follows them until another title at the same or shallower
    // depth appears. Reconstructing that tree here lets us render nested
    // collapsible sections with stable handles while still consuming the
    // runtime's flat API. The shared collapsible widget already indents the
    // expanded body by the disclosure width, so regular child rows stay at
    // indent level 0 here and only nested titled sections add extra structure.
    while *index < bindings.len() {
        match &bindings[*index] {
            AutoSplitterSettingBinding::Title { heading_level, .. }
                if parent_heading_level
                    .is_some_and(|parent_level| *heading_level <= parent_level) =>
            {
                break;
            }

            AutoSplitterSettingBinding::Title {
                key,
                description,
                tooltip,
                heading_level,
                handle,
            } => {
                let heading_level = *heading_level;
                let handle = handle.clone();

                let header = build_auto_splitter_setting_title_header(
                    description,
                    tooltip.as_deref(),
                    heading_level,
                    appearance,
                    &controls.popups,
                );
                *index += 1;

                let (section_content, child_has_booleans) =
                    build_auto_splitter_settings_group_content(
                        bindings,
                        index,
                        Some(heading_level),
                        language,
                        appearance,
                        controls,
                        section_style,
                    );
                has_booleans |= child_has_booleans;
                let key = key.clone();
                let language = language.clone();

                content = content.push(Padding::new(
                    Insets {
                        left: (auto_splitter_setting_indent(heading_level) - nested_section_indent)
                            .max(0.0),
                        ..Insets::default()
                    },
                    CollapsibleSection::with_style(
                        description,
                        handle,
                        header,
                        section_content,
                        section_style.clone(),
                    )
                    .with_accessibility_description(tooltip.as_deref())
                    .with_context_menu(&controls.popups, move |expanded, actions| {
                        heading::entries(&key, child_has_booleans, expanded, &language, actions)
                    })
                    // Module title levels start at zero. Accessible headings
                    // start at one, including on 32-bit builds.
                    .with_heading_level(NonZeroUsize::MIN.saturating_add(heading_level as usize)),
                ));
            }

            AutoSplitterSettingBinding::Bool {
                description,
                tooltip,
                handle,
                ..
            } => {
                content = content.push(build_auto_splitter_bool_setting_row(
                    description,
                    tooltip.as_deref(),
                    current_content_indent_level,
                    handle.clone(),
                    appearance,
                    &controls.popups,
                ));
                has_booleans = true;
                *index += 1;
            }

            AutoSplitterSettingBinding::Choice {
                description,
                tooltip,
                handle,
                ..
            } => {
                content = content.push(build_auto_splitter_choice_setting_row(
                    description,
                    tooltip.as_deref(),
                    current_content_indent_level,
                    handle.clone(),
                    language,
                    appearance,
                    &controls.popups,
                ));
                *index += 1;
            }

            AutoSplitterSettingBinding::TextInput {
                description,
                tooltip,
                handle,
                ..
            } => {
                content = content.push(Padding::new(
                    Insets {
                        left: auto_splitter_setting_indent(current_content_indent_level),
                        ..Insets::default()
                    },
                    Column::new()
                        .as_form_field()
                        .spacing(8.0)
                        .push(build_auto_splitter_setting_label(
                            description,
                            tooltip.as_deref(),
                            appearance,
                            &controls.popups,
                        ))
                        .push(controls.retained_input(handle.clone())),
                ));
                *index += 1;
            }

            AutoSplitterSettingBinding::FileSelect {
                key,
                description,
                tooltip,
                handle,
                ..
            } => {
                content = content.push(build_auto_splitter_file_setting_row(
                    key,
                    description,
                    tooltip.as_deref(),
                    current_content_indent_level,
                    handle.clone(),
                    language,
                    appearance,
                    controls,
                ));
                *index += 1;
            }
        }
    }

    (content, has_booleans)
}

fn build_auto_splitter_setting_label<A: SettingsButtons>(
    description: &str,
    tooltip: Option<&str>,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Tooltip<A> {
    build_auto_splitter_setting_label_with_style(
        description,
        tooltip,
        TextBlockStyle {
            wrap: true,
            ..appearance.body_text_style()
        },
        appearance,
        popups,
    )
}

fn build_auto_splitter_setting_label_with_style<A: SettingsButtons>(
    description: &str,
    tooltip: Option<&str>,
    text_style: TextBlockStyle,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Tooltip<A> {
    // The auto splitter runtime can refresh these settings frequently. Keeping
    // the help text in hover tooltips preserves a compact, stable layout while
    // still exposing the runtime-provided descriptions when the user needs
    // them.
    Tooltip::new_with_style(
        Column::new().push(TextBlock::label(description, text_style)),
        tooltip.unwrap_or_default(),
        appearance.tooltip_style(),
        popups,
    )
}

fn build_auto_splitter_setting_title_header<A: SettingsButtons>(
    description: &str,
    tooltip: Option<&str>,
    heading_level: u32,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Padding<A> {
    let top_inset = if heading_level == 0 { 4.0 } else { 0.0 };
    Padding::new(
        Insets {
            top: top_inset,
            ..Insets::default()
        },
        build_auto_splitter_setting_label_with_style(
            description,
            tooltip,
            auto_splitter_setting_title_text_style(heading_level, appearance),
            appearance,
            popups,
        ),
    )
}

fn auto_splitter_setting_indent(indent_level: u32) -> f32 {
    (indent_level as f32) * 12.0
}

fn auto_splitter_setting_collapsible_body_indent(style: &CollapsibleSectionStyle) -> f32 {
    style.button_style.padding_x + style.icon_style.size + style.header_spacing
}

fn auto_splitter_setting_title_text_style(
    heading_level: u32,
    appearance: Appearance,
) -> TextBlockStyle {
    // The reference IDE uses HTML heading levels for section titles, so the
    // visual hierarchy gets gradually smaller as nesting increases. In the
    // desktop editor we mirror that concept with theme font tokens, but clamp
    // the result at the normal body size so deeply nested titles never become
    // smaller than the controls they are introducing.
    let font_size = match heading_level {
        0 => FONT_SIZE_TEXT_BOX,
        1 => FONT_SIZE_MENU,
        2 => FONT_SIZE_CONTROL,
        _ => FONT_SIZE_BODY,
    };

    TextBlockStyle {
        wrap: true,
        ..appearance.heading_text_style(font_size)
    }
}

fn build_auto_splitter_bool_setting_row<A: SettingsButtons>(
    description: &str,
    tooltip: Option<&str>,
    indent_level: u32,
    handle: ToggleHandle,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Padding<A> {
    Padding::new(
        Insets {
            left: auto_splitter_setting_indent(indent_level),
            ..Insets::default()
        },
        Row::new()
            .as_form_field()
            .spacing(12.0)
            .vertical_align(VerticalAlign::Center)
            .push(
                Flexible::new(build_auto_splitter_setting_label(
                    description,
                    tooltip,
                    appearance,
                    popups,
                ))
                .grow(1.0)
                .shrink(1.0),
            )
            .push(Align::new(
                Toggle::<A>::new_with_style("", handle, appearance.toggle_style())
                    .with_accessibility_label(description),
            )),
    )
}

fn build_auto_splitter_choice_setting_row<A: SettingsButtons>(
    description: &str,
    tooltip: Option<&str>,
    indent_level: u32,
    handle: DropdownHandle,
    language: &LanguageHandle,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Padding<A> {
    Padding::new(
        Insets {
            left: auto_splitter_setting_indent(indent_level),
            ..Insets::default()
        },
        Column::new()
            .as_form_field()
            .spacing(8.0)
            .push(build_auto_splitter_setting_label(
                description,
                tooltip,
                appearance,
                popups,
            ))
            .push(
                Flexible::new(Dropdown::new_with_style(
                    handle,
                    resolve(Label::SelectOption, language.get()),
                    appearance.dropdown_style(),
                    popups,
                ))
                .grow(1.0)
                .shrink(1.0),
            ),
    )
}

// The runtime's key, authored text and retained model have distinct contracts;
// keep the language/style/transport inputs explicit instead of bundling them
// with module data merely to shorten this construction boundary.
#[allow(clippy::too_many_arguments)]
fn build_auto_splitter_file_setting_row<A: SettingsButtons>(
    key: &str,
    description: &str,
    tooltip: Option<&str>,
    indent_level: u32,
    handle: TextInputHandle<AutoSplitterSettingTextChrome>,
    language: &LanguageHandle,
    appearance: Appearance,
    controls: &EditorControls,
) -> Padding<A> {
    // Capture the same destination as Open, not the current text selection.
    // Keep the label and button outside the field's drop rectangle.
    let input = FileTarget::path(controls.retained_input(handle), {
        let key = key.to_owned();
        let language = language.clone();
        move |path| A::drop_file(key.clone(), path.to_owned(), &language)
    });

    Padding::new(
        Insets {
            left: auto_splitter_setting_indent(indent_level),
            ..Insets::default()
        },
        Column::new()
            .as_form_field()
            .spacing(8.0)
            .push(build_auto_splitter_setting_label(
                description,
                tooltip,
                appearance,
                &controls.popups,
            ))
            .push(
                Row::new()
                    .spacing(12.0)
                    .vertical_align(VerticalAlign::Center)
                    .push(Flexible::new(input).grow(1.0).shrink(1.0))
                    .push(FixedSize::new(
                        Button::with_style(
                            A::choose_file(key.to_owned(), language),
                            appearance.dialog_button_style(),
                        ),
                        96.0,
                        32.0,
                    )),
            ),
    )
}
