//! The Win32 UI Automation provider, including nonactivating popup windows.
//! The runner supplies full semantic trees on the UI thread. COM callers use
//! published snapshots and send actions back through the runner's request sink.

mod array;
mod context;
mod element;
mod events;
mod patterns;
mod range;
#[cfg(test)]
mod tests;
mod text;
mod text_attributes;

use crate::{
    GuiResult,
    accessibility::{Composition, DocumentOptions},
    diagnostics,
    platform::{
        accessibility::{Request, RequestSink, WindowAdapter},
        windowing::win32::NativeWindow,
    },
};
use accesskit::{Node, Role, TreeId, TreeInfo, TreeUpdate};
use context::Context;
use std::{
    cell::{Cell, OnceCell},
    rc::{Rc, Weak},
    sync::Arc,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::{
        Accessibility::{
            self as uia, AutomationIdentifierType_Property, ControlType_Property_GUID,
            IRawElementProviderSimple, UiaLookupId, UiaReturnRawElementProvider,
        },
        WindowsAndMessaging::{
            OBJID_CLIENT, WM_ENTERMENULOOP, WM_ENTERSIZEMOVE, WM_EXITMENULOOP, WM_EXITSIZEMOVE,
            WM_GETOBJECT,
        },
    },
};

pub(crate) type Adapter = Rc<Provider>;

pub(crate) struct Provider {
    hwnd: HWND,
    requests: RequestSink,
    // UIA can call back into WM_GETOBJECT while a notification is being
    // raised. The provider is installed before activation wakes the runner.
    context: OnceCell<Arc<Context>>,
    focused: Cell<bool>,
    system_loops: Cell<u32>,
}

impl WindowAdapter for Adapter {
    // UIA clients move between text and controls via TextChild and RangeFromChild.
    const DOCUMENT: DocumentOptions = DocumentOptions {
        embedded_controls: true,
        marked_text: true,
        masked_text: true,
    };

    fn attach(window: &NativeWindow, requests: RequestSink) -> GuiResult<Self> {
        // SAFETY: Both identifier constants are SDK values. Initializing UIA
        // before WM_GETOBJECT prevents reentrant initialization of its core.
        unsafe {
            UiaLookupId(
                AutomationIdentifierType_Property,
                &ControlType_Property_GUID,
            )
        };
        let provider = Rc::new(Provider {
            hwnd: HWND(window.hwnd()),
            requests,
            context: OnceCell::new(),
            focused: Cell::new(false),
            system_loops: Cell::new(0),
        });
        window.attach_accessibility(Rc::downgrade(&provider));
        Ok(provider)
    }

    fn publish(&mut self, tree: TreeUpdate, composition: Option<Composition>) {
        if let Some(context) = self.context.get() {
            context.publish(tree, composition);
        }
    }

    fn set_focus(&mut self, focused: bool) {
        self.focused.set(focused);
        self.publish_focus();
    }

    // The host HWND supplies the physical screen origin at query time.
    fn sync_window_bounds(&mut self, _window: &NativeWindow) {}
}

impl Provider {
    fn has_focus(&self) -> bool {
        self.focused.get() && self.system_loops.get() == 0
    }

    fn publish_focus(&self) {
        if let Some(context) = self.context.get() {
            context.set_focus(self.has_focus());
        }
    }

    fn root(&self) -> IRawElementProviderSimple {
        let activate = self.context.get().is_none();
        let context = self.context.get_or_init(|| {
            let id = crate::accessibility::ROOT_NODE_ID;
            let placeholder = TreeUpdate {
                nodes: vec![(id, Node::new(Role::Window))],
                tree: Some(TreeInfo::new(id)),
                tree_id: TreeId::ROOT,
                focus: id,
            };
            Context::new(
                self.hwnd,
                self.requests.clone(),
                placeholder,
                self.has_focus(),
                true,
            )
        });
        if activate {
            (self.requests)(Request::Active(true));
        }
        context.root()
    }

    pub(crate) fn window_message(
        slot: &OnceCell<Weak<Self>>,
        message: u32,
        wparam: usize,
        lparam: isize,
    ) -> Option<isize> {
        match message {
            // Match the native adapter's MSAA-to-UIA bridge as well as native
            // UIA requests. Windows also uses nonnegative object IDs when
            // retrieving providers through the accessibility infrastructure.
            WM_GETOBJECT
                if lparam as i32 >= 0
                    || matches!(lparam as i32, uia::UiaRootObjectId | OBJID_CLIENT_VALUE) =>
            {
                let provider = slot.get()?.upgrade()?;
                let root = provider.root();
                // SAFETY: The provider is owned through this call. The native
                // procedure owns the HWND and original message parameters.
                Some(
                    unsafe {
                        UiaReturnRawElementProvider(
                            provider.hwnd,
                            WPARAM(wparam),
                            LPARAM(lparam),
                            &root,
                        )
                    }
                    .0,
                )
            }
            WM_ENTERMENULOOP | WM_ENTERSIZEMOVE | WM_EXITMENULOOP | WM_EXITSIZEMOVE => {
                let provider = slot.get()?.upgrade()?;
                let depth = provider.system_loops.get();
                provider.system_loops.set(
                    if matches!(message, WM_ENTERMENULOOP | WM_ENTERSIZEMOVE) {
                        depth.saturating_add(1)
                    } else {
                        depth.saturating_sub(1)
                    },
                );
                provider.publish_focus();
                None
            }
            _ => None,
        }
    }
}

impl Drop for Provider {
    fn drop(&mut self) {
        if self.context.get().is_some() {
            // SAFETY: The runner drops the adapter before destroying its HWND.
            // UIA interprets three zero arguments as detaching this window's
            // provider, releasing its cached COM references before HWND reuse.
            unsafe { UiaReturnRawElementProvider(self.hwnd, WPARAM(0), LPARAM(0), None) };
        }
    }
}

const OBJID_CLIENT_VALUE: i32 = OBJID_CLIENT.0;

fn report(result: windows::core::Result<()>) {
    if let Err(error) = result {
        diagnostics::report(format_args!(
            "[accessibility] UI Automation notification failed: {error}"
        ));
    }
}
