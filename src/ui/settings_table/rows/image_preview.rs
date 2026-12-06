//! A noninteractive image sample in the background chooser. It reads the
//! retained slider values at paint time; image filtering belongs to the scene
//! renderer and the row owns the selected image and its persistence.

use crate::{
    layout::renderer::BackgroundSample,
    localization::Label,
    ui::settings_table::{ImageSelectButtonHandle, tr},
};
use livesplit_core::{
    Lang,
    settings::{Image as SettingsImage, ImageId},
};
use livesplit_gui::{
    AccessibilityBuilder, FontContext, GuiResult,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    accesskit::{Node, NodeId, Role},
    drawing::draw_checkerboard,
    graphics::{Canvas, Rect},
    theme::Appearance,
    widgets::{ColorPickerStyle, Event, Measure, PercentageHandle, Update, Widget},
};
use std::{
    cell::{RefCell, RefMut},
    rc::Rc,
};

// Reserve a stable strip, in logical pixels, above the file and adjustment controls.
const HEIGHT: f32 = 112.0;
// A two-times thumbnail covers the panel's 356-point content width.
const MAX_EDGE: u32 = 720;

/// The row and its popup share a single decoded thumbnail and blur cache.
#[derive(Clone)]
pub struct ImageDraft {
    pub handle: ImageSelectButtonHandle,
    pub fields: [PercentageHandle; 3],
    saved: Option<SettingsImage>,
    sample: Rc<RefCell<Option<CachedImage>>>,
}

struct CachedImage {
    id: ImageId,
    sample: Option<BackgroundSample>,
}

impl ImageDraft {
    pub fn new(
        handle: ImageSelectButtonHandle,
        fields: [PercentageHandle; 3],
        saved: Option<SettingsImage>,
    ) -> Self {
        Self {
            handle,
            fields,
            saved,
            sample: Rc::default(),
        }
    }

    fn sample(&self) -> RefMut<'_, Option<BackgroundSample>> {
        let id = self.handle.image_id();
        let mut cache = self.sample.borrow_mut();
        if cache.as_ref().is_none_or(|entry| entry.id != id) {
            let image = self.handle.selected_image();
            let sample = image
                .as_ref()
                .or(self.saved.as_ref())
                .filter(|img| *img.id() == id)
                .and_then(|img| BackgroundSample::decode(img.data(), MAX_EDGE));
            *cache = Some(CachedImage { id, sample });
        }
        RefMut::map(cache, |entry| {
            &mut entry
                .as_mut()
                .expect("the current image ID is cached above")
                .sample
        })
    }

    pub fn available(&self) -> bool {
        self.sample().is_some()
    }

    pub fn draw(&self, canvas: &Canvas, bounds: Rect, style: &ColorPickerStyle) {
        if let Some(sample) = self.sample().as_mut() {
            let rect = sample.fit(bounds);
            draw_checkerboard(
                canvas,
                rect,
                style.checker_size,
                style.colors.checker_light,
                style.colors.checker_dark,
            );
            sample.draw(
                canvas,
                rect,
                self.fields.each_ref().map(PercentageHandle::fraction),
            );
        }
    }
}

pub struct ImagePreview {
    draft: ImageDraft,
    label: &'static str,
    style: ColorPickerStyle,
    bounds: Rect,
}

impl ImagePreview {
    pub fn new(draft: ImageDraft, appearance: Appearance, lang: Lang) -> Self {
        Self {
            draft,
            label: tr(Label::ImagePreview, lang),
            style: appearance.color_picker_style(),
            bounds: Rect::new_empty(),
        }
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
        self.bounds = rect;
        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, _: &FontContext, _: bool) -> GuiResult<()> {
        self.draft.draw(canvas, self.bounds, &self.style);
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
            let rect = self
                .draft
                .sample()
                .as_ref()
                .map_or(self.bounds, |sample| sample.fit(self.bounds));
            node.set_bounds(rect_to_accesskit(rect));
            node.set_label(self.label);
            nodes.push(builder.push_node(path, node, Vec::new()));
        }
    }
}
