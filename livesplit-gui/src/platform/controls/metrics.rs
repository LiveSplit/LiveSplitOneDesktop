//! Supplies native inputs to appearance factories. Standalone style construction
//! follows the same thread-aware backend policy as a style made for a window.

use crate::{
    appearance::{
        styles::{DropdownStyle, PanelStyle, ToggleStyle},
        theme::Appearance,
    },
    interaction::scroll::wheel,
    platform::controls::switch,
};

impl Appearance {
    /// Build a scrollable panel using the selected backend's wheel policy.
    pub fn panel_style(self) -> PanelStyle {
        self.panel_style_with_wheel(wheel::GLIDES)
    }

    /// Use the same wheel policy for a dialog's edge-to-edge scroll area.
    pub fn dialog_scroll_style(self) -> PanelStyle {
        self.dialog_scroll_style_with_wheel(wheel::GLIDES)
    }

    /// Capture the wheel policy for the popup belonging to this dropdown.
    pub fn dropdown_style(self) -> DropdownStyle {
        self.dropdown_style_with_wheel(wheel::GLIDES)
    }

    /// Match a native switch where the backend can measure it on this thread.
    pub fn toggle_style(self) -> ToggleStyle {
        self.toggle_style_with_track(switch::track_size())
    }
}
