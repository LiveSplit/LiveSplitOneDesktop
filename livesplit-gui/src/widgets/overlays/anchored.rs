//! Tracks the bounds of an open control and closes its popup when the control
//! moves or drops. The producer belongs to the runtime supplied at construction.

use crate::{PopupSourceId, graphics::Rect, widgets::OverlayProducer};

/// The widget end of a rectangle-anchored popup. Layout supplies the same
/// owner-local bounds used to open it. This catches wheel, scrollbar, keyboard
/// and native momentum scrolling alike without observing input devices or
/// closing a list when its own contents scroll.
pub(crate) struct AnchoredPopup {
    pub(crate) source: PopupSourceId,
    commands: OverlayProducer,
    opened_at: Option<Rect>,
}

impl AnchoredPopup {
    pub(crate) fn new(source: PopupSourceId, commands: &OverlayProducer) -> Self {
        Self {
            source,
            commands: commands.clone(),
            opened_at: None,
        }
    }

    /// Record the opening only if its request was queued. All requests from
    /// this control use its stable identity, including replacements.
    pub(crate) fn open(
        &mut self,
        rect: Rect,
        publish: impl FnOnce(PopupSourceId, &OverlayProducer) -> bool,
    ) -> bool {
        let opened = publish(self.source.clone(), &self.commands);
        self.opened_at = opened.then_some(rect);
        opened
    }

    /// Observe native lifetime separately from pending requests. A close before
    /// the owner frame can cancel a pending open without ever publishing it.
    pub(crate) fn observed(commands: &OverlayProducer) -> Self {
        let source = PopupSourceId::new();
        source.observe_expansion();
        Self::new(source, commands)
    }

    pub(crate) fn expanded(&self) -> bool {
        self.source.expanded() == Some(true)
    }

    pub(crate) fn requested(&self) -> bool {
        self.opened_at.is_some()
    }

    pub(crate) fn layout(&mut self, rect: Rect) {
        if self.opened_at.is_some_and(|anchor| anchor != rect) {
            self.close();
        }
    }

    pub(crate) fn close(&mut self) -> bool {
        if !self.requested() {
            return false;
        }
        self.request_close();
        true
    }

    /// Explicit accessibility blur can also arrive after native dismissal.
    pub(crate) fn request_close(&mut self) {
        self.opened_at = None;
        // A dropped consumer has already released its entire popup hierarchy.
        let _ = self.commands.request_popup_close(&self.source);
    }
}

impl Drop for AnchoredPopup {
    fn drop(&mut self) {
        // Virtualized or rebuilt rows can disappear without another layout.
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        PopupCommandQueue,
        graphics::Rect,
        popup::PopupCommand,
        widgets::overlays::{anchored::AnchoredPopup, source::PopupSourceId},
    };

    #[test]
    fn unchanged_layout_preserves_the_popup_and_the_first_change_closes_only_its_source() {
        let queue = PopupCommandQueue::new();
        let source = PopupSourceId::new();
        let mut popup = AnchoredPopup::new(source.clone(), &queue.producer());
        let initial = Rect::from_xywh(20.0, 40.0, 100.0, 30.0);
        for changed in [
            Rect::from_xywh(19.5, 40.0, 100.0, 30.0),
            Rect::from_xywh(20.0, -80.0, 100.0, 30.0),
            Rect::from_xywh(20.0, 40.0, 120.0, 30.0),
        ] {
            assert!(popup.open(initial, |id, _| id.matches(&source)));
            popup.layout(initial);
            assert!(queue.drain().is_empty());
            popup.layout(changed);
            popup.layout(initial);
            assert!(matches!(queue.drain().as_slice(),
                [PopupCommand::Close { source_id }] if source_id.matches(&source)));
        }
    }

    #[test]
    fn removal_closes_a_requested_popup_even_without_another_layout() {
        let queue = PopupCommandQueue::new();
        let source = PopupSourceId::new();
        for opened in [false, true] {
            let mut popup = AnchoredPopup::new(source.clone(), &queue.producer());
            popup.open(Rect::from_wh(10.0, 10.0), |_, _| opened);
            drop(popup);
            let requests = queue.drain();
            if opened {
                assert!(matches!(requests.as_slice(),
                    [PopupCommand::Close { source_id }] if source_id.matches(&source)));
            } else {
                assert!(requests.is_empty());
            }
        }
    }
}
