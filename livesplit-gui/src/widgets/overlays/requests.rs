//! Non-owning publishers for widget overlays on the UI thread.
//! Each widget receives its publisher at construction. Timing outlives the consumer,
//! while publication upgrades a weak reference only long enough to append work.
//! The consumer owns queue storage, content creation, focus and native windows.

#[cfg(not(native_text))]
use crate::widgets::overlays::text_menu::TextInputContextMenuPopupRequest;
use crate::{
    WindowId, diagnostics,
    host::window::anchor::RectAnchor,
    widgets::{
        ColorPickerPopupRequest, DropdownPopupRequest, PopupMenuPopupRequest, TooltipPopupRequest,
        controls::text_input::suggestion_request::SuggestionRequest,
        overlays::source::PopupSourceId,
    },
};
use std::{
    cell::Cell,
    error,
    fmt::{self, Display, Formatter},
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

/// UI-thread publishing capability supplied to a widget by its owning popup queue.
#[derive(Clone)]
pub struct OverlayProducer {
    sink: Weak<dyn OverlayRequestSink>,
    tooltip_delay: Rc<Cell<Duration>>,
}

/// Publication could not retain pending storage because its consumer was dropped.
#[derive(Debug, PartialEq, Eq)]
pub struct PopupQueueClosed;

impl error::Error for PopupQueueClosed {}

impl Display for PopupQueueClosed {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str("the popup command consumer has closed")
    }
}

/// Each operation accepts its capture by value. Keeping their types distinct avoids
/// allocating an intermediate envelope or reserving space for the largest request
/// on a close. Implementations prepare content before borrowing pending storage.
pub(crate) trait OverlayRequestSink {
    fn dropdown(
        &self,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: DropdownPopupRequest,
    );
    fn suggestions(
        &self,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: SuggestionRequest,
    );
    fn menu(
        self: Rc<Self>,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: PopupMenuPopupRequest,
        producer: &OverlayProducer,
    );
    fn color(
        self: Rc<Self>,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        anchor: RectAnchor,
        border_radius: f32,
        request: ColorPickerPopupRequest,
        producer: &OverlayProducer,
    );
    fn tooltip(
        &self,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: TooltipPopupRequest,
    );
    #[cfg(not(native_text))]
    fn text_menu(
        &self,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: TextInputContextMenuPopupRequest,
    );
    fn close(&self, source_id: PopupSourceId);
}

impl OverlayProducer {
    pub(crate) fn new(
        sink: Weak<dyn OverlayRequestSink>,
        tooltip_delay: Rc<Cell<Duration>>,
    ) -> Self {
        Self {
            sink,
            tooltip_delay,
        }
    }

    fn sink(&self) -> Result<Rc<dyn OverlayRequestSink>, PopupQueueClosed> {
        self.sink.upgrade().ok_or(PopupQueueClosed)
    }

    /// Read only this runtime's cached timing. This never queries the OS,
    /// borrows pending commands, or retains the command consumer.
    pub(crate) fn tooltip_delay(&self) -> Duration {
        self.tooltip_delay.get()
    }

    pub(crate) fn request_dropdown_open(
        &self,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: DropdownPopupRequest,
    ) -> Result<(), PopupQueueClosed> {
        self.sink()?.dropdown(source_id, owner_window_id, request);
        Ok(())
    }

    pub(crate) fn request_suggestions_open(
        &self,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: SuggestionRequest,
    ) -> Result<(), PopupQueueClosed> {
        self.sink()?
            .suggestions(source_id, owner_window_id, request);
        Ok(())
    }

    pub(crate) fn request_menu_open(
        &self,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: PopupMenuPopupRequest,
    ) -> Result<(), PopupQueueClosed> {
        self.sink()?.menu(source_id, owner_window_id, request, self);
        Ok(())
    }

    pub(crate) fn request_color_open(
        &self,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        anchor: RectAnchor,
        border_radius: f32,
        request: ColorPickerPopupRequest,
    ) -> Result<(), PopupQueueClosed> {
        self.sink()?.color(
            source_id,
            owner_window_id,
            anchor,
            border_radius,
            request,
            self,
        );
        Ok(())
    }

    pub(crate) fn request_tooltip_open(
        &self,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: TooltipPopupRequest,
    ) -> Result<(), PopupQueueClosed> {
        self.sink()?.tooltip(source_id, owner_window_id, request);
        Ok(())
    }

    #[cfg(not(native_text))]
    pub(crate) fn request_text_menu_open(
        &self,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: TextInputContextMenuPopupRequest,
    ) -> Result<(), PopupQueueClosed> {
        self.sink()?.text_menu(source_id, owner_window_id, request);
        Ok(())
    }

    /// Expand schedules one owner frame. Collapse can cancel that frame before
    /// the menu exists, or address the visible popup after native creation.
    /// Only the popup lifetime changes the expanded state reported to clients.
    pub(crate) fn request_expansion(
        &self,
        source: &PopupSourceId,
        pending: &mut Option<Instant>,
        expand: bool,
    ) -> bool {
        let visible = source.expanded() == Some(true);
        if expand {
            if visible || pending.is_some() {
                return false;
            }
            *pending = Some(Instant::now());
            return true;
        }

        if visible && let Err(error) = self.request_popup_close(source) {
            diagnostics::report(format_args!("Cannot close popup: {error}"));
        }
        pending.take().is_some() || visible
    }

    /// Capture source identity for ordered teardown at the consumer's next drain.
    /// A dropped consumer returns PopupQueueClosed. Publication invokes no native
    /// operation or callback and does not wake the loop; callers publish during
    /// event handling or use their originating wake handle for queued external work.
    pub fn request_popup_close(&self, source_id: &PopupSourceId) -> Result<(), PopupQueueClosed> {
        self.sink()?.close(source_id.clone());
        Ok(())
    }
}
