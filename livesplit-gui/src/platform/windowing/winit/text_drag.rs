//! Plain-text drag sessions for winit windows. The native loop owns the grab,
//! clipboard formats and operation feedback. Editable controls own insertion
//! and undo. A read-only selection can only be copied.

use crate::{
    TextDragImage, TextDragOrigin, TextDragSource, TextDrop, TextDropOperation, diagnostics,
    graphics::Point,
    platform::windowing::{
        EventHandler, NativeWindowOps, TextDragEvent,
        winit::{EventLoop, NativeWindow, window::window_id},
    },
};
use dpi::{LogicalSize, PhysicalPosition};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::Cell, rc::Rc};
use winit::{
    data_transfer::{DataTransferId, DataTransferSendBuilder, TypeHint},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, AsyncRequestSerial, DndAction, DragIcon},
    icon::RgbaIcon,
    window::WindowId,
};

pub(crate) struct Request {
    selection: Selection,
    image: Option<TextDragImage>,
}

enum Selection {
    ReadOnly(String),
    Editable(Rc<TextDragOrigin>),
}

impl TextDragSource for NativeWindow {
    fn threshold(&self) -> LogicalSize<f32> {
        // Blink's mouse selection hysteresis, in logical pixels. AppKit owns
        // gesture interpretation for its actual NSTextViews.
        let distance = match self.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::AppKit(_)) => 3.0,
            _ => 4.0,
        };
        LogicalSize::new(distance, distance)
    }

    fn image_scale(&self) -> f64 {
        // Winit uses each icon pixel as a surface unit on Wayland and an
        // AppKit point on macOS. X11 positions its drag window in real pixels.
        match self.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)) => self.scale_factor(),
            _ => 1.0,
        }
    }

    fn start(&self, text: String, image: Option<TextDragImage>) {
        self.queue_drag(Request {
            selection: Selection::ReadOnly(text),
            image,
        });
    }

    fn start_editable(&self, origin: Rc<TextDragOrigin>, image: Option<TextDragImage>) {
        self.queue_drag(Request {
            selection: Selection::Editable(origin),
            image,
        });
    }
}

fn drag_icon(image: TextDragImage) -> Option<DragIcon> {
    let size = image.size();
    let hotspot = image.hotspot();
    let mut pixels = image.into_pixels();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let icon = RgbaIcon::new(pixels, size.width as u32, size.height as u32).ok()?;
    Some(DragIcon {
        icon: icon.into(),
        offset_x: -hotspot.x,
        offset_y: -hotspot.y,
    })
}

#[derive(Default)]
pub(crate) struct Transfers {
    outgoing: Option<(DataTransferId, WindowId, Option<Rc<TextDragOrigin>>)>,
    incoming: Option<Offer>,
}

enum Payload {
    Fetching(AsyncRequestSerial),
    External(String),
    Local(Rc<TextDragOrigin>),
}

impl Payload {
    fn text(&self) -> Option<&str> {
        match self {
            Self::Fetching(_) => None,
            Self::External(text) => Some(text),
            Self::Local(origin) => Some(origin.text()),
        }
    }

    fn origin(&self) -> Option<&Rc<TextDragOrigin>> {
        match self {
            Self::Local(origin) => Some(origin),
            _ => None,
        }
    }
}

struct Offer {
    id: DataTransferId,
    window: WindowId,
    position: Option<PhysicalPosition<f64>>,
    action: Option<DndAction>,
    payload: Payload,
    accepted: bool,
}

impl Offer {
    fn dispatch(
        &self,
        handler: &mut impl EventHandler,
        native: &dyn ActiveEventLoop,
        insert: bool,
    ) -> bool {
        let Some(text) = self.payload.text() else {
            return false;
        };
        let Some(position) = self.position else {
            return false;
        };
        let window = window_id(self.window);
        let Some(owner) = handler.native_window(window) else {
            return false;
        };
        let position = position.to_logical::<f32>(owner.scale_factor());
        let origin = self.payload.origin();
        let operation = match self.action {
            Some(DndAction::Copy) => TextDropOperation::Copy,
            Some(DndAction::Move) => TextDropOperation::Move,
            None if origin.is_some() => TextDropOperation::Move,
            None => TextDropOperation::Copy,
            _ => return false,
        };
        let caret = Cell::new(None);
        handler.text_drag_target(
            EventLoop::from_winit(native),
            window,
            TextDragEvent::At(TextDrop {
                position: Point::new(position.x, position.y),
                operation,
                origin,
                text: insert.then_some(text),
                caret: &caret,
            }),
        );
        caret.get().is_some()
    }

    fn hover(&mut self, handler: &mut impl EventHandler, native: &dyn ActiveEventLoop) {
        let accepted = self.dispatch(handler, native, false);
        if accepted != self.accepted {
            // The compositor chooses the operation using its native modifier
            // policy. Prefer move only for a known editable source.
            let actions: &[_] = if !accepted {
                &[]
            } else if self.payload.origin().is_some() {
                &[DndAction::Move, DndAction::Copy]
            } else {
                &[DndAction::Copy, DndAction::Move]
            };
            match native.set_valid_dnd_actions(self.id, actions) {
                Ok(()) => self.accepted = accepted,
                Err(error) => {
                    diagnostics::report(format_args!("Cannot update text drop actions: {error}"))
                }
            }
        }
    }
}

impl Transfers {
    pub(crate) fn start(
        &mut self,
        native: &dyn ActiveEventLoop,
        window: WindowId,
        request: Request,
    ) {
        let (text, origin) = match request.selection {
            Selection::Editable(origin) => (origin.text().to_owned(), Some(origin)),
            Selection::ReadOnly(text) => (text, None),
        };
        let data = DataTransferSendBuilder::new(text)
            .with_type(TypeHint::Plaintext, |text, _| Some(text.clone()))
            .build();
        let actions: &[_] = if origin.is_some() {
            &[DndAction::Copy, DndAction::Move]
        } else {
            &[DndAction::Copy]
        };
        match native.start_drag(window, data, actions, request.image.and_then(drag_icon)) {
            Ok(id) => self.outgoing = Some((id, window, origin)),
            Err(error) => diagnostics::report(format_args!("Cannot start text drag: {error}")),
        }
    }

    pub(crate) fn receive(
        &mut self,
        handler: &mut impl EventHandler,
        native: &dyn ActiveEventLoop,
        window: WindowId,
        event: &WindowEvent,
    ) -> bool {
        let event_loop = EventLoop::from_winit(native);
        match event {
            WindowEvent::DragEntered { id, position } => {
                if let Some(previous) = self.incoming.take() {
                    handler.text_drag_target(
                        event_loop,
                        window_id(previous.window),
                        TextDragEvent::Leave,
                    );
                }
                let payload = if let Some((_, source, Some(origin))) = &self.outgoing
                    && *source == window
                {
                    Payload::Local(origin.clone())
                } else {
                    if !native
                        .data_transfer(*id)
                        .is_ok_and(|offer| offer.has_type(&TypeHint::Plaintext))
                    {
                        return true;
                    }
                    // Wayland offers can expire on release. Fetch on enter,
                    // and only advertise acceptance after the bytes arrive.
                    match native.fetch_data_transfer(*id, &TypeHint::Plaintext) {
                        Ok(serial) => Payload::Fetching(serial),
                        Err(error) => {
                            diagnostics::report(format_args!("Cannot fetch dragged text: {error}"));
                            return true;
                        }
                    }
                };
                let mut offer = Offer {
                    id: *id,
                    window,
                    position: *position,
                    action: None,
                    payload,
                    accepted: false,
                };
                offer.hover(handler, native);
                self.incoming = Some(offer);
            }
            WindowEvent::DragPosition {
                id,
                position,
                proposed_action,
            } => {
                if let Some(offer) = self.offer(window, *id) {
                    offer.position = Some(*position);
                    offer.action = *proposed_action;
                    offer.hover(handler, native);
                }
            }
            WindowEvent::DataTransferReceived { id, serial, value } => {
                // Some backends broadcast completion. The fetch serial and
                // transfer identity prevent stale data from editing a new field.
                if let Some(offer) = &mut self.incoming
                    && offer.id == *id
                    && matches!(offer.payload, Payload::Fetching(expected) if expected == *serial)
                {
                    match value.try_as_string() {
                        Ok(text) => {
                            offer.payload = Payload::External(text);
                            offer.hover(handler, native);
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => (),
                        Err(error) => {
                            diagnostics::report(format_args!("Cannot read dragged text: {error}"))
                        }
                    }
                }
            }
            WindowEvent::DragDropped {
                id,
                proposed_action,
            } => {
                if let Some(offer) = self.offer(window, *id) {
                    offer.action = proposed_action.or(offer.action);
                    if (!offer.accepted || !offer.dispatch(handler, native, true))
                        && let Err(error) = native.set_valid_dnd_actions(*id, &[])
                    {
                        diagnostics::report(format_args!("Cannot reject text drop: {error}"));
                    }
                    self.incoming = None;
                    handler.text_drag_target(event_loop, window_id(window), TextDragEvent::Leave);
                }
            }
            WindowEvent::DragLeft { id } => {
                if self.offer(window, *id).is_some() {
                    self.incoming = None;
                    handler.text_drag_target(event_loop, window_id(window), TextDragEvent::Leave);
                }
            }
            WindowEvent::OutgoingDragDropped { id, .. }
            | WindowEvent::OutgoingDragCanceled { id } => {
                if self
                    .outgoing
                    .as_ref()
                    .is_some_and(|(active, _, _)| *active == *id)
                {
                    self.outgoing = None;
                }
            }
            WindowEvent::Destroyed => {
                if self
                    .incoming
                    .as_ref()
                    .is_some_and(|offer| offer.window == window)
                {
                    self.incoming = None;
                }
                if self
                    .outgoing
                    .as_ref()
                    .is_some_and(|(_, source, _)| *source == window)
                {
                    self.outgoing = None;
                }
                return false;
            }
            _ => return false,
        }
        true
    }

    fn offer(&mut self, window: WindowId, id: DataTransferId) -> Option<&mut Offer> {
        self.incoming
            .as_mut()
            .filter(|offer| offer.window == window && offer.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dpi::PhysicalSize;

    #[test]
    fn icon_keeps_straight_alpha_and_anchors_the_grabbed_pixel() {
        let image = TextDragImage::new(
            PhysicalSize::new(2, 1),
            PhysicalPosition::new(1, 0),
            vec![0, 0, 0, 0, 20, 40, 80, 191],
        )
        .unwrap();
        let icon = drag_icon(image).unwrap();
        assert_eq!((icon.offset_x, icon.offset_y), (-1, 0));
        assert_eq!(
            icon.icon.cast_ref::<RgbaIcon>().unwrap().buffer(),
            &[0, 0, 0, 0, 80, 40, 20, 191]
        );
    }
}
