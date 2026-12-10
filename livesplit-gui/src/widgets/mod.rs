//! Reusable UI controls, container composition and their event/layout contracts.
//!
//! Callers provide content, localized labels and explicit popup/appearance inputs;
//! widgets own UI-thread interaction, layout and painting, never application policy
//! or native-window lifetime. Keep retained handles on their originating UI thread.

pub(crate) mod composition;
pub(crate) mod content;
pub(crate) mod controls;
pub(crate) mod overlays;
// Keep the public widget paths for callers that compose custom popup panels.
pub use crate::popup::{ActionButton, PanelReturn};
pub use overlays::requests::OverlayProducer;

pub(crate) mod containers;
pub use crate::{
    appearance::styles::SurfaceStyle,
    widgets::{
        composition::{
            collapsible::{CollapsibleHandle, CollapsibleSection, CollapsibleSectionStyle},
            dialog_scaffold::{DialogScaffold, dialog_footer},
            disclosure_menu::DisclosureAction,
            landmark::Landmark,
            slot::{Slot, SlotHandle},
        },
        containers::{
            layout::arrangement::{
                StackItem, WrapLayoutStyle, layout_stack, layout_wrap, measure_stack, measure_wrap,
            },
            viewports::{
                panel::{
                    Insets, PanelStyle, ScrollablePanelLayout, compute_scrollable_panel_layout,
                    compute_scrollable_panel_layout_in_rect, draw_panel,
                },
                scroll_state::{SCROLL_LINE_DISTANCE, ScrollState},
            },
        },
        content::{
            icon::{
                Icon, IconDefinition, IconElement, IconFit, IconGeometry, IconParseError,
                IconStyle, IconViewBox,
            },
            image::{Image, ImageFit, ImageStyle},
            markdown::{
                Markdown, MarkdownImageHandle, MarkdownImages, MarkdownLabels, MarkdownStyle,
            },
            text_block::{
                TextBlock, TextBlockAlign, TextBlockStyle, draw_text_block, measure_text_block,
            },
        },
        controls::{
            button::{
                Button, ButtonColors, ButtonData, ButtonEnabledHandle, ButtonLayout, ButtonProps,
                ButtonResponse, ButtonStyle, ButtonVisualState, draw_button, measure_button,
            },
            color_picker::{
                ColorButtonEdit, ColorButtonEditing, ColorMenuLabels, ColorPicker,
                ColorPickerColors, ColorPickerHandle, ColorPickerLabels, ColorPickerStyle,
                ColorValue, PREDEFINED_COLORS, PickedColor, PresetColor, PresetNames,
                draw_color_button, draw_color_swatch, draw_swatch_content, draw_swatch_frame,
                format_hex, hsv_to_rgb, parse_hex, rgb_to_hsv,
            },
            dropdown::{
                Dropdown, DropdownColors, DropdownHandle, DropdownLabel, DropdownLabelCache,
                DropdownLayout, DropdownStyle,
            },
            link::{Link, LinkColors, LinkStyle},
            segmented_control::{
                SegmentedControl, SegmentedControlColors, SegmentedControlHandle,
                SegmentedControlStyle,
            },
            selectable_list::{
                SelectableList, SelectableListColors, SelectableListHandle, SelectableListItem,
                SelectableListStyle,
            },
            slider::{PercentageHandle, PercentageSlider, SliderStyle},
            text_input::{
                RetainedTextInput, SuggestionOrder, SuggestionPopup, TextInputActionLabels,
                TextInputChrome, TextInputHandle,
            },
            toggle::{Toggle, ToggleColors, ToggleHandle, ToggleStyle},
        },
        overlays::{
            link_menu::LinkMenuLabels,
            menu_target::{MenuInvocation, MenuTarget},
            popup_menu::{
                ContextMenuTrigger, MenuToggleSide, PopupMenuActionMap, PopupMenuButton,
                PopupMenuEntry, PopupMenuHandle,
            },
            tooltip::{Tooltip, TooltipDelay, TooltipStyle, label::LabelHit},
        },
    },
};
mod widget;

#[derive(Clone, Copy, Default)]
pub struct Measure {
    pub width: f32,
    pub height: f32,
}

pub(crate) use crate::widgets::{
    controls::{color_picker::ColorPickerPopupRequest, dropdown::DropdownPopupRequest},
    overlays::{
        popup_menu::{PopupMenuInitialSelection, PopupMenuPopupRequest},
        tooltip::TooltipPopupRequest,
    },
};
pub use containers::{
    Align, Card, CardStyle, Column, EditableTableBody, EditableTableRow, Flexible, HorizontalAlign,
    Padding, Row, ScrollPanel, ScrollPosition, ScrollViewport, Spacer, Table, TableBodyInteraction,
    TableColumn, TableStyle, TableViewport, TableViewportColors, VerticalAlign, Wrap,
};

// Popup menus outside this module lay out their row labels on one line too.
pub use crate::widgets::content::typography::build_ellipsized_line;
pub(crate) use widget::merge_updates;
pub use widget::{
    Event, FlexProperties, RenderState, ScrollOrigin, ScrollRequest, TabStart, Update, Widget,
};

// TSF needs a weak, reentrancy-safe handle to each mounted field. Fresh mounts
// still construct a fresh controller; only retained mounts reuse a controller.
#[cfg(win32_backend)]
pub use controls::text_input::RetainedTextInput as TextInput;
#[cfg(not(win32_backend))]
pub use controls::text_input::TextInput;
