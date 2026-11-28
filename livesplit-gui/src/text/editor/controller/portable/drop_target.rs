//! Resolve editable drag destinations from the last painted field geometry.
//! Only the drop changes focus or history; only an acknowledged move may
//! remove the source, even if another application supplied identical text.

use crate::{
    TextDragOrigin, TextDrop,
    graphics::Rect,
    interaction::text_drag::Operation,
    text::editor::{TextInputController, TextInputField, TextInputLayout, normalize_paste_text},
};
use std::rc::Rc;

impl TextInputController {
    pub(crate) fn text_drop<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        viewport: Option<Rect>,
        drop: TextDrop<'_>,
    ) -> bool {
        if drop.accepted() || viewport.is_some_and(|rect| !rect.contains(drop.position)) {
            return false;
        }
        let Some((index, (at, mut caret))) =
            layouts
                .iter()
                .zip(&*fields)
                .enumerate()
                .find_map(|(index, (layout, field))| {
                    layout
                        .drop_caret(&field.input, drop.position)
                        .map(|hit| (index, hit))
                })
        else {
            return false;
        };
        if viewport.is_some_and(|rect| !caret.intersect(rect)) {
            return false;
        }
        let own = drop
            .origin()
            .and_then(|origin| fields[index].input.dragged_range(origin));
        if own
            .as_ref()
            .is_some_and(|range| (range.start..=range.end).contains(&at))
        {
            return false;
        }

        if let Some(text) = drop.text() {
            let input = &fields[index].input;
            let text = normalize_paste_text(text, input.is_multiline());
            if text.is_empty() {
                return false;
            }
            let moving = own.filter(|_| drop.operation() == Operation::Move);
            self.set_focused_field(fields, Some(index));
            fields[index].input.drop_text(at, &text, moving);
        }
        drop.accept(caret);
        drop.is_insertion()
    }

    pub(crate) fn finish_text_move<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        origin: &Rc<TextDragOrigin>,
    ) -> bool {
        let Some((input, range)) = fields.iter_mut().find_map(|field| {
            let range = field.input.dragged_range(origin)?;
            Some((&mut field.input, range))
        }) else {
            return false;
        };
        input.replace_range(range, "");
        true
    }
}
