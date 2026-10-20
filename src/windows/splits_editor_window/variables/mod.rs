//! Custom-variable row handles, input chrome and table/placeholder construction.
//!
//! The variables component synchronizes and applies values through a scoped domain
//! editor borrow; segment and auto-splitter workflows remain separate. Callers supply language and the owner's appearance reader and
//! keep shared input handles and fonts on the UI thread; authored text stays exact.
//! Models and table chrome capture colors at construction; remove icons observe
//! the same owner during drawing without replacing controls or requesting frames.

mod command;
pub use command::VariablesCommand;

use crate::{
    localization::{Label, LanguageHandle, resolve},
    windows::{
        TextPromptDialogConfig, TextPromptSubmit,
        editor_common::TRASH_ICON,
        splits_editor_window::{
            action::{SplitsEditorAction, SplitsEditorCommand},
            layout::build_scrollable_splits_editor_tab,
            style::{variable_value_input_style, variables_table_style},
            util::{is_activation_key, permanent_custom_variables, sync_text_input},
        },
    },
};
use livesplit_core::{Lang, RunEditor, run::editor::State as RunEditorState};
use livesplit_gui::{
    FontContext, GuiResult,
    drawing::draw_rect_stroke,
    skia_safe::{Canvas, Paint, Point, Rect, paint},
    text_input::{TextInput, TextInputStyle},
    theme::{Appearance, AppearanceHandle},
    widgets::{
        Align, Card, Column, Flexible, IconStyle, IconWidget, Insets, Padding, Row, Table,
        TextBlockStyle, TextBlockWidget, TextInputChrome, TextInputHandle, TextInputWidget,
        TooltipWidget, VerticalAlign, Widget, WidgetEvent, WidgetMeasure, WidgetUpdate,
    },
    winit::{
        cursor::CursorIcon,
        event::{ElementState, MouseButton},
    },
};

#[cfg(test)]
mod appearance_tests;

// Variable rows share their handles, compact button and table/placeholder
// builders here. Segment and auto-splitter editing have independent state and
// workflows in their own feature modules.

#[derive(Clone)]
pub struct VariableRowInputHandles {
    pub name: String,
    pub value: TextInputHandle<VariableValueChrome>,
}

#[derive(Clone)]
pub struct VariableValueChrome {
    pub style: TextInputStyle,
}

impl TextInputChrome for VariableValueChrome {
    fn label(&self) -> &str {
        ""
    }

    fn placeholder(&self) -> &str {
        ""
    }

    fn style(&self, _input: &TextInput) -> TextInputStyle {
        self.style.clone()
    }
}

struct VariableRemoveWidget {
    action: SplitsEditorAction,
    rect: Rect,
    cursor_position: Point,
    focused: bool,
    focus_visible: bool,
    // Read-only UI-thread paint input, appended so existing state/drop order stays
    // intact. It cannot retain the application or request preference refreshes.
    appearance: AppearanceHandle,
}

impl VariableRemoveWidget {
    const SIZE: f32 = 24.0;

    fn new(name: String, language: &LanguageHandle, appearance: AppearanceHandle) -> Self {
        Self {
            action: SplitsEditorCommand::Variables(VariablesCommand::RemoveCustomVariable(name))
                .with_language(language),
            rect: Rect::new_empty(),
            cursor_position: Point::new(-1.0, -1.0),
            focused: false,
            focus_visible: false,
            appearance,
        }
    }

    fn contains(&self, point: Point) -> bool {
        point.x >= self.rect.left
            && point.x <= self.rect.right
            && point.y >= self.rect.top
            && point.y <= self.rect.bottom
    }
}

impl Widget<SplitsEditorAction> for VariableRemoveWidget {
    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<SplitsEditorAction> {
        match event {
            WidgetEvent::Focused(focused) => {
                if !focused {
                    let changed = self.focused || self.focus_visible;
                    self.focused = false;
                    self.focus_visible = false;
                    return WidgetUpdate::redraw_if(changed);
                }

                WidgetUpdate::none()
            }

            WidgetEvent::CursorMoved { position, .. }
            | WidgetEvent::PointerPosition { position } => {
                self.cursor_position = position;
                WidgetUpdate::redraw()
            }
            WidgetEvent::CursorLeft => {
                let hovered = self.contains(self.cursor_position);
                self.cursor_position = Point::new(-1.0, -1.0);
                WidgetUpdate::redraw_if(hovered)
            }

            WidgetEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                position,
                ..
            } => {
                if let Some(position) = position {
                    self.cursor_position = position;
                }

                if self.contains(self.cursor_position) {
                    self.focused = true;
                    self.focus_visible = false;
                    WidgetUpdate::redraw_with(self.action.clone())
                } else {
                    WidgetUpdate::none()
                }
            }

            WidgetEvent::KeyboardInput(event)
                if self.focused
                    && event.state == ElementState::Pressed
                    && is_activation_key(event.logical_key.as_ref()) =>
            {
                WidgetUpdate::redraw_with(self.action.clone())
            }
            _ => WidgetUpdate::none(),
        }
    }

    fn has_focus(&self) -> bool {
        self.focused
    }

    fn clear_focus(&mut self) -> bool {
        let changed = self.focused || self.focus_visible;
        self.focused = false;
        self.focus_visible = false;
        changed
    }

    fn focus_first(&mut self) -> bool {
        let changed = !self.focused || !self.focus_visible;
        self.focused = true;
        self.focus_visible = true;
        changed
    }

    fn focus_last(&mut self) -> bool {
        self.focus_first()
    }

    fn measure(&mut self, _fonts: &FontContext, _available_width: f32) -> GuiResult<WidgetMeasure> {
        Ok(WidgetMeasure {
            width: Self::SIZE,
            height: Self::SIZE,
        })
    }

    fn layout(&mut self, _fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        _caret_visible: bool,
    ) -> GuiResult<()> {
        // These colors were already live at draw time. Sampling one owner here
        // keeps hover/focus in sync without restyling the retained value input.
        let appearance = self.appearance.get();

        if self.focus_visible {
            // Keep keyboard focus affordance explicit even though the control is icon-only.
            let mut border = Paint::default();
            border.set_anti_alias(true);
            border.set_style(paint::Style::Stroke);
            border.set_stroke_width(2.0);
            border.set_color(appearance.focus_border_color());
            draw_rect_stroke(canvas, self.rect, 2.0, &border);
        }

        // Mirror the hotkey clear affordance so destructive variable removal
        // uses the same trash icon treatment users already know elsewhere.
        let mut icon = IconWidget::from_definition(&TRASH_ICON)
            .expect("trash icon definition should be valid")
            .with_style(IconStyle {
                size: self.rect.width().min(self.rect.height()),
                color: if self.contains(self.cursor_position) {
                    appearance.text_color()
                } else {
                    appearance.muted_text_color()
                },
                stroke_width: 2.5,
                absolute_stroke_width: true,
            });
        let _ = <IconWidget as Widget<()>>::layout(&mut icon, fonts, self.rect);
        let _ = <IconWidget as Widget<()>>::draw(&mut icon, canvas, fonts, false);
        Ok(())
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.focused.then_some(self.rect)
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.contains(self.cursor_position) {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }
}

pub fn build_variables_editor_content(
    variable_rows: &[VariableRowInputHandles],
    language: LanguageHandle,
    appearance: &AppearanceHandle,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Card<SplitsEditorAction> {
    let lang = language.get();
    // The view is a snapshot; only its remove controls keep the live reader.
    // Shared value-input handles deliberately keep the chrome they were created with.
    let captured = appearance.get();
    let mut content = Column::new().spacing(12.0);

    if variable_rows.is_empty() {
        content = content.push(build_no_variables_placeholder(lang, captured));
    } else {
        content = content.push(build_variables_table(
            variable_rows,
            &language,
            captured,
            appearance,
            popups,
        ));
    }

    build_scrollable_splits_editor_tab(content, captured)
}

fn build_no_variables_placeholder(
    lang: Lang,
    appearance: Appearance,
) -> Padding<SplitsEditorAction> {
    Padding::new(
        Insets {
            left: 4.0,
            right: 4.0,
            top: 2.0,
            bottom: 2.0,
        },
        TextBlockWidget::new(
            resolve(Label::NoVariables, lang),
            TextBlockStyle {
                wrap: true,
                ..appearance.muted_text_style()
            },
        ),
    )
}

fn build_variables_table(
    variable_rows: &[VariableRowInputHandles],
    language: &LanguageHandle,
    captured: Appearance,
    appearance: &AppearanceHandle,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Table<SplitsEditorAction> {
    let mut table = Table::with_style(variables_table_style(captured));

    for row in variable_rows {
        table = table.push_row(
            build_variable_name_cell(row.name.clone(), language.get(), captured, popups),
            Row::new()
                .spacing(8.0)
                .vertical_align(VerticalAlign::Center)
                .push(
                    Flexible::new(TextInputWidget::new(row.value.clone(), popups))
                        .grow(1.0)
                        .shrink(1.0),
                )
                .push(VariableRemoveWidget::new(
                    row.name.clone(),
                    language,
                    appearance.clone(),
                )),
        );
    }

    table
}

fn build_variable_name_cell(
    name: String,
    lang: Lang,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> TooltipWidget<SplitsEditorAction> {
    // Match the web editor: hovering or focusing the custom variable key explains
    // that this is a permanent custom variable rather than a generic metadata field.
    TooltipWidget::new_with_style(
        Align::new(TextBlockWidget::new(
            name,
            TextBlockStyle {
                wrap: false,
                ..appearance.body_text_style()
            },
        ))
        .vertical(VerticalAlign::Center),
        resolve(Label::CustomVariableTooltip, lang),
        appearance.tooltip_style(),
        popups,
    )
}

pub fn variable_row_input_handles_from_values(
    name: &str,
    value: &str,
    appearance: Appearance,
) -> VariableRowInputHandles {
    VariableRowInputHandles {
        name: name.to_owned(),
        value: TextInputHandle::new(
            VariableValueChrome {
                style: variable_value_input_style(appearance),
            },
            value.to_owned(),
            false,
        ),
    }
}

pub fn custom_variable_prompt_config(lang: Lang) -> TextPromptDialogConfig {
    TextPromptDialogConfig {
        title: resolve(Label::AddVariable, lang).to_owned(),
        description: resolve(Label::AddVariablePrompt, lang).to_owned(),
        label: resolve(Label::Variable, lang).to_owned(),
        placeholder: resolve(Label::Variable, lang).to_owned(),
        default_value: String::new(),
        confirm_label: resolve(Label::Add, lang).to_owned(),
        submit: TextPromptSubmit::AddVariable,
    }
}

/// Retained permanent-variable rows and their existing first-change synchronization.
/// The controller supplies the domain editor/snapshot; this state never owns a window.
pub struct VariablesEditor {
    pub variable_rows: Vec<VariableRowInputHandles>,
}

impl VariablesEditor {
    pub fn sync_variable_inputs_from_editor(
        &mut self,
        state: &RunEditorState,
        appearance: Appearance,
    ) {
        let variables = permanent_custom_variables(state);

        if self.variable_rows.len() != variables.len()
            || self
                .variable_rows
                .iter()
                .zip(&variables)
                .any(|(row, (name, _))| row.name != *name)
        {
            self.variable_rows = variables
                .iter()
                .map(|(name, value)| {
                    variable_row_input_handles_from_values(name, value, appearance)
                })
                .collect();
            return;
        }

        for (row, (_, value)) in self.variable_rows.iter().zip(&variables) {
            sync_text_input(&row.value, value);
        }
    }

    pub fn sync_editor_from_variable_inputs(
        &self,
        editor: &mut RunEditor,
        state: &RunEditorState,
    ) -> bool {
        for row in &self.variable_rows {
            let current_value = state
                .metadata
                .custom_variable(row.name.as_str())
                .filter(|variable| variable.is_permanent)
                .map_or("", |variable| variable.value.as_str());
            let next_value = row.value.text();

            if next_value != current_value {
                editor.set_custom_variable(row.name.as_str(), next_value);
                return true;
            }
        }
        false
    }
}
