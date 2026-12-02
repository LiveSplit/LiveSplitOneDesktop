//! Lends a retained editor and its last painted geometry to a native text
//! client. The widget owns both and invokes the visitor once, synchronously,
//! while it can borrow its model. A stale focus or a reentrant borrow lends
//! nothing. Callers must release the borrow before dispatching native events.

use crate::{
    graphics::Rect,
    text::editor::{TextInput, TextInputLayout, editing::Token},
};

pub(crate) type Layout<'a> = Option<(&'a TextInputLayout, Option<Rect>)>;

pub(crate) trait Model {
    fn token(&self) -> Option<Token>;
    fn visit(&self, visit: &mut dyn FnMut(&mut TextInput, Layout<'_>)) -> Option<()>;
}

impl dyn Model {
    pub(crate) fn with_input<R>(
        &self,
        body: impl FnOnce(&mut TextInput, Layout<'_>) -> R,
    ) -> Option<R> {
        let mut body = Some(body);
        let mut result = None;
        self.visit(&mut |input, layout| {
            let body = body
                .take()
                .expect("a retained field lends a single editor per visit");
            result = Some(body(input, layout));
        })?;
        result
    }
}
