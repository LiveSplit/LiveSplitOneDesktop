//! Widget-side overlay triggers and requests. The popup consumer owns the displayed surfaces.

pub(crate) mod anchored;
pub(crate) mod link_menu;
pub(crate) mod menu_target;
pub(crate) mod popup_menu;
pub(crate) mod protocol;
pub(crate) mod requests;
pub(crate) mod source;
#[cfg(not(native_text))]
pub(crate) mod text_menu;
pub(crate) mod tooltip;
