//! On-demand system clipboard access for rich selections and portable text editing.
//! The existing arboard backends own CF_HTML, NSPasteboard and Linux MIME offers.
//! Writers stay alive with their UI owner for X11/Wayland selection ownership;
//! construction and ordinary frames never touch the user's clipboard.

use crate::diagnostics;
use arboard::Clipboard;
use std::{cell::RefCell, rc::Rc};

pub(crate) trait RichText {
    fn write(&mut self, plain: &str, html: Option<&str>) -> bool;
}

/// One application's rich clipboard lifetime. Keep an owning clone outside
/// individual views so Linux clipboard ownership survives tab/window rebuilds.
/// Initialization is lazy and all clones are confined to the originating UI thread.
#[derive(Clone)]
pub struct RichClipboard(Rc<RefCell<Box<dyn RichText>>>);

impl Default for RichClipboard {
    fn default() -> Self {
        Self(Rc::new(RefCell::new(Box::new(System::default()))))
    }
}

impl RichClipboard {
    pub(crate) fn write(&self, plain: &str, html: &str) -> bool {
        self.0.borrow_mut().write(plain, Some(html))
    }

    /// Publish just the destination text, including on native-editing platforms.
    pub(crate) fn write_plain(&self, plain: &str) -> bool {
        self.0.borrow_mut().write(plain, None)
    }

    #[cfg(test)]
    pub(crate) fn with_writer(writer: impl RichText + 'static) -> Self {
        Self(Rc::new(RefCell::new(Box::new(writer))))
    }
}

/// Keep a clone on the UI thread for as long as copied text should be available.
#[derive(Clone, Default)]
pub struct TextClipboard {
    // Native fields manage their own edits, but explicit copy buttons use
    // this lazy connection on every platform.
    system: Rc<RefCell<System>>,
}

impl TextClipboard {
    pub(crate) fn set_text(&self, text: String) -> bool {
        let mut system = self.system.borrow_mut();
        let Some(clipboard) = system.connect() else {
            return false;
        };

        clipboard
            .set_text(text)
            .inspect_err(|error| {
                diagnostics::report(format_args!("Cannot copy text to clipboard: {error}"))
            })
            .is_ok()
    }

    #[cfg(not(native_text))]
    pub(crate) fn get_text(&self) -> Option<String> {
        match self.system.borrow_mut().connect()?.get_text() {
            Ok(text) => Some(text),
            // Another application may have copied an image or nothing at all.
            Err(arboard::Error::ContentNotAvailable) => None,
            Err(error) => {
                diagnostics::report(format_args!("Cannot read text from clipboard: {error}"));
                None
            }
        }
    }

    #[cfg(all(test, not(native_text)))]
    pub(crate) fn is_connected(&self) -> bool {
        self.system.borrow().native.is_some()
    }
}

/// Keep a successful connection alive with its owner. A failed open leaves
/// the slot empty so the next clipboard operation can try the service again.
#[derive(Default)]
struct System {
    native: Option<Clipboard>,
}

impl System {
    fn connect(&mut self) -> Option<&mut Clipboard> {
        open_on_demand(&mut self.native, Clipboard::new)
            .inspect_err(|error| {
                diagnostics::report(format_args!("Cannot initialize clipboard: {error}"))
            })
            .ok()
    }
}

// Only successful opens acquire ownership. Keeping the factory separate also
// lets windowless tests exercise a temporarily unavailable desktop service.
fn open_on_demand<T, E>(
    slot: &mut Option<T>,
    open: impl FnOnce() -> Result<T, E>,
) -> Result<&mut T, E> {
    match slot {
        Some(service) => Ok(service),
        empty @ None => Ok(empty.insert(open()?)),
    }
}

impl RichText for System {
    fn write(&mut self, plain: &str, html: Option<&str>) -> bool {
        let Some(clipboard) = self.connect() else {
            return false;
        };
        if let Some(html) = html {
            match clipboard.set_html(html, Some(plain)) {
                Ok(()) => return true,
                Err(error) => diagnostics::report(format_args!(
                    "Cannot publish HTML clipboard content; trying plain text: {error}"
                )),
            }
        }
        clipboard
            .set_text(plain)
            .inspect_err(|error| {
                diagnostics::report(format_args!("Cannot copy text to clipboard: {error}"));
            })
            .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::open_on_demand;

    #[test]
    fn failed_clipboard_opens_are_retried_and_a_successful_connection_is_reused() {
        let mut slot = None;
        assert_eq!(
            open_on_demand(&mut slot, || Err("unavailable")),
            Err("unavailable")
        );
        let value = open_on_demand(&mut slot, || Ok::<_, &str>(String::new())).unwrap();
        value.push_str("selection");
        let retained = open_on_demand(&mut slot, || -> Result<String, &str> {
            panic!("the connection is already open")
        });
        assert_eq!(retained.unwrap(), "selection");
    }
}
