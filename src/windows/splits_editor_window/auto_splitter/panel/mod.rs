//! Owns settings-panel composition and reconstruction of the runtime's flat title
//! list into nested disclosures. Binding refresh and runtime writes stay outside
//! these builders. Callers supply the active module's ordered bindings and stable
//! UI-thread handles and the application's read-only language reader. Content
//! snapshots use its resolved value; persistent button labels retain the reader.
//! Authored content and application chrome stay distinct without selecting preferences.
//! Styles capture the caller's resolved appearance at panel construction. Existing
//! text models keep their own styles; panel rebuilding must not restyle them.

use crate::windows::splits_editor_window::auto_splitter::AutoSplitterCommand;
use livesplit_gui::{
    theme::{Appearance, FONT_SIZE_BODY, FONT_SIZE_CONTROL, FONT_SIZE_MENU, FONT_SIZE_TEXT_BOX},
    widgets::{
        Align, ButtonWidget, CollapsibleSection, Column, DropdownHandle, DropdownWidget, Flexible,
        HorizontalAlign, Insets, Padding, Row, TextBlockStyle, TextBlockWidget, TextInputHandle,
        TextInputWidget, ToggleHandle, ToggleWidget, TooltipWidget, VerticalAlign,
    },
};

use crate::{
    localization::{Label, LanguageHandle, resolve},
    windows::splits_editor_window::{
        action::{SplitsEditorAction, SplitsEditorCommand},
        auto_splitter::{
            AutoSplitterSettingBinding, AutoSplitterSettingTextChrome, AutoSplitterSettingsEditor,
        },
        layout::FixedSize,
        style::auto_splitter_setting_section_style,
    },
};

#[cfg(test)]
mod appearance_tests;

pub fn build_auto_splitter_settings_panel_content(
    auto_splitter_settings: &AutoSplitterSettingsEditor,
    language: LanguageHandle,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Column<SplitsEditorAction> {
    if auto_splitter_settings.active_runtime_path.is_none()
        || auto_splitter_settings.bindings.is_empty()
    {
        return Column::new().spacing(16.0);
    }

    let mut index = 0;
    Column::new()
        .spacing(16.0)
        .push(build_auto_splitter_settings_group_content(
            &auto_splitter_settings.bindings,
            &mut index,
            None,
            &language,
            appearance,
            popups,
        ))
        .push(
            Align::new(
                ButtonWidget::with_style(
                    SplitsEditorCommand::AutoSplitter(
                        AutoSplitterCommand::ResetAutoSplitterSettings,
                    )
                    .with_language(&language),
                    appearance.dialog_button_style(),
                )
                .with_enabled_handle(auto_splitter_settings.reset_enabled.clone()),
            )
            .horizontal(HorizontalAlign::End),
        )
}

fn build_auto_splitter_settings_group_content(
    bindings: &[AutoSplitterSettingBinding],
    index: &mut usize,
    parent_heading_level: Option<u32>,
    language: &LanguageHandle,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Column<SplitsEditorAction> {
    let mut content = Column::new().spacing(16.0);
    let current_content_indent_level = 0;
    let nested_section_indent = if parent_heading_level.is_some() {
        auto_splitter_setting_collapsible_body_indent(appearance)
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
                description,
                tooltip,
                heading_level,
                handle,
                ..
            } => {
                let heading_level = *heading_level;
                let handle = handle.clone();
                let header = build_auto_splitter_setting_title_header(
                    description,
                    tooltip.as_deref(),
                    heading_level,
                    appearance,
                    popups,
                );
                *index += 1;
                let section_content = build_auto_splitter_settings_group_content(
                    bindings,
                    index,
                    Some(heading_level),
                    language,
                    appearance,
                    popups,
                );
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
                        auto_splitter_setting_section_style(appearance),
                    ),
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
                    popups,
                ));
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
                    popups,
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
                        .spacing(8.0)
                        .push(build_auto_splitter_setting_label(
                            description,
                            tooltip.as_deref(),
                            appearance,
                            popups,
                        ))
                        .push(TextInputWidget::new(handle.clone(), popups)),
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
                    popups,
                ));
                *index += 1;
            }
        }
    }

    content
}

fn build_auto_splitter_setting_label(
    description: &str,
    tooltip: Option<&str>,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> TooltipWidget<SplitsEditorAction> {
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

fn build_auto_splitter_setting_label_with_style(
    description: &str,
    tooltip: Option<&str>,
    text_style: TextBlockStyle,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> TooltipWidget<SplitsEditorAction> {
    // The auto splitter runtime can refresh these settings frequently. Keeping
    // the help text in hover tooltips preserves a compact, stable layout while
    // still exposing the runtime-provided descriptions when the user needs
    // them.
    TooltipWidget::new_with_style(
        Column::new().push(TextBlockWidget::new(description, text_style)),
        tooltip.unwrap_or_default(),
        appearance.tooltip_style(),
        popups,
    )
}

fn build_auto_splitter_setting_title_header(
    description: &str,
    tooltip: Option<&str>,
    heading_level: u32,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Padding<SplitsEditorAction> {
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

fn auto_splitter_setting_collapsible_body_indent(appearance: Appearance) -> f32 {
    let style = auto_splitter_setting_section_style(appearance);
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

fn build_auto_splitter_bool_setting_row(
    description: &str,
    tooltip: Option<&str>,
    indent_level: u32,
    handle: ToggleHandle,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Padding<SplitsEditorAction> {
    Padding::new(
        Insets {
            left: auto_splitter_setting_indent(indent_level),
            ..Insets::default()
        },
        Row::new()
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
                ToggleWidget::<SplitsEditorAction>::new_with_style(
                    "",
                    handle,
                    appearance.toggle_style(),
                ),
            )),
    )
}

fn build_auto_splitter_choice_setting_row(
    description: &str,
    tooltip: Option<&str>,
    indent_level: u32,
    handle: DropdownHandle,
    language: &LanguageHandle,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Padding<SplitsEditorAction> {
    Padding::new(
        Insets {
            left: auto_splitter_setting_indent(indent_level),
            ..Insets::default()
        },
        Column::new()
            .spacing(8.0)
            .push(build_auto_splitter_setting_label(
                description,
                tooltip,
                appearance,
                popups,
            ))
            .push(
                Flexible::new(DropdownWidget::new_with_style(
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
fn build_auto_splitter_file_setting_row(
    key: &str,
    description: &str,
    tooltip: Option<&str>,
    indent_level: u32,
    handle: TextInputHandle<AutoSplitterSettingTextChrome>,
    language: &LanguageHandle,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Padding<SplitsEditorAction> {
    Padding::new(
        Insets {
            left: auto_splitter_setting_indent(indent_level),
            ..Insets::default()
        },
        Column::new()
            .spacing(8.0)
            .push(build_auto_splitter_setting_label(
                description,
                tooltip,
                appearance,
                popups,
            ))
            .push(
                Row::new()
                    .spacing(12.0)
                    .vertical_align(VerticalAlign::Center)
                    .push(
                        Flexible::new(TextInputWidget::new(handle, popups))
                            .grow(1.0)
                            .shrink(1.0),
                    )
                    .push(FixedSize::new(
                        ButtonWidget::with_style(
                            SplitsEditorCommand::AutoSplitter(
                                AutoSplitterCommand::ChooseAutoSplitterSettingFile(key.to_owned()),
                            )
                            .with_language(language),
                            appearance.dialog_button_style(),
                        ),
                        96.0,
                        32.0,
                    )),
            ),
    )
}
