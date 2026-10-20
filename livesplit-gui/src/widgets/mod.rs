mod button;
mod collapsible;
mod color_picker;
mod containers;
mod dialog_scaffold;
mod dropdown;
mod form_widget;
mod icon_widget;
mod image_widget;
mod layout;
mod link;
mod menu_target;
mod panel;
mod popup_menu;
mod segmented_control;
mod selectable_list;
mod text;
mod text_block;
mod text_input_widget;
mod toggle;
mod tooltip;
mod widget;
mod widget_slot;

#[derive(Clone, Copy, Default)]
pub struct WidgetMeasure {
    pub width: f32,
    pub height: f32,
}

pub use button::{
    ButtonColors, ButtonData, ButtonEnabledHandle, ButtonLayout, ButtonProps, ButtonResponse,
    ButtonStyle, ButtonVisualState, ButtonWidget, draw_button, measure_button,
};
pub use collapsible::{CollapsibleHandle, CollapsibleSection, CollapsibleSectionStyle};
pub(crate) use color_picker::ColorPickerPopupRequest;
pub use color_picker::{
    ColorPickerColors, ColorPickerHandle, ColorPickerStyle, ColorPickerWidget, ColorValue,
    PREDEFINED_COLORS, format_hex, hsv_to_rgb, parse_hex, rgb_to_hsv,
};
pub use containers::{
    Align, Card, CardStyle, Column, EditableTableBody, EditableTableRow, Flexible, HorizontalAlign,
    Padding, Row, ScrollPanel, ScrollViewport, Spacer, Table, TableBodyInteraction, TableStyle,
    TableViewport, TableViewportColors, VerticalAlign, Wrap,
};
pub use dialog_scaffold::{DialogScaffold, dialog_footer};
pub(crate) use dropdown::DropdownPopupRequest;
pub use dropdown::{DropdownColors, DropdownHandle, DropdownStyle, DropdownWidget};
pub use form_widget::ScrollState;
pub use icon_widget::{
    Icon, IconDefinition, IconElement, IconParseError, IconStyle, IconViewBox, IconWidget,
};
pub use image_widget::{ImageFit, ImageStyle, ImageWidget};
pub use layout::{
    StackItem, WrapLayoutStyle, layout_stack, layout_wrap, measure_stack, measure_wrap,
};
pub use link::{LinkColors, LinkStyle, LinkWidget};
pub use menu_target::{MenuInvocation, MenuTarget};
pub use panel::{
    Insets, PanelStyle, ScrollablePanelLayout, compute_scrollable_panel_layout,
    compute_scrollable_panel_layout_in_rect, draw_panel,
};
pub use popup_menu::{PopupMenuButton, PopupMenuEntry, PopupMenuHandle, open_popup_menu};
pub(crate) use popup_menu::{PopupMenuInitialSelection, PopupMenuPopupRequest};
pub use segmented_control::{
    SegmentedControlColors, SegmentedControlHandle, SegmentedControlStyle, SegmentedControlWidget,
};
pub use selectable_list::{
    SelectableListColors, SelectableListHandle, SelectableListItem, SelectableListStyle,
    SelectableListWidget,
};
pub use text_block::{
    TextBlockAlign, TextBlockStyle, TextBlockWidget, draw_text_block, measure_text_block,
};
pub use text_input_widget::{TextInputChrome, TextInputHandle, TextInputWidget};
pub(crate) use text_input_widget::{
    TextInputContextMenuActionSink, TextInputContextMenuPopupRequest,
};
pub use toggle::{ToggleColors, ToggleHandle, ToggleStyle, ToggleWidget};
pub(crate) use tooltip::TooltipPopupRequest;
pub use tooltip::{TooltipStyle, TooltipWidget};
pub(crate) use widget::merge_updates;
pub use widget::{FlexProperties, RenderState, Widget, WidgetEvent, WidgetUpdate};
pub use widget_slot::{WidgetSlot, WidgetSlotHandle};
