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
        dialog_buttons::confirmation_row,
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
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, PopupSourceId,
    accesskit::{ActionRequest, NodeId},
    graphics::{Canvas, Rect},
    theme::Appearance,
    widgets::{
        ActionButton, Align, Button, ButtonEnabledHandle, Card, Column, Event, FlexProperties,
        Flexible, Insets, Measure, Padding, PopupMenuHandle, Row, ScrollViewport, SegmentedControl,
        SegmentedControlHandle, Slot, SlotHandle, Update, VerticalAlign, Widget,
    },
    winit::{cursor::CursorIcon, keyboard::ModifiersState},
};

// Logical pixels. Keep the game-icon card square and both rows aligned. Longer
// localized action labels wrap vertically instead of widening either column.
pub const SPLITS_EDITOR_COLUMN_WIDTH: f32 = 160.0;
pub const SPLITS_EDITOR_SIDE_BUTTON_WIDTH: f32 = SPLITS_EDITOR_COLUMN_WIDTH;
pub const SPLITS_EDITOR_COLUMN_GAP: f32 = 16.0;

// Logical pixels: preserve the existing comparison/cleaning menu width.
const SIDE_MENU_WIDTH: f64 = 260.0;

// Logical client size. Keep the existing button padding/spacing at roomy sizes;
// the minimum must fit metadata, all nine segment actions and the footer. Their
// worst localized client-height requirement is 654 pixels, including wrapped
// labels; round up to the next ten pixels for layout rounding. Windowless tests
// check the real localized widgets against this bound, in both appearances.
pub const SPLITS_EDITOR_MIN_WIDTH: f32 = 500.0;
pub const SPLITS_EDITOR_MIN_HEIGHT: f32 = 660.0;

// These helpers define the outer shell chrome of the splits editor: the fixed
// metadata/body/footer layout, the side action rails, and the tiny utility
// widgets they rely on. Grouping them together keeps the main file focused on
// orchestration while avoiding a misleading split where the reusable-looking
// chrome helpers are scattered across unrelated feature modules.

// These independent retained handles are supplied only at shell construction;
// grouping their owners into a broad context would obscure their lifetimes.
#[allow(clippy::too_many_arguments)]
pub fn splits_editor_root(
    action_panel: SlotHandle<SplitsEditorAction>,
    editor_panel: SlotHandle<SplitsEditorAction>,
    metadata_panel: SlotHandle<SplitsEditorAction>,
    timing_tabs: SegmentedControlHandle,
    network_status: SlotHandle<SplitsEditorAction>,
    confirm_enabled: ButtonEnabledHandle,
    language: &LanguageHandle,
    appearance: Appearance,
) -> Column<SplitsEditorAction> {
    Column::new()
        .push(
            Flexible::new(Card::with_style(
                Column::new()
                    .spacing(16.0)
                    .push(Slot::new(metadata_panel))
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
        .push(splits_editor_footer(
            confirm_enabled,
            network_status,
            language,
            appearance,
        ))
}

fn splits_editor_main_area(
    action_panel: SlotHandle<SplitsEditorAction>,
    editor_panel: SlotHandle<SplitsEditorAction>,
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
                Align::new(Slot::new(action_panel)),
            )
            .fixed_width_with_external_scrollbar(
                SPLITS_EDITOR_COLUMN_WIDTH,
                SPLITS_EDITOR_COLUMN_GAP,
            ),
        )
        .push(
            Flexible::new(
                Column::new()
                    .push(SegmentedControl::new_with_style(
                        timing_tabs,
                        editor_tabs_style(appearance),
                    ))
                    .push(
                        Flexible::new(Slot::new(editor_panel))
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
pub fn build_active_side_panel(
    kind: SplitsEditorSidePanelKind,
    buttons: SegmentActionHandles,
    comparisons_menu: (PopupMenuHandle, PopupSourceId),
    cleaning_menu: (PopupMenuHandle, PopupSourceId),
    auto_splitter_actions: SlotHandle<SplitsEditorAction>,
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
            Slot::new(auto_splitter_actions),
        ),
        SplitsEditorSidePanelKind::Rules => Padding::new(Insets::default(), Column::new()),
    }
}

fn splits_editor_footer(
    confirm_enabled: ButtonEnabledHandle,
    network_status: SlotHandle<SplitsEditorAction>,
    language: &LanguageHandle,
    appearance: Appearance,
) -> Card<SplitsEditorAction> {
    Card::with_style(
        Row::new()
            .spacing(SPLITS_EDITOR_COLUMN_GAP)
            .vertical_align(VerticalAlign::Center)
            .push(
                Flexible::new(Slot::new(network_status))
                    .grow(1.0)
                    .shrink(1.0)
                    .min_width(0.0),
            )
            .push(
                // Status rows grow to their available width during measurement.
                // Reserve the actions' intrinsic width before shrinking that
                // status area, or even a short message can compress button text.
                Flexible::new(confirmation_row(
                    Button::with_style(
                        SplitsEditorCommand::ConfirmClose.with_language(language),
                        appearance.dialog_button_style(),
                    )
                    .with_enabled_handle(confirm_enabled),
                    Button::with_style(
                        SplitsEditorCommand::CancelClose.with_language(language),
                        appearance.dialog_button_style(),
                    ),
                ))
                .shrink(0.0),
            ),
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

pub fn build_scrollable_splits_editor_tab(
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

pub struct FixedSize<Message> {
    width: f32,
    height: f32,
    child: Box<dyn Widget<Message>>,
}

impl<Message> FixedSize<Message> {
    pub fn new<W>(child: W, width: f32, height: f32) -> Self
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
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        self.child.handle_event(event)
    }

    fn flex_properties(&self) -> FlexProperties {
        FlexProperties {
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
        nodes: &mut Vec<NodeId>,
    ) {
        self.child.append_accessibility(builder, path, nodes);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        self.child.handle_accessibility_action(path, request)
    }

    fn set_viewport(&mut self, viewport: Rect) {
        self.child.set_viewport(viewport);
    }

    fn captures_pointer(&self) -> bool {
        self.child.captures_pointer()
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

    fn measure(&mut self, _fonts: &FontContext, _available_width: f32) -> GuiResult<Measure> {
        Ok(Measure {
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

    fn editing(&self) -> Option<EditingContext> {
        self.child.editing()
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
) -> ActionButton<SplitsEditorAction> {
    ActionButton::new(
        side_button(action, language, appearance),
        // These menu openers already display their full localized names.
        // Empty help uses the shared tooltip state's disabled path, retaining
        // the same menu/focus/accessibility control without redundant popups.
        |_| "",
        appearance.tooltip_style(),
        popups,
    )
    .with_menu(popup_menu, popup_source_id, SIDE_MENU_WIDTH)
}

pub fn side_button(
    action: SplitsEditorCommand,
    language: &LanguageHandle,
    appearance: Appearance,
) -> Button<SplitsEditorAction> {
    Button::with_style(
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
) -> Button<SplitsEditorAction> {
    side_button(action, language, appearance).with_enabled_handle(enabled)
}

/// Persistent editor chrome and input routing. Feature components supply content
/// through these slots; the shell never owns core editing or live runtime state.
/// Keeping it mounted preserves footer/tab focus across feature reconstruction.
pub struct EditorShell {
    pub root: Column<SplitsEditorAction>,
    pub active_tab: SplitsEditorTab,
    pub active_side_panel: Option<SplitsEditorSidePanelKind>,
    pub modifiers: ModifiersState,
    pub action_panel: SlotHandle<SplitsEditorAction>,
    pub editor_panel: SlotHandle<SplitsEditorAction>,
    pub metadata_panel: SlotHandle<SplitsEditorAction>,
    pub network_status: SlotHandle<SplitsEditorAction>,
    pub timing_tabs: SegmentedControlHandle,
}

#[cfg(test)]
mod tests {
    //! Real localized menu buttons keep hover quiet while retaining activation.
    //! Geometry and accessibility run on CPU; native menu lifetime is validated
    //! through the shared popup manager and separate desktop checks.

    use crate::{
        localization::{LiveLanguage, SUPPORTED_LANGUAGES},
        windows::splits_editor_window::{
            action::SplitsEditorCommand,
            comparisons::ComparisonsCommand,
            layout::{SPLITS_EDITOR_COLUMN_WIDTH, popup_side_button},
        },
    };

    use livesplit_gui::{
        AccessibilityBuilder, FontContext, FrameRequest, PopupCommandQueue, PopupSourceId,
        accesskit::{Action, ActionRequest, HasPopup, Role, TreeId},
        graphics::{Rect, text::FontMgr},
        theme::Appearance,
        widgets::{ButtonData, Event, PopupMenuEntry, PopupMenuHandle, Widget},
    };

    #[test]
    fn fixed_size_preserves_child_clip_and_pointer_capture() {
        use crate::windows::splits_editor_window::layout::FixedSize;
        use livesplit_gui::widgets::Update;
        use std::{cell::Cell, rc::Rc};

        struct Probe(Rc<Cell<Rect>>);

        impl Widget for Probe {
            fn handle_event(&mut self, _: Event<'_>) -> Update<()> {
                Update::none()
            }

            fn set_viewport(&mut self, viewport: Rect) {
                self.0.set(viewport);
            }

            fn captures_pointer(&self) -> bool {
                true
            }
        }

        let observed = Rc::new(Cell::new(Rect::new_empty()));
        let mut wrapper = FixedSize::new(Probe(observed.clone()), 100.0, 80.0);
        let clip = Rect::from_xywh(5.0, 10.0, 50.0, 40.0);
        wrapper.set_viewport(clip);

        assert_eq!(observed.get(), clip);
        assert!(wrapper.captures_pointer());
    }

    #[test]
    fn labelled_menu_buttons_have_no_hover_help_but_keep_names_and_activation() {
        let fonts = FontContext::new(FontMgr::new());
        let commands = PopupCommandQueue::new();

        for &lang in SUPPORTED_LANGUAGES {
            let language = LiveLanguage::new(lang);

            for appearance in [Appearance::Light, Appearance::Dark] {
                for command in [
                    ComparisonsCommand::OpenComparisonsMenu,
                    ComparisonsCommand::OpenCleaningMenu,
                ] {
                    let mut button = popup_side_button(
                        SplitsEditorCommand::Comparisons(command),
                        PopupMenuHandle::new([PopupMenuEntry::action(1, "fixture.item")]),
                        PopupSourceId::new(),
                        &language.reader(),
                        appearance,
                        &commands.producer(),
                    );

                    let measure = button.measure(&fonts, SPLITS_EDITOR_COLUMN_WIDTH).unwrap();
                    let bounds = Rect::from_wh(measure.width, measure.height);
                    button.layout(&fonts, bounds).unwrap();
                    button.handle_event(Event::PointerPosition {
                        position: bounds.center(),
                    });
                    assert_eq!(button.frame_request(), FrameRequest::default());

                    let mut builder = AccessibilityBuilder::new("fixture", bounds);
                    let mut nodes = Vec::new();
                    button.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
                    let (tree, _) = builder.finish(nodes).into_parts();
                    let (id, node) = tree
                        .nodes
                        .iter()
                        .find(|(_, node)| node.role() == Role::Button)
                        .unwrap();
                    assert_eq!(node.label(), Some(button.data().label()));
                    assert_eq!(node.has_popup(), Some(HasPopup::Menu));
                    assert!(node.supports_action(Action::ShowContextMenu));

                    let update = button.handle_accessibility_action(
                        &[],
                        &ActionRequest {
                            action: Action::Click,
                            target_tree: TreeId::ROOT,
                            target_node: *id,
                            data: None,
                        },
                    );

                    assert!(update.message.is_none());
                    assert!(button.has_focus());
                    assert!(button.frame_request().deadline.is_some());
                    button.clear_focus();
                    assert_eq!(button.frame_request(), FrameRequest::default());
                }
            }
        }
    }
}
