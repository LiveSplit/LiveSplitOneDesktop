//! Splits-editor shell chrome, action rails and decorative helper widgets.
//!
//! Editor synchronization and mutations remain in feature modules. Callers supply
//! UI-thread handles and fonts; these widgets retain logical layout and input policy.
//! Persistent body/footer chrome captures the same appearance as the outer tabs;
//! reconstructing inner feature content does not replace this shell.
//! Action rails capture caller-supplied appearance only when their owner replaces
//! them; ordinary edits retain the widgets and their keyboard focus.

use crate::{
    localization::LanguageHandle,
    windows::{
        editor_common::editor_tabs_style,
        splits_editor_window::{
            action::{
                SplitsEditorAction, SplitsEditorCommand, SplitsEditorSidePanelKind, SplitsEditorTab,
            },
            comparisons::ComparisonsCommand,
            segments::{SegmentActionHandles, SegmentCommand},
            style::{
                auto_splitter_tab_panel_style, splits_editor_action_scroll_style,
                splits_editor_body_style, splits_editor_side_button_style,
                splits_editor_tab_scroll_style,
            },
            variables::VariablesCommand,
        },
    },
};
use livesplit_gui::{
    AccessibilityBuilder, FontContext, FrameRequest, GuiResult, PopupSourceId,
    accesskit::ActionRequest,
    skia_safe::{Canvas, Point, Rect},
    theme::Appearance,
    widgets::{
        Align, ButtonEnabledHandle, ButtonWidget, Card, Column, Flexible, HorizontalAlign, Insets,
        Padding, PopupMenuHandle, Row, ScrollViewport, SegmentedControlHandle,
        SegmentedControlWidget, VerticalAlign, Widget, WidgetEvent, WidgetMeasure, WidgetSlot,
        WidgetSlotHandle, WidgetUpdate, open_popup_menu,
    },
    winit::{cursor::CursorIcon, keyboard::ModifiersState, window::Window},
};

// Logical pixels. Keep the game-icon card square and both rows aligned. Longer
// localized action labels wrap vertically instead of widening either column.
pub(super) const SPLITS_EDITOR_COLUMN_WIDTH: f32 = 160.0;
pub(super) const SPLITS_EDITOR_SIDE_BUTTON_WIDTH: f32 = SPLITS_EDITOR_COLUMN_WIDTH;
pub(super) const SPLITS_EDITOR_COLUMN_GAP: f32 = 16.0;

// Logical client size. Keep the existing button padding/spacing at roomy sizes;
// the minimum must fit metadata, all nine segment actions and the footer. Their
// worst localized client-height requirement is 654 pixels, including wrapped
// labels; round up to the next ten pixels for layout rounding. Windowless tests
// check the real localized widgets against this bound, in both appearances.
pub(super) const SPLITS_EDITOR_MIN_WIDTH: f32 = 500.0;
pub(super) const SPLITS_EDITOR_MIN_HEIGHT: f32 = 660.0;

// These helpers define the outer shell chrome of the splits editor: the fixed
// metadata/body/footer layout, the side action rails, and the tiny utility
// widgets they rely on. Grouping them together keeps the main file focused on
// orchestration while avoiding a misleading split where the reusable-looking
// chrome helpers are scattered across unrelated feature modules.

pub(super) fn splits_editor_root(
    action_panel: WidgetSlotHandle<SplitsEditorAction>,
    editor_panel: WidgetSlotHandle<SplitsEditorAction>,
    metadata_panel: WidgetSlotHandle<SplitsEditorAction>,
    timing_tabs: SegmentedControlHandle,
    confirm_enabled: ButtonEnabledHandle,
    language: &LanguageHandle,
    appearance: Appearance,
) -> Column<SplitsEditorAction> {
    Column::new()
        .push(
            Flexible::new(Card::with_style(
                Column::new()
                    .spacing(16.0)
                    .push(WidgetSlot::new(metadata_panel))
                    .push(
                        Flexible::new(splits_editor_main_area(
                            action_panel,
                            editor_panel,
                            timing_tabs,
                            appearance,
                        ))
                        .grow(1.0)
                        .shrink(1.0)
                        .min_height(0.0),
                    ),
                splits_editor_body_style(appearance),
            ))
            .grow(1.0)
            .shrink(1.0)
            .min_height(0.0),
        )
        .push(splits_editor_footer(confirm_enabled, language, appearance))
}

fn splits_editor_main_area(
    action_panel: WidgetSlotHandle<SplitsEditorAction>,
    editor_panel: WidgetSlotHandle<SplitsEditorAction>,
    timing_tabs: SegmentedControlHandle,
    appearance: Appearance,
) -> Row<SplitsEditorAction> {
    Row::new()
        .spacing(SPLITS_EDITOR_COLUMN_GAP)
        .vertical_align(VerticalAlign::Stretch)
        .push(
            // The gap belongs to this row, not to the content width. Only forced
            // undersizing or taller dynamic actions need scroll chrome there;
            // showing it must never shift the tab panel away from metadata.
            ScrollViewport::new(
                splits_editor_action_scroll_style(appearance),
                Align::new(WidgetSlot::new(action_panel)),
            )
            .fixed_width_with_external_scrollbar(
                SPLITS_EDITOR_COLUMN_WIDTH,
                SPLITS_EDITOR_COLUMN_GAP,
            ),
        )
        .push(
            Flexible::new(
                Column::new()
                    .push(SegmentedControlWidget::new_with_style(
                        timing_tabs,
                        editor_tabs_style(appearance),
                    ))
                    .push(
                        Flexible::new(WidgetSlot::new(editor_panel))
                            .grow(1.0)
                            .shrink(1.0)
                            .min_height(0.0),
                    ),
            )
            .grow(1.0)
            .shrink(1.0)
            .min_height(0.0),
        )
}

// This boundary selects independent feature handles; keep its explicit popup
// producer separate from editor-domain state and captured appearance.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_active_side_panel(
    kind: SplitsEditorSidePanelKind,
    buttons: SegmentActionHandles,
    comparisons_menu: (PopupMenuHandle, PopupSourceId),
    cleaning_menu: (PopupMenuHandle, PopupSourceId),
    auto_splitter_actions: WidgetSlotHandle<SplitsEditorAction>,
    language: &LanguageHandle,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Padding<SplitsEditorAction> {
    match kind {
        SplitsEditorSidePanelKind::Segments => splits_editor_action_column(
            buttons,
            comparisons_menu,
            cleaning_menu,
            language,
            appearance,
            popups,
        ),
        SplitsEditorSidePanelKind::Variables => variables_action_column(language, appearance),
        SplitsEditorSidePanelKind::AutoSplitter => Padding::new(
            Insets {
                top: 30.0,
                ..Insets::default()
            },
            WidgetSlot::new(auto_splitter_actions),
        ),
    }
}

fn splits_editor_footer(
    confirm_enabled: ButtonEnabledHandle,
    language: &LanguageHandle,
    appearance: Appearance,
) -> Card<SplitsEditorAction> {
    Card::with_style(
        Align::new(
            Row::new()
                .spacing(12.0)
                .push(
                    ButtonWidget::with_style(
                        SplitsEditorCommand::ConfirmClose.with_language(language),
                        appearance.dialog_button_style(),
                    )
                    .with_enabled_handle(confirm_enabled),
                )
                .push(ButtonWidget::with_style(
                    SplitsEditorCommand::CancelClose.with_language(language),
                    appearance.dialog_button_style(),
                )),
        )
        .horizontal(HorizontalAlign::End),
        // The shared factory provides the footer's padding and flat chrome.
        // Keep this ordinary Card/Column routing; dialog arrow policy is separate.
        appearance.dialog_footer_style(),
    )
}

fn splits_editor_action_column(
    buttons: SegmentActionHandles,
    comparisons_menu: (PopupMenuHandle, PopupSourceId),
    cleaning_menu: (PopupMenuHandle, PopupSourceId),
    language: &LanguageHandle,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Padding<SplitsEditorAction> {
    Padding::new(
        Insets {
            top: 30.0,
            ..Insets::default()
        },
        Column::new()
            .spacing(8.0)
            .push(side_button(
                SplitsEditorCommand::Segments(SegmentCommand::InsertSegmentAbove),
                language,
                appearance,
            ))
            .push(side_button(
                SplitsEditorCommand::Segments(SegmentCommand::InsertSegmentBelow),
                language,
                appearance,
            ))
            .push(enabled_side_button(
                SplitsEditorCommand::Segments(SegmentCommand::RemoveSegments),
                buttons.remove,
                language,
                appearance,
            ))
            .push(enabled_side_button(
                SplitsEditorCommand::Segments(SegmentCommand::MoveSegmentsUp),
                buttons.move_up,
                language,
                appearance,
            ))
            .push(enabled_side_button(
                SplitsEditorCommand::Segments(SegmentCommand::MoveSegmentsDown),
                buttons.move_down,
                language,
                appearance,
            ))
            .push(enabled_side_button(
                SplitsEditorCommand::Segments(SegmentCommand::CreateGroup),
                buttons.create_group,
                language,
                appearance,
            ))
            .push(enabled_side_button(
                SplitsEditorCommand::Segments(SegmentCommand::RemoveGroup),
                buttons.remove_group,
                language,
                appearance,
            ))
            .push(popup_side_button(
                SplitsEditorCommand::Comparisons(ComparisonsCommand::OpenComparisonsMenu),
                comparisons_menu.0,
                comparisons_menu.1,
                language,
                appearance,
                popups,
            ))
            .push(popup_side_button(
                SplitsEditorCommand::Comparisons(ComparisonsCommand::OpenCleaningMenu),
                cleaning_menu.0,
                cleaning_menu.1,
                language,
                appearance,
                popups,
            )),
    )
}

fn variables_action_column(
    language: &LanguageHandle,
    appearance: Appearance,
) -> Padding<SplitsEditorAction> {
    Padding::new(
        Insets {
            top: 30.0,
            ..Insets::default()
        },
        Column::new().spacing(8.0).push(side_button(
            SplitsEditorCommand::Variables(VariablesCommand::OpenAddVariablePrompt),
            language,
            appearance,
        )),
    )
}

pub(super) fn build_scrollable_splits_editor_tab(
    content: impl Widget<SplitsEditorAction> + 'static,
    appearance: Appearance,
) -> Card<SplitsEditorAction> {
    // The shared GUI layer now owns the nested-safe scroll viewport and the
    // adaptive scrollbar lane behavior. The splits editor only needs to choose
    // its local visual styles and provide the tab content, which keeps the
    // editor code focused on editing behavior rather than low-level scrolling
    // geometry.
    Card::with_style(
        ScrollViewport::new(splits_editor_tab_scroll_style(appearance), content),
        auto_splitter_tab_panel_style(appearance),
    )
}

pub(super) struct FixedSize<Message> {
    width: f32,
    height: f32,
    child: Box<dyn Widget<Message>>,
}

impl<Message> FixedSize<Message> {
    pub(super) fn new<W>(child: W, width: f32, height: f32) -> Self
    where
        W: Widget<Message> + 'static,
    {
        Self {
            width,
            height,
            child: Box::new(child),
        }
    }
}

impl<Message> Widget<Message> for FixedSize<Message> {
    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<Message> {
        self.child.handle_event(event)
    }

    fn flex_properties(&self) -> livesplit_gui::widgets::FlexProperties {
        livesplit_gui::widgets::FlexProperties {
            grow: Some(0.0),
            shrink: Some(0.0),
            min_width: Some(self.width),
            min_height: Some(self.height),
        }
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<livesplit_gui::accesskit::NodeId>,
    ) {
        self.child.append_accessibility(builder, path, nodes);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<Message> {
        self.child.handle_accessibility_action(path, request)
    }

    fn has_focus(&self) -> bool {
        self.child.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
        self.child.clear_focus()
    }

    fn focus_first(&mut self) -> bool {
        self.child.focus_first()
    }

    fn focus_last(&mut self) -> bool {
        self.child.focus_last()
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        self.child.advance_focus_within(backwards)
    }

    fn frame_request(&self) -> FrameRequest {
        self.child.frame_request()
    }

    fn measure(&mut self, _fonts: &FontContext, _available_width: f32) -> GuiResult<WidgetMeasure> {
        Ok(WidgetMeasure {
            width: self.width,
            height: self.height,
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.child.layout(
            fonts,
            Rect::from_xywh(rect.left, rect.top, rect.width(), rect.height()),
        )
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        self.child.draw(canvas, fonts, caret_visible)
    }

    fn ime_allowed(&self) -> bool {
        self.child.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
        self.child.ime_cursor_area()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.child.focused_rect()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.child.cursor_icon()
    }
}

fn popup_side_button(
    action: SplitsEditorCommand,
    popup_menu: PopupMenuHandle,
    popup_source_id: PopupSourceId,
    language: &LanguageHandle,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> PopupSideButtonWidget {
    PopupSideButtonWidget::new(
        side_button(action.clone(), language, appearance),
        action,
        popup_menu,
        popup_source_id,
        260.0,
        popups,
    )
}

pub(super) fn side_button(
    action: SplitsEditorCommand,
    language: &LanguageHandle,
    appearance: Appearance,
) -> ButtonWidget<SplitsEditorAction> {
    ButtonWidget::with_style(
        action.with_language(language),
        splits_editor_side_button_style(appearance),
    )
    .wrap_label()
}

fn enabled_side_button(
    action: SplitsEditorCommand,
    enabled: ButtonEnabledHandle,
    language: &LanguageHandle,
    appearance: Appearance,
) -> ButtonWidget<SplitsEditorAction> {
    side_button(action, language, appearance).with_enabled_handle(enabled)
}

// FIXME: This is another local menu-button implementation, separate from the
// main context-menu button grid and the generic popup-menu widgets. Consolidate
// these into a shared icon/menu button widget so disabled cursor behavior,
// tooltip timing, icon sizing, accessibility labels, and popup anchoring are
// fixed once for every menu-like button in the app.
struct PopupSideButtonWidget {
    popups: livesplit_gui::PopupCommandProducer,
    button: ButtonWidget<SplitsEditorAction>,
    // The splits editor uses the same "button that opens a popup menu" chrome
    // for both Comparisons and Cleaning. Keeping the triggering action here
    // avoids baking any one menu into the widget itself.
    open_action: SplitsEditorCommand,
    popup_menu: PopupMenuHandle,
    popup_source_id: PopupSourceId,
    logical_width: f64,
    bounds: Rect,
    open_requested: bool,
}

impl PopupSideButtonWidget {
    fn new(
        button: ButtonWidget<SplitsEditorAction>,
        open_action: SplitsEditorCommand,
        popup_menu: PopupMenuHandle,
        popup_source_id: PopupSourceId,
        logical_width: f64,
        popups: &livesplit_gui::PopupCommandProducer,
    ) -> Self {
        Self {
            popups: popups.clone(),
            button: button.opens_menu(),
            open_action,
            popup_menu,
            popup_source_id,
            logical_width,
            bounds: Rect::new_empty(),
            open_requested: false,
        }
    }

    fn default_popup_origin(&self) -> Point {
        Point::new(self.bounds.left, self.bounds.bottom)
    }

    fn open_popup(&mut self, window: &dyn Window, position: Point) -> bool {
        self.open_requested = false;
        open_popup_menu(
            window,
            self.popup_source_id.clone(),
            self.popup_menu.clone(),
            position,
            self.logical_width,
            &self.popups,
        )
    }
}

impl Widget<SplitsEditorAction> for PopupSideButtonWidget {
    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<SplitsEditorAction> {
        if self.open_requested
            && let WidgetEvent::Frame { window, .. }
            | WidgetEvent::CursorMoved { window, .. }
            | WidgetEvent::MouseInput { window, .. } = event
        {
            return WidgetUpdate::redraw_if(self.open_popup(window, self.default_popup_origin()));
        }

        let mut update = self.button.handle_event(event.clone());
        if update.message.as_ref().map(|action| &action.command) == Some(&self.open_action) {
            update.message = None;
            match event {
                WidgetEvent::ContextMenu { window } => {
                    self.open_requested = false;
                    update.needs_redraw |= self.popup_menu.open_from_keyboard(
                        window,
                        self.popup_source_id.clone(),
                        self.default_popup_origin(),
                        self.logical_width,
                        &self.popups,
                    );
                }
                WidgetEvent::MouseInput {
                    position: Some(position),
                    window,
                    ..
                } => {
                    update.needs_redraw |= self.open_popup(window, position);
                }
                WidgetEvent::Frame { window, .. } | WidgetEvent::CursorMoved { window, .. } => {
                    update.needs_redraw |= self.open_popup(window, self.default_popup_origin());
                }
                _ => {
                    self.open_requested = true;
                    update.needs_redraw = true;
                }
            }
        }
        update
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<livesplit_gui::accesskit::NodeId>,
    ) {
        self.button.append_accessibility(builder, path, nodes);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<SplitsEditorAction> {
        let mut update = self.button.handle_accessibility_action(path, request);
        if update.message.as_ref().map(|action| &action.command) == Some(&self.open_action) {
            self.open_requested = true;
            update.message = None;
            update.needs_redraw = true;
        }
        update
    }

    fn has_focus(&self) -> bool {
        self.button.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
        self.button.clear_focus()
    }

    fn focus_first(&mut self) -> bool {
        self.button.focus_first()
    }

    fn focus_last(&mut self) -> bool {
        self.button.focus_last()
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        self.button.advance_focus_within(backwards)
    }

    fn frame_request(&self) -> FrameRequest {
        self.button.frame_request()
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<WidgetMeasure> {
        self.button.measure(fonts, available_width)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.bounds = rect;
        self.button.layout(fonts, rect)
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        self.button.draw(canvas, fonts, caret_visible)
    }

    fn ime_allowed(&self) -> bool {
        self.button.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
        self.button.ime_cursor_area()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.button.focused_rect()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.button.cursor_icon()
    }
}

/// Persistent editor chrome and input routing. Feature components supply content
/// through these slots; the shell never owns core editing or live runtime state.
/// Keeping it mounted preserves footer/tab focus across feature reconstruction.
pub(super) struct EditorShell {
    pub(super) root: Column<SplitsEditorAction>,
    pub(super) active_tab: SplitsEditorTab,
    pub(super) active_side_panel: Option<SplitsEditorSidePanelKind>,
    pub(super) modifiers: ModifiersState,
    pub(super) action_panel: WidgetSlotHandle<SplitsEditorAction>,
    pub(super) editor_panel: WidgetSlotHandle<SplitsEditorAction>,
    pub(super) metadata_panel: WidgetSlotHandle<SplitsEditorAction>,
    pub(super) timing_tabs: SegmentedControlHandle,
}
