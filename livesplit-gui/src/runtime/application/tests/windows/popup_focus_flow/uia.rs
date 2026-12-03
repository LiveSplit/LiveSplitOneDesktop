//! Reads the isolated color picker's focused text field through Windows UI
//! Automation. The UI thread must keep pumping while the client queries the tree.

use crate::runtime::application::tests::windows::popup_focus_flow::{
    FOCUS_TIMEOUT, OBSERVATION_INTERVAL,
};
use std::{
    io::{self, BufRead, BufReader},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Instant,
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, HWND},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize, SAFEARRAY,
        },
        System::Ole::SafeArrayGetElement,
        UI::Accessibility::*,
    },
    core::{self as win, BSTR, Interface, Ref, implement},
};

/// Scripted edits enter the production runner. Windows delivers both the
/// pattern queries and the notifications across the actual UIA client boundary.
pub(crate) enum Step {
    Start,
    Update,
    Commit,
    Restart,
    Finished,
}

pub(crate) const MARK: &str = "あ";
pub(crate) const UPDATED: &str = "青🟢";
pub(crate) const COMMIT: &str = "#00FF00";

const CLIENT: &str =
    "runtime::application::tests::windows::popup_focus_flow::uia::composition_client";
const HANDLE: &str = "LIVESPLIT_UIA_TEST_HWND";

/// Keep the process handle in the window fixture. If a timeout closes the
/// window while a client is blocked in UIA, teardown can still reap that child.
pub(crate) struct Observer {
    child: Child,
    steps: Receiver<io::Result<Step>>,
}

impl Observer {
    pub(crate) fn poll(&mut self) -> io::Result<Option<Step>> {
        match self.steps.try_recv() {
            Ok(step) => step.map(Some),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(mpsc::TryRecvError::Disconnected) => match self.child.try_wait()? {
                None => Ok(None),
                Some(status) if status.success() => Ok(Some(Step::Finished)),
                Some(status) => Err(io::Error::other(format!("UIA client {status}"))),
            },
        }
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        if let Ok(Some(_)) = self.child.try_wait() {
            return;
        }
        if let Err(e) = self
            .child
            .kill()
            .and_then(|()| self.child.wait().map(|_| ()))
        {
            eprintln!("Failed to reap the UIA test client: {e}");
        }
    }
}

pub(crate) fn observe_field(hwnd: windows_sys::Win32::Foundation::HWND) -> io::Result<Observer> {
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
    let (send, steps) = mpsc::channel();
    // Use a real out-of-process client. A provider and AT sharing one UIA core
    // also share global event registration and in-process delivery paths.
    let child = Command::new(std::env::current_exe()?)
        .args([
            CLIENT,
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(HANDLE, (hwnd as usize).to_string())
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::piped())
        .spawn()?;
    let mut observer = Observer { child, steps };
    let pipe = observer
        .child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("missing UIA client output"))?;
    thread::Builder::new().spawn(move || {
        // The harness can prefix the first line with its test name. Only
        // explicit protocol lines request edits; diagnostics go to the log.
        for line in BufReader::new(pipe).lines() {
            let step = match line {
                Ok(line) => match line.rsplit_once("[uia-step] ").map(|(_, step)| step) {
                    Some("start") => Step::Start,
                    Some("update") => Step::Update,
                    Some("commit") => Step::Commit,
                    Some("restart") => Step::Restart,
                    _ => continue,
                },
                Err(error) => {
                    let _ = send.send(Err(error));
                    break;
                }
            };
            if send.send(Ok(step)).is_err() {
                break;
            }
        }
    })?;
    Ok(observer)
}

#[test]
#[ignore = "UI Automation client launched by the Windows popup integration test"]
fn composition_client() -> win::Result<()> {
    // A broad --ignored test filter can select this helper directly. Only the
    // parent fixture has an HWND for the client and owns its window's lifetime.
    let Some(handle) = std::env::var_os(HANDLE) else {
        eprintln!("Skipping the UIA client outside its parent popup test");
        return Ok(());
    };
    let hwnd = handle
        .to_str()
        .ok_or_else(|| failed("invalid UIA test HWND"))?
        .parse::<usize>()
        .map_err(|e| failed(e.to_string()))?;
    // SAFETY: This test thread owns its COM apartment; all client interfaces
    // drop before the successful CoInitializeEx is balanced on this thread.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
    let result = focused_edit_control(HWND(hwnd as _));
    // SAFETY: No interfaces escape focused_edit_control.
    unsafe { CoUninitialize() };
    result
}

fn focused_edit_control(hwnd: HWND) -> windows::core::Result<()> {
    // SAFETY: The caller initialized COM. All interfaces remain on this worker.
    unsafe {
        let client: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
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
                    return observe_composition(&client, &element, &popup);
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

#[derive(Debug, PartialEq)]
enum Event {
    Text,
    Edit(TextEditChangeType, String),
}

#[implement(IUIAutomationTextEditTextChangedEventHandler)]
struct Listener(TextEditChangeType, mpsc::Sender<Event>);

impl IUIAutomationTextEditTextChangedEventHandler_Impl for Listener_Impl {
    fn HandleTextEditTextChangedEvent(
        &self,
        _: Ref<IUIAutomationElement>,
        kind: TextEditChangeType,
        strings: *const SAFEARRAY,
    ) -> win::Result<()> {
        if kind != self.0 {
            return Ok(());
        }
        let mut text = BSTR::new();
        // SAFETY: UIA lends a SAFEARRAY(BSTR) for the duration of this callback.
        // SafeArrayGetElement validates the index and gives us an owned copy.
        unsafe { SafeArrayGetElement(strings, &0, std::ptr::from_mut(&mut text).cast()) }?;
        let _ = self.1.send(Event::Edit(kind, text.to_string()));
        Ok(())
    }
}

#[implement(IUIAutomationEventHandler)]
struct TextListener(mpsc::Sender<Event>);

impl IUIAutomationEventHandler_Impl for TextListener_Impl {
    fn HandleAutomationEvent(
        &self,
        _: Ref<IUIAutomationElement>,
        id: UIA_EVENT_ID,
    ) -> win::Result<()> {
        if id == UIA_Text_TextChangedEventId {
            let _ = self.0.send(Event::Text);
        }
        Ok(())
    }
}

fn failed(why: impl AsRef<str>) -> win::Error {
    win::Error::new(E_FAIL, why.as_ref())
}

fn observe_composition(
    client: &IUIAutomation,
    element: &IUIAutomationElement,
    popup: &IUIAutomationElement,
) -> win::Result<()> {
    let (send, events) = mpsc::channel();
    let provisional: IUIAutomationTextEditTextChangedEventHandler =
        Listener(TextEditChangeType_Composition, send.clone()).into();
    let finalized: IUIAutomationTextEditTextChangedEventHandler =
        Listener(TextEditChangeType_CompositionFinalized, send.clone()).into();
    let ordinary: IUIAutomationEventHandler = TextListener(send).into();
    let newer: IUIAutomation3 = client.cast()?;
    // SAFETY: This COM worker keeps the field, handlers and client alive across
    // all edits. The UI thread pumps messages independently, including cleanup.
    unsafe {
        let pattern: IUIAutomationTextEditPattern =
            element.GetCurrentPatternAs(UIA_TextEditPatternId)?;
        let document: IUIAutomationTextPattern = element.GetCurrentPatternAs(UIA_TextPatternId)?;
        check_inactive(&pattern)?;
        newer.AddTextEditTextChangedEventHandler(
            element,
            TreeScope_Element,
            TextEditChangeType_Composition,
            None,
            &provisional,
        )?;
        newer.AddTextEditTextChangedEventHandler(
            element,
            TreeScope_Element,
            TextEditChangeType_CompositionFinalized,
            None,
            &finalized,
        )?;
        client.AddAutomationEventHandler(
            UIA_Text_TextChangedEventId,
            element,
            TreeScope_Element,
            None,
            &ordinary,
        )?;
        let result = (|| {
            for (step, mark) in [("start", MARK), ("update", UPDATED)] {
                println!("[uia-step] {step}");
                expect_event(
                    &events,
                    Event::Edit(TextEditChangeType_Composition, mark.into()),
                )?;
                for range in [
                    pattern.GetActiveComposition()?,
                    pattern.GetConversionTarget()?,
                ] {
                    let actual = range.GetText(-1)?.to_string();
                    if actual != mark
                        || !client
                            .CompareElements(&range.GetEnclosingElement()?, element)?
                            .as_bool()
                    {
                        return Err(failed(format!(
                            "wrong composition range or owner: {actual:?}, expected {mark:?}"
                        )));
                    }
                }
                // Text arrives before the next paint. Keep the same COM
                // pattern while the field publishes its measured visual line.
                let deadline = Instant::now() + FOCUS_TIMEOUT;
                loop {
                    let lines = document.GetVisibleRanges()?;
                    if lines.Length()? == 1 && lines.GetElement(0)?.GetText(-1)? == mark {
                        break;
                    }
                    if Instant::now() >= deadline {
                        return Err(failed(format!("no painted UIA line for {mark:?}")));
                    }
                    thread::sleep(OBSERVATION_INTERVAL);
                }
            }
            println!("[uia-step] commit");
            expect_event(&events, Event::Text)?;
            check_inactive(&pattern)?;
            if document.DocumentRange()?.GetText(-1)? != COMMIT {
                return Err(failed("committed document did not replace the selection"));
            }
            if let Ok(extra) = events.try_recv() {
                return Err(failed(format!("duplicate commit notification: {extra:?}")));
            }
            println!("[uia-step] restart");
            expect_event(
                &events,
                Event::Edit(TextEditChangeType_Composition, MARK.into()),
            )?;
            if pattern.GetActiveComposition()?.GetText(-1)? != MARK {
                return Err(failed("second composition did not start"));
            }
            // IMEs may consume Tab during composition. Move focus through the
            // real UIA action path to a non-text control in this same popup.
            let elements = popup.FindAll(TreeScope_Descendants, &client.CreateTrueCondition()?)?;
            let mut slider = None;
            for index in 0..elements.Length()? {
                let item = elements.GetElement(index)?;
                if item.CurrentControlType()? == UIA_SliderControlTypeId {
                    slider = Some(item);
                    break;
                }
            }
            slider
                .ok_or_else(|| failed("missing picker slider"))?
                .SetFocus()?;
            let deadline = Instant::now() + FOCUS_TIMEOUT;
            while element.CurrentHasKeyboardFocus()?.as_bool() {
                if Instant::now() >= deadline {
                    return Err(failed("picker field retained focus"));
                }
                thread::sleep(OBSERVATION_INTERVAL);
            }
            check_inactive(&pattern)?;
            // The color editor can normalize an invalid draft on blur. Text
            // changes after focus leaves belong to that independent edit.
            Ok(())
        })();
        let cleanup = client.RemoveAllEventHandlers();
        result.and(cleanup)
    }
}

fn expect_event(events: &Receiver<Event>, expected: Event) -> win::Result<()> {
    let actual = events
        .recv_timeout(FOCUS_TIMEOUT)
        .map_err(|e| failed(format!("waiting for {expected:?}: {e}")))?;
    if actual != expected {
        return Err(failed(format!(
            "expected {expected:?}, received {actual:?}"
        )));
    }
    Ok(())
}

fn check_inactive(pattern: &IUIAutomationTextEditPattern) -> win::Result<()> {
    // The Rust projection treats a successful null result as an error. Read
    // the ABI directly to distinguish it from a disconnected provider.
    let vtable = Interface::vtable(pattern);
    for query in [vtable.GetActiveComposition, vtable.GetConversionTarget] {
        let mut out = std::ptr::null_mut();
        // SAFETY: The interface is live and each call writes one interface slot.
        unsafe { query(pattern.as_raw(), &mut out) }.ok()?;
        if !out.is_null() {
            // SAFETY: Successful non-null out parameters transfer a reference.
            drop(unsafe { IUIAutomationTextRange::from_raw(out) });
            return Err(failed("inactive field still returned a composition range"));
        }
    }
    Ok(())
}
