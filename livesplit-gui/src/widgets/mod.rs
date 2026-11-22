//! Reusable UI controls, container composition and their event/layout contracts.
//!
//! Callers provide content, localized labels and explicit popup/appearance inputs;
//! widgets own UI-thread interaction, layout and painting, never application policy
//! or native-window lifetime. Keep retained handles on their originating UI thread.

mod action_button;
mod button;
mod collapsible;
mod color_picker;
mod containers;
mod dialog_scaffold;
mod dropdown;
mod form;
mod icon;
mod image;
mod layout;
mod link;
mod link_menu;
mod markdown;
mod menu_target;
mod panel;
mod popup_menu;
mod segmented_control;
pub use crate::appearance::styles::SurfaceStyle;
mod selectable_list;
mod slider;
mod slot;
mod text;
mod text_block;
mod text_input;
mod toggle;
pub(crate) mod tooltip;
mod widget;

#[derive(Clone, Copy, Default)]
pub struct Measure {
    pub width: f32,
    pub height: f32,
}

pub use action_button::{ActionButton, PanelReturn};
pub use button::{
    Button, ButtonColors, ButtonData, ButtonEnabledHandle, ButtonLayout, ButtonProps,
    ButtonResponse, ButtonStyle, ButtonVisualState, draw_button, measure_button,
};
pub use collapsible::{CollapsibleHandle, CollapsibleSection, CollapsibleSectionStyle};
pub(crate) use color_picker::ColorPickerPopupRequest;
pub use color_picker::{
    ColorPicker, ColorPickerColors, ColorPickerHandle, ColorPickerLabels, ColorPickerStyle,
    ColorValue, PREDEFINED_COLORS, PickedColor, draw_color_button, draw_color_swatch,
    draw_swatch_content, draw_swatch_frame, format_hex, hsv_to_rgb, parse_hex, rgb_to_hsv,
};
pub use containers::{
    Align, Card, CardStyle, Column, EditableTableBody, EditableTableRow, Flexible, HorizontalAlign,
    Padding, Row, ScrollPanel, ScrollViewport, Spacer, Table, TableBodyInteraction, TableColumn,
    TableStyle, TableViewport, TableViewportColors, VerticalAlign, Wrap,
};
pub use dialog_scaffold::{DialogScaffold, dialog_footer};
pub(crate) use dropdown::DropdownPopupRequest;
pub use dropdown::{
    Dropdown, DropdownColors, DropdownHandle, DropdownLabel, DropdownLabelCache, DropdownLayout,
    DropdownStyle,
};
pub use form::{SCROLL_LINE_DISTANCE, ScrollState};
pub use icon::{
    Icon, IconDefinition, IconElement, IconFit, IconGeometry, IconParseError, IconStyle,
    IconViewBox,
};
pub use image::{Image, ImageFit, ImageStyle};
pub use layout::{
    StackItem, WrapLayoutStyle, layout_stack, layout_wrap, measure_stack, measure_wrap,
};
pub use link::{Link, LinkColors, LinkStyle};
pub use link_menu::LinkMenuLabels;
pub use markdown::{Markdown, MarkdownImageHandle, MarkdownImages, MarkdownLabels, MarkdownStyle};
pub use menu_target::{MenuInvocation, MenuTarget};
pub use panel::{
    Insets, PanelStyle, ScrollablePanelLayout, compute_scrollable_panel_layout,
    compute_scrollable_panel_layout_in_rect, draw_panel,
};
pub use popup_menu::{
    ContextMenuTrigger, PopupMenuActionMap, PopupMenuButton, PopupMenuEntry, PopupMenuHandle,
};

pub(crate) use popup_menu::{PopupMenuInitialSelection, PopupMenuPopupRequest};
pub use segmented_control::{
    SegmentedControl, SegmentedControlColors, SegmentedControlHandle, SegmentedControlStyle,
};
pub use selectable_list::{
    SelectableList, SelectableListColors, SelectableListHandle, SelectableListItem,
    SelectableListStyle,
};
pub use text_block::{
    TextBlock, TextBlockAlign, TextBlockStyle, draw_text_block, measure_text_block,
};

pub use slider::{PercentageHandle, PercentageSlider, SliderStyle};
pub use slot::{Slot, SlotHandle};
// Popup menus outside this module lay out their row labels on one line too.
pub use text::build_ellipsized_line;
pub use text_input::{
    RetainedTextInput, SuggestionOrder, TextInput, TextInputActionLabels, TextInputChrome,
    TextInputHandle,
};
pub use toggle::{Toggle, ToggleColors, ToggleHandle, ToggleStyle};
pub(crate) use tooltip::TooltipPopupRequest;
pub use tooltip::label::LabelHit;
pub use tooltip::{Tooltip, TooltipDelay, TooltipStyle};
pub(crate) use widget::merge_updates;
pub use widget::{Event, FlexProperties, RenderState, ScrollRequest, Update, Widget};
