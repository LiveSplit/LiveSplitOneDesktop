//! Explicit, lazy clipboard writers for selected rich content.
//! The existing arboard backends own CF_HTML, NSPasteboard and Linux MIME offers.
//! Writers stay alive with their UI owner for X11/Wayland selection ownership;
//! construction and ordinary frames never touch the user's clipboard.

use crate::diagnostics;
use arboard::Clipboard;
use std::{cell::RefCell, rc::Rc};

pub(crate) trait RichText {
    fn write(&mut self, plain: &str, html: &str) -> bool;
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
        self.0.borrow_mut().write(plain, html)
    }

    #[cfg(test)]
    pub(crate) fn with_writer(writer: impl RichText + 'static) -> Self {
        Self(Rc::new(RefCell::new(Box::new(writer))))
    }
}

#[derive(Default)]
struct System {
    native: Option<Clipboard>,
}

impl RichText for System {
    fn write(&mut self, plain: &str, html: &str) -> bool {
        if self.native.is_none() {
            match Clipboard::new() {
                Ok(clipboard) => self.native = Some(clipboard),
                Err(error) => {
                    diagnostics::report(format_args!(
                        "Cannot initialize rich-text clipboard: {error}"
                    ));
                    return false;
                }
            }
        }

        let Some(clipboard) = &mut self.native else {
            return false;
        };

        match clipboard.set_html(html, Some(plain)) {
            Ok(()) => true,
            Err(error) => {
                diagnostics::report(format_args!(
                    "Cannot publish HTML clipboard content; trying plain text: {error}"
                ));
                clipboard
                    .set_text(plain)
                    .inspect_err(|error| {
                        diagnostics::report(format_args!("Cannot copy selected text: {error}"));
                    })
                    .is_ok()
            }
        }
    }
}
