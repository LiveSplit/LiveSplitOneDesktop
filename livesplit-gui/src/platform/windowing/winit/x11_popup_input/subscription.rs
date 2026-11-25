//! Scope an XInput2 button-press selection to the lifetime of interactive
//! popups. A right-click can open a menu while another X11 client retains
//! keyboard focus. In that case winit's focused-client device events stop.
//! Winit owns dispatch; this code only changes the selection on its connection.

use crate::{GuiResult, diagnostics};
use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use std::ptr::NonNull;
use winit::event_loop::{ActiveEventLoop, OwnedDisplayHandle};
use x11_dl::xlib_xcb::Xlib_xcb;
use x11rb::{
    connection::Connection,
    protocol::xinput::{ConnectionExt, Device, DeviceId, DeviceType, EventMask, XIEventMask},
    xcb_ffi::XCBConnection,
};

pub(crate) enum State {
    Idle,
    Listening { _selection: Box<Selection> },
    // Retry on the next opening. A failed connection must not generate an
    // error and another server round trip on every frame of the same popup.
    Unavailable,
}

impl State {
    pub(crate) fn update(&mut self, needed: bool, event_loop: &dyn ActiveEventLoop) {
        match (&*self, needed) {
            (Self::Idle, true) => {
                *self = match Selection::open(event_loop.owned_display_handle()) {
                    Ok(selection) => Self::Listening {
                        _selection: Box::new(selection),
                    },
                    Err(error) => {
                        diagnostics::report(format_args!(
                            "Cannot observe X11 popup dismissal: {error}"
                        ));
                        Self::Unavailable
                    }
                };
            }
            (Self::Listening { .. } | Self::Unavailable, false) => *self = Self::Idle,
            _ => {}
        }
    }
}

pub(crate) struct Selection {
    connection: XCBConnection,
    // Field order keeps the borrowed XCB connection alive through Drop.
    _display: OwnedDisplayHandle,
    root: u32,
    previous: Vec<EventMask>,
}

impl Selection {
    fn open(display: OwnedDisplayHandle) -> GuiResult<Self> {
        let (connection, screen) = match display.display_handle()?.as_raw() {
            RawDisplayHandle::Xlib(raw) => {
                let xlib = Xlib_xcb::open()?;
                let display = raw.display.ok_or("missing Xlib display")?;
                // SAFETY: The owned display keeps the Xlib Display alive on
                // this UI thread. XGetXCBConnection borrows its connection.
                let pointer = unsafe { (xlib.XGetXCBConnection)(display.as_ptr().cast()) };
                (
                    NonNull::new(pointer).ok_or("missing XCB connection")?,
                    raw.screen,
                )
            }
            RawDisplayHandle::Xcb(raw) => {
                (raw.connection.ok_or("missing XCB connection")?, raw.screen)
            }
            _ => return Err("expected an X11 display".into()),
        };
        // SAFETY: The wrapper never disconnects or consumes events. The owning
        // display outlives it on every return path and in the stored selection.
        let connection =
            unsafe { XCBConnection::from_raw_xcb_connection(connection.as_ptr(), false) }?;
        let root = connection
            .setup()
            .roots
            .get(usize::try_from(screen)?)
            .ok_or("missing X11 screen")?
            .root;

        // Winit changes the AllMasterDevices mask whenever keyboard focus
        // changes. Select on the individual master pointers instead: the X
        // server combines the masks and emits each press once. Only button
        // presses are needed; motion and keyboard subscriptions stay as-is.
        let devices = connection.xinput_xi_query_device(Device::ALL_MASTER)?;
        let selected = connection.xinput_xi_get_selected_events(root)?;
        let devices = devices.reply()?;
        let pointers = devices
            .infos
            .iter()
            .filter(|device| device.type_ == DeviceType::MASTER_POINTER)
            .map(|device| device.deviceid);
        let (previous, masks) = button_masks(pointers, selected.reply()?.masks);

        // Install the restoration guard first so a failed request also takes
        // the ordinary cleanup path.
        let selection = Self {
            connection,
            _display: display,
            root,
            previous,
        };
        if !masks.is_empty() {
            selection
                .connection
                .xinput_xi_select_events(root, &masks)?
                .check()?;
        }
        Ok(selection)
    }
}

/// Preserve unrelated per-device selections, including additional mask words.
fn button_masks(
    pointers: impl IntoIterator<Item = DeviceId>,
    mut selected: Vec<EventMask>,
) -> (Vec<EventMask>, Vec<EventMask>) {
    pointers
        .into_iter()
        .map(|deviceid| {
            let old = selected
                .iter()
                .position(|mask| mask.deviceid == deviceid)
                .map(|index| selected.swap_remove(index))
                .unwrap_or_else(|| EventMask {
                    deviceid,
                    mask: Vec::new(),
                });
            let mut mask = old.clone();
            if let Some(first) = mask.mask.first_mut() {
                *first |= XIEventMask::RAW_BUTTON_PRESS;
            } else {
                mask.mask.push(XIEventMask::RAW_BUTTON_PRESS);
            }
            (old, mask)
        })
        .unzip()
}

impl Drop for Selection {
    fn drop(&mut self) {
        // Restore each device independently: unplugging one master must not
        // leave a selection installed on the surviving pointers.
        for mask in &self.previous {
            let restore = || -> GuiResult<()> {
                self.connection
                    .xinput_xi_select_events(self.root, std::slice::from_ref(mask))?
                    .check()?;
                Ok(())
            };
            if let Err(error) = restore() {
                diagnostics::report(format_args!(
                    "Cannot restore X11 pointer selection: {error}"
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listening_only_adds_button_presses_on_the_requested_pointers() {
        let previous = EventMask {
            deviceid: 2,
            mask: vec![XIEventMask::ENTER],
        };
        let keyboard = EventMask {
            deviceid: 3,
            mask: vec![XIEventMask::KEY_PRESS],
        };
        let (restore, listen) = button_masks([2, 4], vec![previous.clone(), keyboard]);

        assert_eq!(restore[0].deviceid, previous.deviceid);
        assert_eq!(restore[0].mask, previous.mask);
        assert_eq!(restore[1].deviceid, 4);
        assert!(restore[1].mask.is_empty());
        assert_eq!(listen[0].deviceid, 2);
        assert_eq!(
            listen[0].mask,
            [XIEventMask::ENTER | XIEventMask::RAW_BUTTON_PRESS]
        );
        assert_eq!(listen[1].deviceid, 4);
        assert_eq!(listen[1].mask, [XIEventMask::RAW_BUTTON_PRESS]);
    }
}
