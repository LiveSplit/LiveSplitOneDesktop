//! Style vocabulary shared by appearance policy and concrete controls.
//!
//! Per-control modules own only their existing data contracts and pure operations.
//! They must not import theme, widgets, text-input behavior or application/runtime
//! state. The module stays private; controls re-export the original public paths.
//! Themed Default implementations belong to theme/defaults so palette policy does
//! not create an upward dependency from this lower vocabulary.

mod button;
mod card;
mod color_picker;
mod dropdown;
mod insets;
mod link;
mod panel;
mod segmented_control;
mod selectable_list;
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
pub use panel::PanelStyle;
pub use segmented_control::{SegmentedControlColors, SegmentedControlStyle};
pub use selectable_list::{SelectableListColors, SelectableListStyle};
pub use text_block::{TextBlockAlign, TextBlockStyle};
pub use text_input::{TextInputColors, TextInputSingleLineAlign, TextInputStyle};
pub use toggle::{ToggleColors, ToggleStyle};
pub use tooltip::TooltipStyle;
