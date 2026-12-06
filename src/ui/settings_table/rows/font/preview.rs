//! A live sample of the face in the chooser. The row owns the selection and
//! the layout renderer supplies face resolution. Only changed shaping inputs
//! rebuild a paragraph; hovering a control leaves both sample lines cached.

use crate::{
    layout::fonts as layout_fonts,
    localization::Label,
    ui::settings_table::{bindings::font::FontBinding, tr},
};
use livesplit_core::{
    Lang, TimeSpan,
    rendering::FontKind,
    timing::formatter::{Accuracy, Regular, TimeFormatter},
};
use livesplit_gui::{
    AccessibilityBuilder, FontContext, GuiResult,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    accesskit::{Node, NodeId, Role},
    graphics::{
        Canvas, Color, Rect,
        text::{LayoutFonts, Paragraph, ParagraphBuilder, ParagraphStyle, TextAlign},
    },
    theme::Appearance,
    widgets::{Event, Measure, Update, Widget},
};

// The fixed preview height keeps the controls under the pointer while switching
// families with different ascents. Sizes are logical points.
const HEIGHT: f32 = 76.0;
const LABEL_SIZE: f32 = 18.0;
const TIME_SIZE: f32 = 32.0;

pub struct FontPreview {
    model: FontBinding,
    label: &'static str,
    sample: &'static str,
    time: String,
    color: Color,
    bounds: Rect,
    shaped: Option<Sample>,
}

struct Sample {
    fonts: LayoutFonts,
    width: f32,
    indices: Option<[Option<usize>; 4]>,
    paragraph: Paragraph,
}

impl FontPreview {
    pub fn new(model: FontBinding, appearance: Appearance, lang: Lang) -> Self {
        // Use the timer's own decimal separator, even when it differs from
        // the language of the operating system.
        let time = Regular::with_accuracy(Accuracy::Hundredths)
            .format(TimeSpan::from_milliseconds(83_450.0), lang)
            .to_string();
        Self {
            model,
            label: tr(Label::FontPreview, lang),
            sample: tr(Label::BestSegment, lang),
            time,
            color: appearance.text_color(),
            bounds: Rect::new_empty(),
            shaped: None,
        }
    }

    fn sample(&mut self, fonts: &FontContext) -> &Paragraph {
        let width = self.bounds.width();
        let indices = self.model.selection_key();
        if self
            .shaped
            .as_ref()
            .is_some_and(|s| !s.fonts.matches(fonts) || s.width != width || s.indices != indices)
        {
            self.shaped = None;
        }

        &self
            .shaped
            .get_or_insert_with(|| {
                let font = self.model.selected_font();
                let mut style = ParagraphStyle::new();
                style.set_text_align(TextAlign::Center);
                let collection = fonts.collection();
                let mut builder = ParagraphBuilder::new(&style, collection.clone());
                for (kind, size, text) in [
                    (FontKind::Text, LABEL_SIZE, self.sample),
                    (FontKind::Times, TIME_SIZE, self.time.as_str()),
                ] {
                    let mut run = layout_fonts::text_style(font.as_ref(), kind);
                    run.set_font_size(size).set_color(self.color);
                    builder.push_style(&run);
                    layout_fonts::DigitSpacing::measure(kind, &run, &collection)
                        .add_text(&mut builder, text);
                    if matches!(kind, FontKind::Text) {
                        builder.add_text("\n");
                    }
                    builder.pop();
                }
                let mut paragraph = builder.build();
                paragraph.layout(width);
                Sample {
                    fonts: LayoutFonts::new(fonts),
                    width,
                    indices,
                    paragraph,
                }
            })
            .paragraph
    }
}

impl<M> Widget<M> for FontPreview {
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

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, _: bool) -> GuiResult<()> {
        let bounds = self.bounds;
        let sample = self.sample(fonts);
        canvas.save();
        canvas.clip_rect(bounds, true);
        sample.paint(
            canvas,
            (bounds.left, bounds.center_y() - sample.height() * 0.5),
        );
        canvas.restore();
        Ok(())
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        if is_accessible_rect(self.bounds) {
            let mut node = Node::new(Role::Label);
            node.set_bounds(rect_to_accesskit(self.bounds));
            node.set_label(self.label);
            node.set_value(format!("{} {}", self.sample, self.time));
            nodes.push(builder.push_node(path, node, Vec::new()));
        }
    }
}
