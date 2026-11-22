//! Cached selection rectangles over existing shaped paragraphs.
//! Only a changed selection or shape asks the paragraph for boxes. Steady painting reads
//! retained rectangles and never re-parses, re-shapes or clones document content.
//! Focus and collapsed selection positions are navigation/accessibility anchors,
//! not editable fields: ordinary selectable content never paints an insertion caret.

use crate::{
    graphics::{
        Canvas, Paint as SkPaint, Point, Rect,
        text::{RectHeightStyle, RectWidthStyle},
    },
    text::boundaries::utf8_to_utf16,
    widgets::{
        MarkdownStyle,
        content::markdown::{selection::BlockSelection, shape::Shape},
    },
};
use std::{ops::Range, rc::Rc};

#[derive(Default)]
pub(crate) struct Paint {
    shape: Option<Rc<Shape>>,
    range: Range<usize>,
    rects: Vec<Rect>,
}

impl Paint {
    pub fn contains(&self, offset: usize) -> bool {
        self.range.contains(&offset)
    }

    pub fn draw(
        &mut self,
        canvas: &Canvas,
        shape: &Rc<Shape>,
        block: usize,
        selection: &BlockSelection,
        origin: Point,
        style: &MarkdownStyle,
    ) {
        let text = selection.index.body(block);
        let selected = selection.view.selection.get();
        let range = selected.range_in(block, text.len());

        if self.range != range
            || !self
                .shape
                .as_ref()
                .is_some_and(|cached| Rc::ptr_eq(cached, shape))
        {
            self.rects.clear();

            if !range.is_empty() {
                self.rects.extend(
                    shape
                        .paragraph
                        .get_rects_for_range(
                            utf8_to_utf16(text, range.start)..utf8_to_utf16(text, range.end),
                            RectHeightStyle::Max,
                            RectWidthStyle::Tight,
                        )
                        .into_iter()
                        .map(|text_box| text_box.rect),
                );
            }

            self.range = range;
            self.shape = Some(shape.clone());
        }

        let mut paint = SkPaint::default();

        // A context menu changes native activation, not logical selection
        // ownership. Keep its highlight fully active; true blur paints none.
        if !selection.view.focused.get() {
            return;
        }

        paint.set_color(if selection.view.window_active.get() {
            style.selection
        } else {
            style.unfocused_selection
        });

        for rect in &self.rects {
            canvas.draw_rect(rect.with_offset(origin), &paint);
        }
    }
}
