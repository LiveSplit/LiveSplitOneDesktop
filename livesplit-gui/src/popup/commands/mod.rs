//! Owned deferred popup-command storage and UI-thread producer lifetimes.
//!
//! Callers publish open/close requests and the runner drains them at its existing
//! event boundaries. Font-dependent requests prepare content with the consumer's
//! supplied manager and appearance reader; native execution and windows belong
//! to the runner. Captured request styling remains separate from live inputs.
//! Each queue has one consumer owner and non-owning producers supplied explicitly
//! to publishers. Create the queue before constructing application content.
//! Menu requests retain their originating producer through deferred construction,
//! and prepared pickers capture it before publication for nested context menus.
//! Publishing and draining must remain on the same UI thread.
//!
//! Popup timing travels with these explicitly injected endpoints: the runtime
//! publishes its cached system tooltip delay, and existing/future controls read
//! it without a queue borrow or native query. Timing owns no pending payloads and
//! remains readable after consumer drop, so it cannot create a content cycle.

use crate::{
    FontContext, Window, WindowId,
    appearance::theme::AppearanceHandle,
    graphics::Rect,
    host::window::anchor::RectAnchor,
    popup::{ColorPickerPopup, PopupContent, PopupWindow},
    widgets::{
        ColorPickerPopupRequest, DropdownPopupRequest, OverlayProducer, PopupMenuPopupRequest,
        TooltipPopupRequest,
        controls::text_input::suggestion_request::SuggestionRequest,
        overlays::{
            requests::{OverlayRequestSink, PopupQueueClosed},
            source::PopupSourceId,
        },
    },
};
#[cfg(not(native_text))]
use crate::{
    popup::content::text_input_context_menu::TextInputContextMenuPopup,
    widgets::overlays::text_menu::TextInputContextMenuPopupRequest,
};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};

#[cfg(test)]
mod tests;

/// The only persistent strong owner of pending UI-thread work. Consumer drop
/// releases pending payloads; retained producers cannot keep them alive. The
/// reference-count allocation remains until the final weak producer is released.
///
/// ```
/// use livesplit_gui::{PopupCommandQueue, PopupQueueClosed, PopupSourceId};
/// let commands = PopupCommandQueue::new();
/// let producer = commands.producer();
/// let source = PopupSourceId::new();
/// producer.request_popup_close(&source)?;
/// drop(commands);
/// assert!(producer.request_popup_close(&source).is_err());
/// # Ok::<(), PopupQueueClosed>(())
/// ```
///
/// Both endpoints are confined to their originating UI thread:
///
/// ```compile_fail
/// use livesplit_gui::PopupCommandQueue;
/// fn require_send<T: Send>(_: T) {}
/// require_send(PopupCommandQueue::new().producer());
/// ```
pub struct PopupCommandQueue {
    pending: Rc<RefCell<Vec<PopupCommand>>>,
    tooltip_delay: Rc<Cell<Duration>>,
}

impl PopupCommandQueue {
    pub(crate) fn with_tooltip_delay(delay: Duration) -> Self {
        Self {
            pending: Rc::new(RefCell::new(Vec::new())),
            // Construction is windowless and hermetic. The runtime replaces
            // this backend fallback before any native window or popup opens.
            tooltip_delay: Rc::new(Cell::new(delay)),
        }
    }

    /// Return a weak UI-thread publisher. Retaining it never keeps this consumer
    /// or its pending payloads alive, and it cannot be redirected to another queue.
    pub fn producer(&self) -> PopupCommandProducer {
        PopupCommandProducer {
            pending: Rc::downgrade(&self.pending),
            overlay: OverlayProducer::new(
                Rc::downgrade(&self.pending) as Weak<dyn OverlayRequestSink>,
                self.tooltip_delay.clone(),
            ),
        }
    }

    pub(crate) fn drain(&self) -> Vec<PopupCommand> {
        // Detach before returning: constructing or dropping prepared content may
        // publish more work, which belongs to the next snapshot without reentry
        // into this borrow. Keep the existing Vec allocation/take behavior.
        self.pending.take()
    }

    /// Simulate selecting an enabled row from a single queued menu. Windowless
    /// tests exercise the real opener and result routing without a native popup.
    #[cfg(any(test, feature = "test-support"))]
    pub fn select_menu_item_for_test(&self, label: &str) -> Option<crate::PopupResult> {
        use crate::{PopupResult, PopupValue, widgets::PopupMenuEntry};

        let mut menus = self
            .drain()
            .into_iter()
            .filter_map(|command| match command {
                PopupCommand::Open {
                    popup:
                        PopupOpen::Menu {
                            source_id, request, ..
                        },
                } => Some((source_id, request)),
                _ => None,
            });
        let (source, request) = menus.next()?;
        if menus.next().is_some() {
            return None;
        }
        request.entries.iter().find_map(|entry| match entry {
            PopupMenuEntry::Action {
                id,
                label: caption,
                enabled: true,
                ..
            } if caption == label => Some(PopupResult::new(source.clone(), PopupValue::Menu(*id))),
            _ => None,
        })
    }

    /// Publish outside native callbacks. Deadlines resolve the current value
    /// from the original hover instant; changing timing needs no UI rebuild.
    pub(crate) fn set_tooltip_delay(&self, delay: Duration) {
        self.tooltip_delay.set(delay);
    }
}

/// Cloneable UI-thread publication without consumer ownership. Prepared content
/// can retain this handle: a strong one would allow a queue/content reference
/// cycle. Only the short publication operation upgrades the weak reference.
#[derive(Clone)]
pub struct PopupCommandProducer {
    pending: Weak<RefCell<Vec<PopupCommand>>>,
    overlay: OverlayProducer,
}

impl AsRef<OverlayProducer> for PopupCommandProducer {
    fn as_ref(&self) -> &OverlayProducer {
        &self.overlay
    }
}

impl std::ops::Deref for PopupCommandProducer {
    type Target = OverlayProducer;

    fn deref(&self) -> &OverlayProducer {
        &self.overlay
    }
}

impl PopupCommandProducer {
    pub(crate) fn pick_screen_color(
        &self,
        owner: WindowId,
        source: PopupSourceId,
    ) -> Result<(), PopupQueueClosed> {
        self.publish(PopupCommand::PickScreenColor { owner, source })
    }

    /// Ask the runtime to close the popup owned by this source. A dropped queue
    /// reports closure immediately without retaining a window or its content.
    pub fn request_popup_close(&self, source_id: &PopupSourceId) -> Result<(), PopupQueueClosed> {
        self.overlay.request_popup_close(source_id)
    }

    /// Queue already-prepared content, or release it if the consumer has closed.
    /// No content callback runs while pending storage is borrowed.
    pub(crate) fn request_popup_open(&self, popup: PopupWindow) -> Result<(), PopupQueueClosed> {
        self.publish(PopupCommand::Open {
            popup: PopupOpen::Prepared(Box::new(popup)),
        })
    }

    /// Open an editor around its trigger rectangle in owner-local coordinates.
    /// Native placement, dismissal, child lifetimes and result delivery use
    /// the same hierarchy as built-in controls. The radius is in logical pixels.
    pub(crate) fn open_custom(
        &self,
        source: PopupSourceId,
        owner: &Window,
        button: Rect,
        border_radius: f32,
        content: impl PopupContent + 'static,
    ) -> Result<(), PopupQueueClosed> {
        let anchor = RectAnchor::editor(
            button,
            owner.surface_screen_position(),
            owner.scale_factor(),
        );
        self.request_popup_open(PopupWindow::custom(
            source,
            owner.id(),
            anchor,
            border_radius,
            content,
        ))
    }

    /// A closed consumer rejects and releases the supplied payload. Successful
    /// publication retains it until drain or consumer drop; it invokes no callbacks.
    fn publish(&self, command: PopupCommand) -> Result<(), PopupQueueClosed> {
        let Some(pending) = self.pending.upgrade() else {
            return Err(PopupQueueClosed);
        };

        pending.borrow_mut().push(command);
        Ok(())
    }
}

impl OverlayRequestSink for RefCell<Vec<PopupCommand>> {
    fn dropdown(
        &self,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: DropdownPopupRequest,
    ) {
        let popup = PopupOpen::Dropdown {
            source_id,
            owner_window_id,
            request: Box::new(request),
        };
        self.borrow_mut().push(PopupCommand::Open { popup });
    }

    fn suggestions(
        &self,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: SuggestionRequest,
    ) {
        let popup = PopupOpen::Suggestions {
            source_id,
            owner_window_id,
            request: Box::new(request),
        };
        self.borrow_mut().push(PopupCommand::Open { popup });
    }

    fn menu(
        self: Rc<Self>,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: PopupMenuPopupRequest,
        producer: &OverlayProducer,
    ) {
        let producer = PopupCommandProducer {
            pending: Rc::downgrade(&self),
            overlay: producer.clone(),
        };
        let popup = PopupOpen::Menu {
            source_id,
            owner_window_id,
            request: Box::new(request),
            producer,
        };
        self.borrow_mut().push(PopupCommand::Open { popup });
    }

    fn color(
        self: Rc<Self>,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        anchor: RectAnchor,
        border_radius: f32,
        request: ColorPickerPopupRequest,
        producer: &OverlayProducer,
    ) {
        let producer = PopupCommandProducer {
            pending: Rc::downgrade(&self),
            overlay: producer.clone(),
        };
        let popup = PopupOpen::Prepared(Box::new(PopupWindow::custom(
            source_id,
            owner_window_id,
            anchor,
            border_radius,
            ColorPickerPopup::new(request, producer),
        )));
        self.borrow_mut().push(PopupCommand::Open { popup });
    }

    fn tooltip(
        &self,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: TooltipPopupRequest,
    ) {
        let popup = PopupOpen::Prepared(Box::new(PopupWindow::tooltip(
            source_id,
            owner_window_id,
            request,
        )));
        self.borrow_mut().push(PopupCommand::Open { popup });
    }

    #[cfg(not(native_text))]
    fn text_menu(
        &self,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: TextInputContextMenuPopupRequest,
    ) {
        let popup = PopupOpen::Prepared(Box::new(PopupWindow::text_input_context_menu(
            source_id,
            owner_window_id,
            TextInputContextMenuPopup::new(request),
        )));
        self.borrow_mut().push(PopupCommand::Open { popup });
    }

    fn close(&self, source_id: PopupSourceId) {
        self.borrow_mut().push(PopupCommand::Close { source_id });
    }
}

pub(crate) enum PopupCommand {
    PickScreenColor {
        owner: WindowId,
        source: PopupSourceId,
    },
    Open {
        popup: PopupOpen,
    },
    Close {
        source_id: PopupSourceId,
    },
}

// Only font-dependent content waits for runtime construction. Other content can
// capture their initial editing state and producer at publication.
// Each variant owns one box, keeping allocation bounded to the same open effect.
pub(crate) enum PopupOpen {
    Prepared(Box<PopupWindow>),
    Dropdown {
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: Box<DropdownPopupRequest>,
    },
    Suggestions {
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: Box<SuggestionRequest>,
    },
    Menu {
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: Box<PopupMenuPopupRequest>,
        producer: PopupCommandProducer,
    },
}

impl PopupOpen {
    /// Resolve using this consumer's fonts and appearance before inspecting geometry.
    /// The queue borrow has ended, so content construction cannot reenter its borrow.
    pub(crate) fn into_popup(
        self,
        fonts: &FontContext,
        appearance: &AppearanceHandle,
        wheel_glides: bool,
    ) -> PopupWindow {
        match self {
            Self::Prepared(popup) => *popup,
            Self::Dropdown {
                source_id,
                owner_window_id,
                request,
            } => PopupWindow::dropdown(
                source_id,
                owner_window_id,
                *request,
                Some(fonts.clone()),
                appearance.clone(),
            ),
            Self::Suggestions {
                source_id,
                owner_window_id,
                request,
            } => PopupWindow::suggestions(
                source_id,
                owner_window_id,
                request.into_dropdown(appearance, wheel_glides),
                Some(fonts.clone()),
                appearance.clone(),
            ),
            Self::Menu {
                source_id,
                owner_window_id,
                request,
                producer,
            } => PopupWindow::menu(
                source_id,
                owner_window_id,
                *request,
                Some(fonts.clone()),
                appearance.clone(),
                producer,
                wheel_glides,
            ),
        }
    }
}
