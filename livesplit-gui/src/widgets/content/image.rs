//! Image sizing, canvas sampling and decorative accessibility output.
//!
//! Callers provide image data and logical geometry; application image selection
//! and native presentation remain outside this widget. Keep it on the UI thread.

use crate::{
    AccessibilityBuilder, FontContext,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    graphics::{Canvas, Color, Image as RasterImage, Paint, Rect, Sampling},
    widgets::{Event, Measure, Update, Widget},
};
use accesskit::{Node, NodeId, Role};

#[derive(Clone, Copy)]
pub enum ImageFit {
    None,
    Contain,
    Fill,
}

#[derive(Clone)]
pub struct ImageStyle {
    pub fit: ImageFit,
    pub max_width: Option<f32>,
    pub max_height: Option<f32>,
    pub background: Option<Color>,
}

impl Default for ImageStyle {
    fn default() -> Self {
        Self {
            fit: ImageFit::Contain,
            max_width: None,
            max_height: None,
            background: None,
        }
    }
}

pub struct Image {
    image: RasterImage,
    style: ImageStyle,
    rect: Rect,
    image_rect: Rect,
}

impl Image {
    pub fn new(image: RasterImage) -> Self {
        Self {
            image,
            style: ImageStyle::default(),
            rect: Rect::new_empty(),
            image_rect: Rect::new_empty(),
        }
    }

    pub fn with_style(mut self, style: ImageStyle) -> Self {
        self.style = style;
        self
    }

    fn intrinsic_size(&self) -> (f32, f32) {
        (self.image.width() as f32, self.image.height() as f32)
    }

    fn measure_size(&self, available_width: f32) -> (f32, f32) {
        let (intrinsic_width, intrinsic_height) = self.intrinsic_size();

        if intrinsic_width <= 0.0 || intrinsic_height <= 0.0 {
            return (0.0, 0.0);
        }

        let mut width = intrinsic_width;
        let mut height = intrinsic_height;

        if let Some(max_width) = self.style.max_width
            && width > max_width
        {
            let scale = max_width / width;
            width *= scale;
            height *= scale;
        }

        if let Some(max_height) = self.style.max_height
            && height > max_height
        {
            let scale = max_height / height;
            width *= scale;
            height *= scale;
        }

        if matches!(self.style.fit, ImageFit::Contain) && width > available_width && width > 0.0 {
            let scale = available_width / width;
            width *= scale;
            height *= scale;
        }

        (width, height)
    }
}

impl<Message> Widget<Message> for Image {
    fn handle_event(&mut self, _event: Event<'_>) -> Update<Message> {
        Update::none()
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        if !is_accessible_rect(self.image_rect) {
            return;
        }

        let mut node = Node::new(Role::Image);
        node.set_bounds(rect_to_accesskit(self.image_rect));
        nodes.push(builder.push_node(path, node, Vec::new()));
    }

    fn measure(&mut self, _fonts: &FontContext, available_width: f32) -> crate::GuiResult<Measure> {
        let (width, height) = self.measure_size(available_width.max(1.0));
        Ok(Measure { width, height })
    }

    fn layout(&mut self, _fonts: &FontContext, rect: Rect) -> crate::GuiResult<()> {
        self.rect = rect;
        let (intrinsic_width, intrinsic_height) = self.intrinsic_size();

        self.image_rect = match self.style.fit {
            ImageFit::Fill => rect,
            ImageFit::None => {
                Rect::from_xywh(rect.left, rect.top, intrinsic_width, intrinsic_height)
            }
            ImageFit::Contain => {
                let (width, height) = self.measure_size(rect.width().max(1.0));
                Rect::from_xywh(
                    rect.left + ((rect.width() - width) * 0.5).max(0.0),
                    rect.top + ((rect.height() - height) * 0.5).max(0.0),
                    width,
                    height,
                )
            }
        };

        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        _fonts: &FontContext,
        _caret_visible: bool,
    ) -> crate::GuiResult<()> {
        if let Some(background) = self.style.background {
            let mut fill = Paint::default();
            fill.set_anti_alias(true);
            fill.set_color(background);
            canvas.draw_rect(self.rect, &fill);
        }

        let paint = Paint::default();

        // Images are usually shown smaller than they are, as icons are;
        // mipmap sampling averages their detail instead of picking scattered
        // pixels, the way the timer's own icons are drawn.
        canvas.draw_image_rect(
            &self.image,
            None,
            self.image_rect,
            Sampling::LinearMipmapLinear,
            &paint,
        );

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        FontContext,
        graphics::{
            canvas::tests::{AVERAGE_TOLERANCE, AVERAGED_GRAY, drawn_gray, stripes},
            text::FontMgr,
        },
        widgets::{Image, Widget},
    };

    #[test]
    fn images_shown_smaller_average_their_detail() {
        // Segment and game icons in the splits editor are drawn by this
        // widget far below their size. They used to sample the nearest
        // pixel, which made them look coarser than the timer's own icons.
        let fonts = FontContext::new(FontMgr::new());
        // Contain-fitted into a surface an eighth of its size.
        let mut image = Image::new(stripes());

        let gray = drawn_gray(|canvas, bounds| {
            Widget::<()>::layout(&mut image, &fonts, bounds).expect("the image lays out");
            Widget::<()>::draw(&mut image, canvas, &fonts, false).expect("the image draws");
        });

        assert!(
            (gray - AVERAGED_GRAY).abs() <= AVERAGE_TOLERANCE,
            "the image reduced to gray {gray}, not about {AVERAGED_GRAY}"
        );
    }
}
