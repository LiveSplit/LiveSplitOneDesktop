//! Owns one disclosure header's optional context menu. Callers build entries
//! at opening time. Each opening owns its action map so a late selection cannot
//! act on a rebuilt header. The section itself owns focus and expansion.

use crate::{
    PopupResult, PopupValue, Window,
    graphics::Rect,
    widgets::{
        ContextMenuTrigger, OverlayProducer, PopupMenuActionMap, PopupMenuEntry, PopupMenuHandle,
        overlays::{anchored::AnchoredPopup, popup_menu::geometry::COMPACT_MENU_WIDTH},
    },
};
use std::time::Instant;

/// A selection either sets the disclosure state or delivers a caller-owned command.
pub enum DisclosureAction<M> {
    SetExpanded(bool),
    Message(M),
}

type Actions<M> = PopupMenuActionMap<DisclosureAction<M>>;
type Entries<M> = dyn Fn(bool, &mut Actions<M>) -> Vec<PopupMenuEntry>;

pub(crate) struct DisclosureMenu<M> {
    popups: OverlayProducer,
    entries: Box<Entries<M>>,
    opening: Option<(AnchoredPopup, Actions<M>)>,
    pub(crate) pending: Option<Instant>,
}

impl<M> DisclosureMenu<M> {
    pub(crate) fn new(
        popups: &OverlayProducer,
        entries: impl Fn(bool, &mut Actions<M>) -> Vec<PopupMenuEntry> + 'static,
    ) -> Self {
        Self {
            popups: popups.clone(),
            entries: Box::new(entries),
            opening: None,
            pending: None,
        }
    }

    pub(crate) fn open(
        &mut self,
        window: &Window,
        trigger: ContextMenuTrigger,
        bounds: Rect,
        expanded: bool,
    ) -> bool {
        self.pending = None;
        let mut actions = Actions::new();
        let menu = PopupMenuHandle::new((self.entries)(expanded, &mut actions));
        let mut anchor = AnchoredPopup::observed(&self.popups);
        if anchor.open(bounds, |source, popups| {
            menu.open_overlay_context_menu(window, source, trigger, COMPACT_MENU_WIDTH, popups)
        }) {
            self.opening = Some((anchor, actions));
            true
        } else {
            false
        }
    }

    pub(crate) fn layout(&mut self, bounds: Rect) {
        if let Some((anchor, _)) = &mut self.opening {
            anchor.layout(bounds);
            if !anchor.requested() {
                self.opening = None;
            }
        }
    }

    pub(crate) fn visible(&self) -> bool {
        self.opening
            .as_ref()
            .is_some_and(|(anchor, _)| anchor.expanded())
    }

    pub(crate) fn finish(&mut self, result: &PopupResult) -> Option<DisclosureAction<M>> {
        let (anchor, _) = self.opening.as_ref()?;
        let PopupValue::Menu(id) = result.for_source(&anchor.source)? else {
            return None;
        };
        self.opening.take()?.1.into_action(id)
    }
}
