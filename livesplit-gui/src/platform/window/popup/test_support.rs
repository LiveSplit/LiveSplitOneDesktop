//! Windowless panel painting with the host's resolved decorations. Callers
//! supply the material and appearance to exercise the same paint contract as
//! a presented popup, without opening or focusing a native window.

use crate::{
    FontContext, GuiResult, PopupPanel,
    appearance::theme::Appearance,
    graphics::Canvas,
    platform::window::popup::POPUP_CHROME,
    popup::{PopupContent, PopupPaintInputs},
    text::editor::TextInputContextMenuLabelsHandle,
};

impl<M> PopupPanel<M> {
    /// Paint the real panel and its controls with the presenter's material
    /// decision. This exercises alpha composition on a windowless surface.
    pub fn paint_for_tests(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        appearance: Appearance,
        material: bool,
        labels: &TextInputContextMenuLabelsHandle,
    ) -> GuiResult<()> {
        self.prepare(fonts)?;
        let size = self.logical_size();
        self.render(
            canvas,
            fonts,
            size.width as f32,
            size.height as f32,
            false,
            PopupPaintInputs {
                chrome: POPUP_CHROME,
                appearance,
                material,
                text_input_menu_labels: labels,
            },
        )
    }
}
