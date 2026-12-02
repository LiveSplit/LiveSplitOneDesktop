//! Default keyboard navigation for the focused branch of a viewport. Children
//! receive the original key first. Explicit requests stay in the nearest pane,
//! while an unhandled key can continue outwards until a pane has room to scroll.

use crate::{
    interaction::{
        bindings::scroll,
        events::ModifiersState,
        scroll::{Request, Target},
    },
    widgets::{Event, ScrollOrigin, Update},
};

/// Modifiers arrive independently of key events and are broadcast to every pane.
pub(crate) fn fallback(event: &Event<'_>, modifiers: &mut ModifiersState) -> Option<Target> {
    match event {
        Event::ModifiersChanged(current) => {
            *modifiers = *current;
            None
        }
        Event::WindowFocused(false) => {
            *modifiers = ModifiersState::empty();
            None
        }
        Event::KeyboardInput(key) => scroll::target(key, *modifiers),
        _ => None,
    }
}

/// A viewport can directly contain another viewport or a leaf. Neither has to
/// create a Tab stop just to tell scrolling which side of its clip was pressed.
#[derive(Clone, Copy, Default)]
pub(crate) enum Press<T> {
    #[default]
    Outside,
    Chrome,
    Content(T),
}

impl<T> Press<T> {
    pub(crate) fn content(self) -> Option<T> {
        match self {
            Self::Content(child) => Some(child),
            _ => None,
        }
    }

    /// The caller scrolls this pane after its pressed child declines. Primary
    /// routing bypasses any old press, including one in a different subtree.
    pub(crate) fn route<M>(
        self,
        target: Target,
        origin: ScrollOrigin<'_>,
        child: impl FnOnce(T, Event<'_>) -> Update<M>,
    ) -> Option<Update<M>> {
        match (origin, self) {
            (ScrollOrigin::Primary, _) | (_, Self::Chrome) => Some(Update::none()),
            (_, Self::Outside) => None,
            (_, Self::Content(part)) => Some(child(part, Event::Scroll { target, origin })),
        }
    }
}

/// A child's explicit caret or scroll request owns the key even at its limit.
/// A pane supplying the default only claims it if it moves, like Blink's
/// ScrollManager::LogicalScroll. Neither rule depends on an incidental repaint.
pub(crate) fn finish<M>(
    mut update: Update<M>,
    target: Target,
    scroll: impl FnOnce(Request) -> bool,
) -> Update<M> {
    update.key_handled = update.owns_key();
    if let Some(request) = update.scroll_request.take() {
        update.needs_redraw |= scroll(request);
    } else if !update.key_handled && scroll(Request::To(target)) {
        update.needs_redraw = true;
        update.key_handled = true;
    }
    update
}

#[cfg(test)]
mod tests {
    use crate::{
        interaction::scroll::Target,
        widgets::{Update, containers::viewports::keyboard},
    };

    #[test]
    fn a_focused_action_message_owns_the_key_without_requesting_a_redraw() {
        let update = keyboard::finish(Update::with_message(42), Target::LineDown, |_| {
            panic!("a handled action cannot also scroll")
        });
        assert!(update.key_handled);
        assert!(!update.needs_redraw);
        assert_eq!(update.message, Some(42));
    }
}
