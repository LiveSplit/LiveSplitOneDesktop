//! A noninteractive image sample in the background chooser. It reads the
//! retained slider values at paint time; image filtering belongs to the scene
//! renderer and the row owns the selected image and its persistence.

use crate::{
    scene_renderer::BackgroundSample,
    windows::settings_table::{Appearance, Label, Lang, SettingsImage, tr},
};
use livesplit_gui::{
    AccessibilityBuilder, FontContext, GuiResult,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    accesskit::{Node, NodeId, Role},
    drawing::draw_checkerboard,
    graphics::{Canvas, Color, Rect},
    widgets::{Event, Measure, PercentageHandle, Update, Widget},
};

// Reserve a stable strip, in logical pixels, above the file and adjustment controls.
const HEIGHT: f32 = 112.0;
// A two-times thumbnail covers the panel's 356-point content width.
const MAX_EDGE: u32 = 720;

pub struct ImagePreview {
    sample: BackgroundSample,
    fields: [PercentageHandle; 3],
    label: &'static str,
    checker: [Color; 2],
    checker_size: f32,
    bounds: Rect,
}

impl ImagePreview {
    pub fn new(
        image: &SettingsImage,
        fields: &[PercentageHandle; 3],
        appearance: Appearance,
        lang: Lang,
    ) -> Option<Self> {
        let style = appearance.color_picker_style();
        Some(Self {
            sample: BackgroundSample::decode(image.data(), MAX_EDGE)?,
            fields: fields.clone(),
            label: tr(Label::ImagePreview, lang),
            checker: [style.colors.checker_light, style.colors.checker_dark],
            checker_size: style.checker_size,
            bounds: Rect::new_empty(),
        })
    }
}

impl<M> Widget<M> for ImagePreview {
    fn handle_event(&mut self, _: Event<'_>) -> Update<M> {
        Update::none()
    }

    fn measure(&mut self, _: &FontContext, width: f32) -> GuiResult<Measure> {
        Ok(Measure {
            width,
            height: HEIGHT,
        })
    }

    fn layout(&mut self, _: &FontContext, rect: Rect) -> GuiResult<()> {
        self.bounds = self.sample.fit(rect);
        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, _: &FontContext, _: bool) -> GuiResult<()> {
        // Confine the transparency pattern to the image itself so its full
        // extent is visible even with the opacity slider at zero.
        draw_checkerboard(
            canvas,
            self.bounds,
            self.checker_size,
            self.checker[0],
            self.checker[1],
        );
        self.sample.draw(
            canvas,
            self.bounds,
            self.fields.each_ref().map(PercentageHandle::fraction),
        );
        Ok(())
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        if is_accessible_rect(self.bounds) {
            let mut node = Node::new(Role::Image);
            node.set_bounds(rect_to_accesskit(self.bounds));
            node.set_label(self.label);
            nodes.push(builder.push_node(path, node, Vec::new()));
        }
    }
}
