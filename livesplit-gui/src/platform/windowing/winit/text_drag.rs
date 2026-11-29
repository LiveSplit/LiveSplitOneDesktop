//! Winit drag sessions export selected text and import text or a local file.
//! Widgets decide which offered data they accept at the current pointer position.
//! File imports always negotiate a copy so the source keeps the original.

use crate::{
    FileDrop, TextDragImage, TextDragOrigin, TextDragSource, TextDrop, TextDropOperation,
    diagnostics,
    graphics::Point,
    platform::windowing::{
        DragEvent, EventHandler, NativeWindowOps,
        winit::{EventLoop, NativeWindow, window::window_id},
    },
};
use dpi::{LogicalSize, PhysicalPosition};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::Cell, io, path::PathBuf, rc::Rc};
use url::Url;
use winit::{
    data_transfer::{DataTransferId, DataTransferSendBuilder, TypeHint, TypedData},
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
    Fetching(AsyncRequestSerial, TypeHint),
    File(PathBuf),
    Unsupported,
    External(String),
    Local(Rc<TextDragOrigin>),
}

impl Payload {
    fn external(native: &dyn ActiveEventLoop, id: DataTransferId) -> Self {
        let offer = match native.data_transfer(id) {
            Ok(offer) => offer,
            Err(error) => {
                diagnostics::report(format_args!("Cannot inspect drag offer: {error}"));
                return Self::Unsupported;
            }
        };
        // File managers often advertise the path as plain text too. Once we
        // recognize a file, only file targets should take part in negotiation.
        for kind in [TypeHint::UriList, TypeHint::Plaintext] {
            if offer.has_type(&kind) {
                return Self::fetch(native, id, kind);
            }
        }
        Self::Unsupported
    }

    fn fetch(native: &dyn ActiveEventLoop, id: DataTransferId, kind: TypeHint) -> Self {
        // A Wayland offer can expire on release. Fetch the representation on
        // entry; image contents stay on disk until a widget accepts the drop.
        match native.fetch_data_transfer(id, &kind) {
            Ok(serial) => Self::Fetching(serial, kind),
            Err(error) => {
                diagnostics::report(format_args!("Cannot fetch drag offer: {error}"));
                Self::Unsupported
            }
        }
    }

    fn received(
        native: &dyn ActiveEventLoop,
        id: DataTransferId,
        kind: &TypeHint,
        value: &dyn TypedData,
    ) -> io::Result<Self> {
        if kind != &TypeHint::UriList {
            return value.try_as_string().map(Self::External);
        }
        Ok(match uri_offer(&value.try_as_uris()?) {
            UriOffer::File(path) => Self::File(path),
            // A browser link can still be inserted into a text field.
            UriOffer::Link
                if native
                    .data_transfer(id)
                    .is_ok_and(|offer| offer.has_type(&TypeHint::Plaintext)) =>
            {
                Self::fetch(native, id, TypeHint::Plaintext)
            }
            _ => Self::Unsupported,
        })
    }

    fn text(&self) -> Option<&str> {
        match self {
            Self::Fetching(..) | Self::File(_) | Self::Unsupported => None,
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

enum UriOffer {
    File(PathBuf),
    Link,
    Unsupported,
}

/// Exactly one local file can replace one image. A multi-file selection must
/// never fall through to a text field just because its source also offers text.
fn uri_offer(uris: &[String]) -> UriOffer {
    let mut items = uris
        .iter()
        .filter(|uri| !uri.is_empty() && !uri.starts_with('#'));
    let Some(uri) = items.next() else {
        return UriOffer::Unsupported;
    };
    let Ok(url) = Url::parse(uri) else {
        return UriOffer::Unsupported;
    };
    if url.scheme() == "file" {
        if items.next().is_some() {
            return UriOffer::Unsupported;
        }
        url.to_file_path()
            .map_or(UriOffer::Unsupported, UriOffer::File)
    } else if items.all(|uri| Url::parse(uri).is_ok_and(|url| url.scheme() != "file")) {
        UriOffer::Link
    } else {
        UriOffer::Unsupported
    }
}

struct Offer {
    id: DataTransferId,
    window: WindowId,
    position: Option<PhysicalPosition<f64>>,
    action: Option<DndAction>,
    payload: Payload,
    // The native default may allow drops before a widget has claimed one.
    accepted: Option<bool>,
}

impl Offer {
    fn dispatch(
        &self,
        handler: &mut impl EventHandler,
        native: &dyn ActiveEventLoop,
        insert: bool,
    ) -> bool {
        let Some(position) = self.position else {
            return false;
        };
        let window = window_id(self.window);
        let Some(owner) = handler.native_window(window) else {
            return false;
        };
        let position = position.to_logical::<f32>(owner.scale_factor());
        if let Payload::File(path) = &self.payload {
            if insert && self.action.is_some_and(|action| action != DndAction::Copy) {
                return false;
            }
            let target = Cell::new(None);
            handler.drag_target(
                EventLoop::from_winit(native),
                window,
                DragEvent::File(FileDrop::new(
                    Point::new(position.x, position.y),
                    path,
                    insert,
                    &target,
                )),
            );
            return target.get().is_some();
        }
        let Some(text) = self.payload.text() else {
            return false;
        };
        let origin = self.payload.origin();
        let operation = match self.action {
            Some(DndAction::Copy) => TextDropOperation::Copy,
            Some(DndAction::Move) => TextDropOperation::Move,
            None if origin.is_some() => TextDropOperation::Move,
            None => TextDropOperation::Copy,
            _ => return false,
        };
        let caret = Cell::new(None);
        handler.drag_target(
            EventLoop::from_winit(native),
            window,
            DragEvent::Text(TextDrop {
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
        if Some(accepted) != self.accepted {
            // The compositor chooses the operation using its native modifier
            // policy. Prefer move only for a known editable source.
            let actions: &[_] = if !accepted {
                &[]
            } else if matches!(self.payload, Payload::File(_)) {
                &[DndAction::Copy]
            } else if self.payload.origin().is_some() {
                &[DndAction::Move, DndAction::Copy]
            } else {
                &[DndAction::Copy, DndAction::Move]
            };
            match native.set_valid_dnd_actions(self.id, actions) {
                Ok(()) => self.accepted = Some(accepted),
                Err(error) => {
                    diagnostics::report(format_args!("Cannot update drop actions: {error}"))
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
                    handler.drag_target(event_loop, window_id(previous.window), DragEvent::Leave);
                }
                let payload = if let Some((_, source, Some(origin))) = &self.outgoing
                    && *source == window
                {
                    Payload::Local(origin.clone())
                } else {
                    Payload::external(native, *id)
                };
                let mut offer = Offer {
                    id: *id,
                    window,
                    position: *position,
                    action: None,
                    payload,
                    accepted: None,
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
                    && let Payload::Fetching(expected, kind) = &offer.payload
                    && *expected == *serial
                {
                    match Payload::received(native, *id, kind, value.as_ref()) {
                        Ok(payload) => {
                            offer.payload = payload;
                            offer.hover(handler, native);
                        }
                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => (),
                        Err(error) => {
                            diagnostics::report(format_args!("Cannot read drag offer: {error}"))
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
                    if (offer.accepted != Some(true) || !offer.dispatch(handler, native, true))
                        && let Err(error) = native.set_valid_dnd_actions(*id, &[])
                    {
                        diagnostics::report(format_args!("Cannot reject drop: {error}"));
                    }
                    self.incoming = None;
                    handler.drag_target(event_loop, window_id(window), DragEvent::Leave);
                }
            }
            WindowEvent::DragLeft { id } => {
                if self.offer(window, *id).is_some() {
                    self.incoming = None;
                    handler.drag_target(event_loop, window_id(window), DragEvent::Leave);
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
    fn uri_offers_preserve_local_names_and_distinguish_links_from_multiple_files() {
        let file = "file:///tmp/a%20b%23c.png".to_owned();
        assert!(
            matches!(uri_offer(&["# comment".into(), file.clone()]), UriOffer::File(path)
            if path == std::path::Path::new("/tmp/a b#c.png"))
        );
        assert!(matches!(
            uri_offer(&["https://example.com/a.png".into()]),
            UriOffer::Link
        ));
        let link = "https://example.com/image.png".to_owned();
        assert!(matches!(
            uri_offer(&[link.clone(), link.clone()]),
            UriOffer::Link
        ));
        for invalid in [
            vec![link, file.clone()],
            vec![],
            vec![file.clone(), file],
            vec!["file://remote/tmp/a.png".into()],
        ] {
            assert!(matches!(uri_offer(&invalid), UriOffer::Unsupported));
        }
    }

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
