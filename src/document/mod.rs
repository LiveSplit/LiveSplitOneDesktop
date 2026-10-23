//! Validated application document loading, independent of windows and preferences.
//!
//! Readers own file decoding and content invariants, not activation, confirmation
//! workflows or persistence. Callers publish a returned layout only after success.

use livesplit_core::{
    Layout,
    layout::{self, LayoutSettings},
};
use std::{error::Error, fs, io::Cursor, path::Path};

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Read a non-empty JSON or XML layout and whether its format supports direct
/// saving. Reject unusable content before callers publish a path or save access.
pub fn read_layout(path: &Path) -> Result<(Layout, bool)> {
    let file = fs::read_to_string(path)?;

    if let Ok(settings) = LayoutSettings::from_json(Cursor::new(&file)) {
        // The XML parser already rejects component-free layouts, while JSON
        // settings parsing only checks the format. Enforce the same content
        // invariant before publishing a layout that its editor cannot open.
        if settings.components.is_empty() {
            return Err(layout::parser::Error::Empty.into());
        }

        return Ok((Layout::from_settings(settings), true));
    }

    layout::parser::parse(&file)
        .map(|layout| (layout, false))
        .map_err(Into::into)
}
