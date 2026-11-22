//! Style vocabulary shared by appearance policy and concrete controls.
//!
//! Per-control modules own only their data contracts and pure operations.
//! They must not import theme, widgets, text-input behavior or application/runtime
//! state. The module stays private; controls re-export its types at their public
//! paths.
//! Appearance-dependent styles require explicit construction; this vocabulary has
//! no themed defaults that could select a palette or introduce an upward dependency.

mod button;
mod card;
mod color_picker;
mod dropdown;
mod insets;
mod link;
mod markdown;
mod panel;
mod segmented_control;
mod selectable_list;
mod slider;
mod surface;
mod table;
mod text_block;
mod text_input;
mod toggle;
mod tooltip;

pub use button::{ButtonColors, ButtonStyle};
pub use card::CardStyle;
pub use color_picker::{ColorPickerColors, ColorPickerStyle};
pub use dropdown::{DropdownColors, DropdownStyle};
pub use insets::Insets;
pub use link::{LinkColors, LinkStyle};
pub use markdown::MarkdownStyle;
pub use panel::PanelStyle;
pub use segmented_control::{SegmentedControlColors, SegmentedControlStyle};
pub use selectable_list::{SelectableListColors, SelectableListStyle};
pub use slider::SliderStyle;
pub use surface::SurfaceStyle;
pub use table::{TableColumn, TableStyle};
pub use text_block::{TextBlockAlign, TextBlockStyle};
pub use text_input::{
    NumberSpacing, TextInputCaret, TextInputColors, TextInputContent, TextInputSingleLineAlign,
    TextInputStyle,
};
pub use toggle::{ToggleColors, ToggleStyle};
pub use tooltip::{TooltipDelay, TooltipStyle};
