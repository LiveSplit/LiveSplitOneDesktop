//! Adds a local file drop to an existing control. Callers wrap only the
//! intended hit area and handle the returned selection, including any content
//! validation. Hover must never open the file or mutate the editor.

use crate::ui::image_chooser::accepts_image;
use livesplit_gui::{
    FontContext, GuiResult, diagnostics,
    graphics::Rect,
    widgets::{Event, FlexProperties, Update, Widget},
};
use std::path::Path;

/// Adds file selection without adding a focus or accessibility stop.
pub struct FileTarget<W, F> {
    child: W,
    accepts: fn(&Path, bool) -> bool,
    dropped: F,
    bounds: Rect,
}

impl<W, F> FileTarget<W, F> {
    /// Image import has a fixed format list. The owner decodes on release
    /// so it can report failures without replacing the previous image.
    pub fn image<M>(child: W, dropped: F) -> Self
    where
        F: Fn(&Path) -> M,
    {
        Self {
            child,
            accepts: |path, _| accepts_image(path),
            dropped,
            bounds: Rect::default(),
        }
    }

    /// For editable paths whose Open dialog allows all files. Its initial
    /// filters guide browsing, not validation: a module may have any suffix,
    /// and a setting's glob or MIME filters need not map to extensions at all.
    pub fn path<M>(child: W, dropped: F) -> Self
    where
        F: Fn(&Path) -> M,
    {
        Self {
            child,
            accepts: accepts_path,
            dropped,
            bounds: Rect::default(),
        }
    }
}

fn accepts_path(path: &Path, released: bool) -> bool {
    // Both fields store trimmed, single-line Unicode text. Don't silently
    // select a different file through lossy conversion or normalization.
    if path.file_name().is_none()
        || !path
            .to_str()
            .is_some_and(|text| text.trim() == text && !text.contains(['\0', '\r', '\n']))
    {
        return false;
    }

    // A native single-path offer can also name a directory or a pipe. Like
    // Open, accept an existing regular file, following links without changing
    // the selected spelling. A drag may outlive the file it started with.
    if !released {
        return true;
    }

    match path.metadata() {
        Ok(metadata) => metadata.is_file(),
        Err(error) => {
            diagnostics::report(format_args!(
                "Cannot inspect dropped path {path:?}: {error}"
            ));
            false
        }
    }
}

impl<M, W: Widget<M>, F: Fn(&Path) -> M> Widget<M> for FileTarget<W, F> {
    fn single_child(&self) -> Option<&dyn Widget<M>> {
        Some(&self.child)
    }

    fn single_child_mut(&mut self) -> Option<&mut dyn Widget<M>> {
        Some(&mut self.child)
    }

    fn handle_event(&mut self, event: Event<'_>) -> Update<M> {
        if let Event::FileDrop(drop) = event {
            return Update {
                message: drop.accept(
                    self.bounds,
                    |path| (self.accepts)(path, drop.is_release()),
                    &self.dropped,
                ),
                ..Update::none()
            };
        }
        self.child.handle_event(event)
    }

    fn flex_properties(&self) -> FlexProperties {
        self.child.flex_properties()
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.bounds = rect;
        self.child.layout(fonts, rect)
    }
}

#[cfg(test)]
mod tests {
    //! Path feedback is a name check, not a filesystem probe. The owners'
    //! windowless tests cover release and the resulting edits.

    use super::*;

    #[test]
    fn file_drops_only_highlight_names_the_field_can_preserve() {
        let files = tempfile::tempdir().unwrap();
        let absent = files.path().join("設定 file");
        assert!(accepts_path(&absent, false));

        for name in ["", ".", "file\0name", "a\rb", "a\nb", "trailing "] {
            assert!(!accepts_path(Path::new(name), false), "{name:?}");
        }
    }
}
