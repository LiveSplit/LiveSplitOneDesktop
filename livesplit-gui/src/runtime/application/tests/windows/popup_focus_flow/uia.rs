//! Reads the isolated color picker's focused text field through Windows UI
//! Automation. The UI thread must keep pumping while the client queries the tree.

use crate::runtime::application::tests::windows::popup_focus_flow::{
    FOCUS_TIMEOUT, OBSERVATION_INTERVAL,
};
use std::{
    sync::mpsc::{self, Receiver},
    thread,
    time::Instant,
};
use windows::Win32::{
    Foundation::HWND,
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    },
    UI::Accessibility::{
        CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_EditControlTypeId,
    },
};

pub(crate) fn observe_field(
    hwnd: windows_sys::Win32::Foundation::HWND,
) -> Receiver<Result<(), String>> {
    let (send, receive) = mpsc::channel();
    // Transfer only the fixture's HWND value. The harness keeps the popup
    // alive until the observation is returned or the fixture times out.
    let handle = hwnd as usize;
    thread::spawn(move || {
        // SAFETY: This fresh worker owns its COM apartment. UIA objects are
        // created, used and dropped on it before the successful init is balanced.
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .map_err(|e| e.to_string())
            .and_then(|()| {
                let result = focused_edit_control(HWND(handle as _));
                // SAFETY: CoInitializeEx succeeded on this thread.
                unsafe { CoUninitialize() };
                result.map_err(|e| e.to_string())
            });
        // The harness may already have timed out and released its receiver.
        let _ = send.send(result);
    });
    receive
}

fn focused_edit_control(hwnd: HWND) -> windows::core::Result<()> {
    // SAFETY: The caller initialized COM. All interfaces remain on this worker.
    unsafe {
        let client: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let popup = client.ElementFromHandle(hwnd)?;
        let all = client.CreateTrueCondition()?;
        let deadline = Instant::now() + FOCUS_TIMEOUT;
        loop {
            // The first provider query requests the initial tree asynchronously.
            // Search just the fixture popup while the runner publishes that tree.
            let elements = popup.FindAll(TreeScope_Descendants, &all)?;
            for index in 0..elements.Length()? {
                let element = elements.GetElement(index)?;
                if element.CurrentControlType()? == UIA_EditControlTypeId
                    && element.CurrentHasKeyboardFocus()?.as_bool()
                {
                    return Ok(());
                }
            }

            if Instant::now() >= deadline {
                return Err(windows::core::Error::new(
                    windows::core::HRESULT::from_win32(
                        windows_sys::Win32::Foundation::ERROR_TIMEOUT,
                    ),
                    "UI Automation did not see the focused picker field",
                ));
            }
            thread::sleep(OBSERVATION_INTERVAL);
        }
    }
}
