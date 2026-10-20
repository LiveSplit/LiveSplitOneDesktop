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

use std::{
    cell::RefCell,
    error, fmt as std_fmt,
    fmt::{Display, Formatter},
    rc::{Rc, Weak},
};

use crate::{FontContext, theme::AppearanceHandle};
use winit::window::WindowId;

use crate::{
    popup_runtime::{PopupSourceId, PopupWindow},
    widgets::{ColorPickerPopupRequest, DropdownPopupRequest, PopupMenuPopupRequest},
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
}

impl PopupCommandQueue {
    /// Create an independent queue before application/widget construction, then
    /// move it into run_application after supplying producer clones to content.
    pub fn new() -> Self {
        Self {
            pending: Rc::new(RefCell::new(Vec::new())),
        }
    }

    /// Return a weak UI-thread publisher. Retaining it never keeps this consumer
    /// or its pending payloads alive, and it cannot be redirected to another queue.
    pub fn producer(&self) -> PopupCommandProducer {
        PopupCommandProducer {
            pending: Rc::downgrade(&self.pending),
        }
    }

    pub(crate) fn drain(&self) -> Vec<PopupCommand> {
        // Detach before returning: constructing or dropping prepared content may
        // publish more work, which belongs to the next snapshot without reentry
        // into this borrow. Keep the existing Vec allocation/take behavior.
        self.pending.take()
    }
}

impl Default for PopupCommandQueue {
    fn default() -> Self {
        Self::new()
    }
}

/// Cloneable UI-thread publication without consumer ownership. Prepared content
/// can retain this handle: a strong one would allow a queue/content reference
/// cycle. Only the short publication operation upgrades the weak reference.
#[derive(Clone)]
pub struct PopupCommandProducer {
    pending: Weak<RefCell<Vec<PopupCommand>>>,
}

/// Publication could not retain pending storage because its consumer was dropped.
#[derive(Debug, PartialEq, Eq)]
pub struct PopupQueueClosed;

impl error::Error for PopupQueueClosed {}

impl Display for PopupQueueClosed {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std_fmt::Result {
        formatter.write_str("the popup command consumer has closed")
    }
}

impl PopupCommandProducer {
    /// Queue already-prepared content, or release it if the consumer has closed.
    /// No content callback runs while pending storage is borrowed.
    pub(crate) fn request_popup_open(&self, popup: PopupWindow) -> Result<(), PopupQueueClosed> {
        self.publish(PopupCommand::Open {
            popup: PopupOpen::Prepared(Box::new(popup)),
        })
    }

    /// Capture dropdown data now; font-dependent preparation stays at drain.
    pub(crate) fn request_dropdown_open(
        &self,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: DropdownPopupRequest,
    ) -> Result<(), PopupQueueClosed> {
        self.publish(PopupCommand::Open {
            popup: PopupOpen::Dropdown {
                source_id,
                owner_window_id,
                request: Box::new(request),
            },
        })
    }

    /// Capture menu data and this producer so deferred construction and descendant
    /// requests cannot acquire another queue from ambient UI-thread state.
    pub(crate) fn request_menu_open(
        &self,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: PopupMenuPopupRequest,
    ) -> Result<(), PopupQueueClosed> {
        self.publish(PopupCommand::Open {
            popup: PopupOpen::Menu {
                source_id,
                owner_window_id,
                request: Box::new(request),
                // Deferred construction must retain its originating queue even
                // if another runtime processes events on this same UI thread.
                producer: self.clone(),
            },
        })
    }

    /// Prepare the controller/clipboard here and capture this producer for nested
    /// context menus, before queueing the complete owned content.
    pub(crate) fn request_color_picker_open(
        &self,
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: ColorPickerPopupRequest,
    ) -> Result<(), PopupQueueClosed> {
        // Controller/clipboard initialization belongs to the publication site,
        // before the prepared payload is queued, rather than to runtime drain.
        self.request_popup_open(PopupWindow::color_picker(
            source_id,
            owner_window_id,
            request,
            self.clone(),
        ))
    }

    /// Capture source identity for ordered teardown at the consumer's next drain.
    /// A dropped consumer returns PopupQueueClosed. Publication invokes no native
    /// operation or callback and does not wake the loop; callers publish during
    /// event handling or use their originating wake handle for queued external work.
    pub fn request_popup_close(&self, source_id: &PopupSourceId) -> Result<(), PopupQueueClosed> {
        self.publish(PopupCommand::Close {
            source_id: source_id.clone(),
        })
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

pub(crate) enum PopupCommand {
    Open { popup: PopupOpen },
    Close { source_id: PopupSourceId },
}

// Only font-dependent content waits for runtime construction. Other content can
// own controllers/clipboard resources whose initialization belongs to the caller.
// Each variant owns one box, keeping allocation bounded to the same open effect.
pub(crate) enum PopupOpen {
    Prepared(Box<PopupWindow>),
    Dropdown {
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: Box<DropdownPopupRequest>,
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
            ),
        }
    }
}
