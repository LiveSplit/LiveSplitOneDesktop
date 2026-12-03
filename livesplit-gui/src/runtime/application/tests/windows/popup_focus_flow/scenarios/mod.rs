//! Controlled runner scenarios using real popup content, windows and shared handles.
//!
//! Exact callback assertions cover synchronous scripted dispatch only; native
//! pumping can legitimately add focus callbacks between phases. Supplied root/color
//! sources remain observable, while generated child sources stay private. Weak
//! windows prove Rust ownership release, never final HWND destruction or ID
//! generation. Every fallible check returns to the harness's normal-close cleanup.
//!
//! Scenarios deliver the windowing contract's events to the runner, as every
//! backend does after translating its native input, so they test the runner's
//! routing on whichever backend the build selects.

use crate::{
    PopupPanel, PopupUpdate, PopupValue,
    appearance::theme::Appearance,
    graphics::{Point, Rect, icons::PLUS_ICON},
    host::window::anchor::PopupAnchor,
    interaction::events::{
        ElementState, Ime, Key, KeyEvent, KeyLocation, ModifiersState, NamedKey, PhysicalKey,
    },
    platform::{
        backend::{EventLoop, NativeWindow, WeakNativeWindow},
        windowing::{EventHandler, EventLoopOps, NativeWindowOps, SurfaceRequirements},
    },
    popup::PopupClose,
    runtime::application::{
        PopupState,
        tests::{
            support::focus_app::{Effect, OWNER_KEY, TraceApp},
            windows::{helper_window, native_visible, popup_focus_flow::*, window_hwnd},
        },
    },
    widgets::{
        ColorPickerHandle, ColorPickerLabels, ColorPickerPopupRequest, ColorValue, Dropdown,
        DropdownHandle, PopupMenuButton, PopupMenuEntry, PopupMenuHandle,
        PopupMenuInitialSelection, PopupMenuPopupRequest, overlays::source::PopupSourceId,
    },
};
use dpi::PhysicalPosition;
use std::{assert_matches, mem, panic::Location, rc::Rc};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{GetActiveWindow, GetFocus},
    WindowsAndMessaging::{
        HTCLIENT, MA_NOACTIVATE, SendMessageW, WM_LBUTTONDOWN, WM_MOUSEACTIVATE,
    },
};

// Logical popup coordinates/width; physical desktop positions are only fallback
// request data. Win32 anchored placement obtains the real owner origin itself.
const POPUP_ORIGIN: Point = Point::new(5.0, 5.0);
const POPUP_WIDTH: f64 = 180.0;
const FALLBACK_POSITION: PhysicalPosition<i32> = PhysicalPosition::new(0, 0);
const FIRST_ACTION: usize = 1;
const SECOND_ACTION: usize = 2;
const RED_HEX: &str = "#FF0000";
/// Bounds scripted key presses if keyboard focus gets stuck. The picker has
/// fewer than a dozen Tab stops. Its widget tests cover their exact order.
const PICKER_TAB_LIMIT: usize = 16;
const EXTERNAL_SIZE: PhysicalSize<u32> = PhysicalSize::new(80, 60);
type Pending = (WindowId, (bool, bool, bool, bool));

mod context_menu;

pub(crate) struct MenuSession {
    root: WindowId,
    source: PopupSourceId,
    window: WeakNativeWindow,
    child: WindowId,
    child_window: WeakNativeWindow,
}

pub(crate) struct ColorSession {
    source: PopupSourceId,
    window: WeakNativeWindow,
    handle: ColorPickerHandle,
    automation: uia::Observer,
}

impl ColorSession {
    pub(crate) fn exercise_field(
        &mut self,
        runner: &mut Runner<TraceApp>,
        event_loop: &EventLoop,
    ) -> GuiResult<bool> {
        match self.automation.poll()? {
            Some(uia::Step::Finished) => Ok(true),
            Some(step) => {
                let owner = owner(runner)?;
                let event = match step {
                    uia::Step::Start => {
                        check_owner_active(runner, source_popup(runner, &self.source)?.id())?;
                        check_owner_input_context(runner, true)?;
                        route(
                            runner,
                            event_loop,
                            owner,
                            modifiers_changed(ModifiersState::CONTROL),
                        )?;
                        route(
                            runner,
                            event_loop,
                            owner,
                            keyboard(Key::Character("a".into())),
                        )?;
                        route(
                            runner,
                            event_loop,
                            owner,
                            modifiers_changed(ModifiersState::empty()),
                        )?;
                        Ime::Preedit(uia::MARK.into(), None)
                    }
                    uia::Step::Restart => Ime::Preedit(uia::MARK.into(), None),
                    uia::Step::Update => Ime::Preedit(uia::UPDATED.into(), None),
                    uia::Step::Commit => Ime::Commit(uia::COMMIT.into()),
                    uia::Step::Finished => unreachable!(),
                };
                route(runner, event_loop, owner, ime(event))?;
                Ok(false)
            }
            None => Ok(false),
        }
    }
}

pub(crate) struct ExternalSession {
    pub(crate) window: NativeWindow,
    pub(crate) popup: WeakNativeWindow,
}

/// The checks return errors instead of panicking, so the harness can still
/// clean up; they name the failing check's location themselves.
#[track_caller]
pub(crate) fn require(condition: bool, diagnostic: &str) -> GuiResult<()> {
    if condition {
        Ok(())
    } else {
        Err(io::Error::other(format!("{diagnostic} (at {})", Location::caller())).into())
    }
}

fn owner(runner: &Runner<TraceApp>) -> GuiResult<WindowId> {
    runner
        .windows
        .get(&OWNER_KEY)
        .map(|state| state.id())
        .ok_or_else(|| io::Error::other("fixture owner is missing").into())
}

fn popup(runner: &Runner<TraceApp>, id: WindowId) -> GuiResult<&PopupState> {
    runner
        .popups
        .iter()
        .find(|popup| popup.id() == id)
        .ok_or_else(|| io::Error::other(format!("fixture popup {id:?} is missing")).into())
}

fn source_popup<'a>(
    runner: &'a Runner<TraceApp>,
    source: &PopupSourceId,
) -> GuiResult<&'a PopupState> {
    runner
        .popups
        .iter()
        .find(|popup| popup.popup.source_matches(source))
        .ok_or_else(|| io::Error::other("fixture popup source is missing").into())
}

fn child(runner: &Runner<TraceApp>, parent: WindowId) -> GuiResult<&PopupState> {
    require(
        runner.popups.len() == 2,
        "expected exactly a parent and one child popup",
    )?;
    runner
        .popups
        .iter()
        .find(|popup| popup.popup.owner_window_id() == parent)
        .ok_or_else(|| io::Error::other("fixture submenu has no expected parent link").into())
}

#[track_caller]
fn callbacks(runner: &mut Runner<TraceApp>, expected: &[Effect]) -> GuiResult<()> {
    let observed = mem::take(&mut runner.app.effects);

    if observed == expected {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "owner callbacks: expected {expected:?}, observed {observed:?} (at {})",
            Location::caller()
        ))
        .into())
    }
}

#[track_caller]
fn pending(runner: &Runner<TraceApp>, expected: &[Pending]) -> GuiResult<()> {
    let observed: Vec<_> = runner
        .popups
        .pending_focus()
        .map(|(id, update)| {
            (
                *id,
                (
                    update.redraw_popup,
                    update.redraw_owner,
                    update.should_close(),
                    update.close == PopupClose::Hierarchy,
                ),
            )
        })
        .collect();

    if observed == expected {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "queued closes: expected {expected:?}, observed {observed:?} (at {})",
            Location::caller()
        ))
        .into())
    }
}

fn route(
    runner: &mut Runner<TraceApp>,
    event_loop: &EventLoop,
    id: WindowId,
    event: WindowEvent,
) -> GuiResult<()> {
    runner.window_event(event_loop, id, event);
    require(
        !event_loop.exiting(),
        "Runner exited during controlled input dispatch",
    )
}

#[track_caller]
fn keyboard(key: Key) -> WindowEvent {
    assert_matches!(
        key,
        Key::Named(_) | Key::Character(_),
        "scenarios press only named and character keys, not {key:?}"
    );

    // These local events stand in for real user presses. Backends never
    // deliver the synthetic presses some platforms generate on focus changes,
    // so these are what the runner sees for a press. No OS injection,
    // fabricated scancode or physical keyboard delivery is involved.
    WindowEvent::Keyboard(KeyEvent {
        physical_key: PhysicalKey::Unidentified,
        key_without_modifiers: key.clone(),
        logical_key: key,
        text: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
        text_with_all_modifiers: None,
    })
}

fn modifiers_changed(state: ModifiersState) -> WindowEvent {
    WindowEvent::ModifiersChanged(state)
}

fn ime(event: Ime) -> WindowEvent {
    WindowEvent::Ime(event)
}

fn key(
    runner: &mut Runner<TraceApp>,
    event_loop: &EventLoop,
    id: WindowId,
    key: NamedKey,
) -> GuiResult<()> {
    let mut input = keyboard(Key::Named(key));

    // The fixture delivers the platform's activating edge. The pure backend
    // tests independently cover both edges and repeats on every host.
    if cfg!(target_os = "windows")
        && key == NamedKey::ContextMenu
        && let WindowEvent::Keyboard(event) = &mut input
    {
        event.state = ElementState::Released;
    }

    route(runner, event_loop, id, input)
}

fn submenu(action: usize) -> PopupMenuEntry {
    PopupMenuEntry::Submenu {
        label: String::new(),
        entries: vec![PopupMenuEntry::action(action, "")],
        enabled: true,
        active: false,
        dirty: false,
        icon: None,
        tooltip: None,
    }
}

pub(crate) fn open_menu(
    runner: &mut Runner<TraceApp>,
    event_loop: &EventLoop,
) -> GuiResult<MenuSession> {
    let owner = owner(runner)?;
    let source = PopupSourceId::new();
    let handle = PopupMenuHandle::new([submenu(FIRST_ACTION), submenu(SECOND_ACTION)]);
    runner.popup_commands.producer().request_menu_open(
        source.clone(),
        owner,
        PopupMenuPopupRequest {
            entries: handle.entries(),
            anchor: PopupAnchor::Point(POPUP_ORIGIN),
            screen_position: FALLBACK_POSITION,
            logical_width: POPUP_WIDTH,

            max_logical_height: None,
            initial_selection: PopupMenuInitialSelection::None,
        },
    )?;
    runner.sync_popup(event_loop)?;
    let root = source_popup(runner, &source)?;
    require(
        native_visible(root.window_state.window.native()),
        "opening did not show the real menu",
    )?;
    require(
        !root.window_state.presenter.is_gpu(),
        "software fixture unexpectedly selected a GPU",
    )?;
    require(
        root.window_state.redraw_pending.get(),
        "opening did not request its first redraw",
    )?;
    require(
        root.window_state.frame_clock.last_presented_at().is_none(),
        "opening rendered before returning to the event pump",
    )?;
    let root_id = root.id();
    let root_window = root.window_state.window.native().downgrade();
    runner.app.effects.clear();

    check_owner_active(runner, root_id)?;
    // A fresh menu enters at its first row with Down, without skipping it or
    // opening its child. The later replacement assertion distinguishes the rows.
    key(runner, event_loop, owner, NamedKey::ArrowDown)?;
    callbacks(runner, &[])?;
    require(
        runner.popups.len() == 1,
        "row selection opened a submenu without activation",
    )?;
    key(runner, event_loop, owner, NamedKey::ArrowRight)?;
    callbacks(runner, &[])?;
    let child = child(runner, root_id)?;
    eprintln!("[popup-flow] visible opening, owner activation and submenu creation verified");
    Ok(MenuSession {
        root: root_id,
        source,
        window: root_window,
        child: child.id(),
        child_window: child.window_state.window.native().downgrade(),
    })
}

/// Check both HWNDs that matter: the active window draws the caption and the
/// focused window receives keyboard and input-method messages. Also ask Windows
/// how it would handle the first click on the popup.
fn check_owner_active(runner: &Runner<TraceApp>, popup_id: WindowId) -> GuiResult<()> {
    let host = runner
        .windows
        .get(&OWNER_KEY)
        .ok_or_else(|| io::Error::other("missing owner"))?;
    let host_hwnd =
        window_hwnd(host.window.native()).ok_or_else(|| io::Error::other("missing owner HWND"))?;
    let popup_hwnd = window_hwnd(popup(runner, popup_id)?.window_state.window.native())
        .ok_or_else(|| io::Error::other("missing popup HWND"))?;
    // SAFETY: Both live HWNDs belong to the fixture thread. WM_MOUSEACTIVATE
    // takes the top-level HWND and two integer codes, with no borrowed buffers.
    unsafe {
        require(
            GetFocus() == host_hwnd && GetActiveWindow() == host_hwnd,
            "popup took keyboard focus or deactivated the owner's caption",
        )?;
        require(
            SendMessageW(
                popup_hwnd,
                WM_MOUSEACTIVATE,
                host_hwnd as usize,
                ((WM_LBUTTONDOWN << 16) | HTCLIENT) as isize,
            ) == MA_NOACTIVATE as isize,
            "clicking the popup would activate it or discard the click",
        )
    }
}

#[track_caller]
fn check_owner_input_context(runner: &Runner<TraceApp>, expected: bool) -> GuiResult<()> {
    let host = runner
        .windows
        .get(&OWNER_KEY)
        .ok_or_else(|| io::Error::other("missing owner"))?;
    require(
        host.window.native().text_store().active() == expected,
        "unexpected TSF document on the native keyboard owner",
    )
}

pub(crate) fn check_submenu(runner: &Runner<TraceApp>, session: &MenuSession) -> GuiResult<()> {
    require(
        source_popup(runner, &session.source)?.id() == session.root,
        "menu source changed while pumping native messages",
    )?;
    check_owner_active(runner, session.child)
}

fn replace_and_commit(
    runner: &mut Runner<TraceApp>,
    event_loop: &EventLoop,
    session: &MenuSession,
) -> GuiResult<()> {
    let owner = owner(runner)?;
    key(runner, event_loop, owner, NamedKey::ArrowLeft)?;
    callbacks(runner, &[])?;
    require(
        runner.popups.len() == 1 && session.child_window.upgrade().is_none(),
        "closing child did not release only its window",
    )?;
    require(
        session.window.upgrade().is_some(),
        "closing child released the parent",
    )?;
    key(runner, event_loop, session.root, NamedKey::ArrowRight)?;
    callbacks(runner, &[])?;
    let reopened = child(runner, session.root)?
        .window_state
        .window
        .native()
        .downgrade();
    key(runner, event_loop, session.root, NamedKey::ArrowDown)?;
    callbacks(runner, &[])?;
    require(
        reopened.upgrade().is_none(),
        "submenu replacement retained its old window Rc",
    )?;
    require(
        runner.popups.len() == 1,
        "vertical navigation opened a replacement submenu",
    )?;
    key(runner, event_loop, session.root, NamedKey::ArrowRight)?;
    callbacks(runner, &[])?;
    let replacement = child(runner, session.root)?;
    let replacement_window = replacement.window_state.window.native().downgrade();
    require(
        replacement
            .window_state
            .frame_clock
            .last_presented_at()
            .is_none(),
        "replacement submenu was already rendered while opening",
    )?;
    require(
        session.window.upgrade().is_some(),
        "submenu replacement released its parent",
    )?;

    key(runner, event_loop, owner, NamedKey::ArrowDown)?;
    callbacks(runner, &[])?;
    route(runner, event_loop, owner, ime(Ime::Commit(RED_HEX.into())))?;
    callbacks(runner, &[])?;
    key(runner, event_loop, owner, NamedKey::Enter)?;
    callbacks(runner, &[])?;
    let selected_action = runner
        .app
        .results
        .last()
        .and_then(|result| result.for_source(&session.source))
        .and_then(|value| match value {
            PopupValue::Menu(id) => Some(id),
            _ => None,
        });

    eprintln!(
        "[popup-flow] replacement submenu action: expected {SECOND_ACTION}, observed {selected_action:?}; remaining popups: {}",
        runner.popups.len()
    );

    require(
        selected_action == Some(SECOND_ACTION),
        "owner keyboard input did not commit the replacement submenu action",
    )?;
    require(
        runner.popups.is_empty(),
        "submenu action did not close its whole hierarchy",
    )?;
    require(
        session.window.upgrade().is_none() && replacement_window.upgrade().is_none(),
        "closed hierarchy retained native Window wrappers",
    )?;
    pending(runner, &[])
}

fn owner_fallback(runner: &mut Runner<TraceApp>, event_loop: &EventLoop) -> GuiResult<()> {
    let owner = owner(runner)?;
    key(runner, event_loop, owner, NamedKey::Escape)?;
    route(
        runner,
        event_loop,
        owner,
        modifiers_changed(ModifiersState::CONTROL),
    )?;
    route(runner, event_loop, owner, ime(Ime::Commit(RED_HEX.into())))?;
    callbacks(
        runner,
        &[
            Effect::Keyboard(Key::Named(NamedKey::Escape)),
            Effect::Modifiers(ModifiersState::CONTROL),
            Effect::Ime(Ime::Commit(RED_HEX.into())),
        ],
    )
}

fn grid_commit_with_tooltip(
    runner: &mut Runner<TraceApp>,
    event_loop: &EventLoop,
) -> GuiResult<()> {
    // Match the timer menu's two rows of three controls. The disabled middle
    // button tests skipping; selecting the final cell distinguishes both axes.
    const COLUMNS: usize = 3;
    const COUNT: usize = 6;
    const TARGET: usize = COUNT - 1;
    let owner = owner(runner)?;
    let source = PopupSourceId::new();
    let handle = PopupMenuHandle::new([PopupMenuEntry::button_grid(
        COLUMNS,
        (0..COUNT).map(|id| PopupMenuButton {
            enabled: id != 1,
            ..PopupMenuButton::action(id, &PLUS_ICON, "fixture.action", "")
                .with_tooltip("fixture.control")
        }),
    )]);
    runner.popup_commands.producer().request_menu_open(
        source.clone(),
        owner,
        PopupMenuPopupRequest {
            entries: handle.entries(),
            anchor: PopupAnchor::Point(POPUP_ORIGIN),
            screen_position: FALLBACK_POSITION,
            logical_width: POPUP_WIDTH,

            max_logical_height: None,
            initial_selection: PopupMenuInitialSelection::None,
        },
    )?;
    runner.sync_popup(event_loop)?;
    let root = source_popup(runner, &source)?;
    let root_window = root.window_state.window.native().downgrade();
    let root_id = root.id();
    key(runner, event_loop, owner, NamedKey::ArrowDown)?;
    let tooltip = runner
        .popups
        .iter()
        .find(|popup| popup.popup.owner_window_id() == root_id)
        .ok_or_else(|| io::Error::other("keyboard grid focus did not open its tooltip"))?;
    require(
        !tooltip.popup.wants_focus(),
        "control tooltip unexpectedly takes keyboard focus",
    )?;
    let tooltip_window = tooltip.window_state.window.native().downgrade();
    key(runner, event_loop, owner, NamedKey::ArrowRight)?;
    key(runner, event_loop, owner, NamedKey::ArrowDown)?;
    require(
        runner
            .app
            .results
            .last()
            .and_then(|result| result.for_source(&source))
            .is_none(),
        "grid arrows activated a control",
    )?;
    key(runner, event_loop, owner, NamedKey::Enter)?;
    require(
        runner
            .app
            .results
            .last()
            .and_then(|result| result.for_source(&source))
            == Some(PopupValue::Menu(TARGET)),
        "owner keys did not reach the focused grid button",
    )?;
    require(
        runner.popups.is_empty()
            && root_window.upgrade().is_none()
            && tooltip_window.upgrade().is_none(),
        "grid commit retained its menu or tooltip",
    )?;
    runner.app.effects.clear();
    eprintln!(
        "[popup-flow] owner arrows skip disabled grid buttons, tooltip retains input routing, Enter commits and releases hierarchy"
    );
    Ok(())
}

/// Open a real list from a widget panel. Deliver the choosing keys to the
/// parent surface to cover backends that retain native focus there.
fn edit_nested_dropdown(runner: &mut Runner<TraceApp>, event_loop: &EventLoop) -> GuiResult<()> {
    const CHANGED: usize = 7;
    let owner = owner(runner)?;
    route(
        runner,
        event_loop,
        owner,
        modifiers_changed(ModifiersState::CONTROL),
    )?;
    runner.app.effects.clear();
    let source = PopupSourceId::new();
    let producer = runner.popup_commands.producer();
    let selection = DropdownHandle::new(["one", "two"], Some(0));
    let observed = selection.clone();
    let mut previous = selection.selected_index();
    let style = Appearance::Dark.dropdown_style();
    let panel = PopupPanel::<()>::new(
        Dropdown::new_with_style(selection.clone(), "", style.clone(), &producer),
        POPUP_WIDTH as f32,
        style,
        move |_| {
            let next = observed.selected_index();
            if mem::replace(&mut previous, next) != next {
                PopupUpdate::redraw_popup().with_result(PopupValue::Custom(CHANGED))
            } else {
                PopupUpdate::none()
            }
        },
    );
    let window = &runner
        .windows
        .get(&OWNER_KEY)
        .ok_or_else(|| io::Error::other("missing owner"))?
        .window;
    panel.open(
        source.clone(),
        window,
        Rect::from_wh(POPUP_WIDTH as f32, POPUP_ORIGIN.y),
        &producer,
    )?;
    runner.sync_popup(event_loop)?;
    let parent = source_popup(runner, &source)?.id();
    require(
        popup(runner, parent)?.window_state.modifiers == ModifiersState::CONTROL,
        "the new panel lost the modifier already held on its owner",
    )?;
    route(
        runner,
        event_loop,
        owner,
        modifiers_changed(ModifiersState::empty()),
    )?;
    key(runner, event_loop, owner, NamedKey::Enter)?;
    runner.process_due_updates(event_loop)?;
    require(
        runner.popups.len() == 1,
        "opening the panel must not focus its first control",
    )?;
    key(runner, event_loop, owner, NamedKey::Tab)?;
    key(runner, event_loop, owner, NamedKey::Enter)?;
    runner.process_due_updates(event_loop)?;
    check_owner_active(runner, child(runner, parent)?.id())?;
    key(runner, event_loop, owner, NamedKey::ArrowDown)?;
    key(runner, event_loop, owner, NamedKey::Enter)?;
    require(
        selection.selected_index() == Some(1)
            && runner.popups.len() == 1
            && runner
                .app
                .results
                .iter()
                .filter(|result| result.for_source(&source) == Some(PopupValue::Custom(CHANGED)))
                .count()
                == 1,
        "a nested dropdown must deliver one selection and keep its editor open",
    )?;
    key(runner, event_loop, owner, NamedKey::Escape)?;
    require(
        runner.popups.is_empty(),
        "Escape must close the remaining panel",
    )?;
    callbacks(runner, &[Effect::Modifiers(ModifiersState::empty())])
}

pub(crate) fn complete_menu_and_open_color(
    runner: &mut Runner<TraceApp>,
    event_loop: &EventLoop,
    session: &MenuSession,
) -> GuiResult<ColorSession> {
    runner.app.effects.clear();
    replace_and_commit(runner, event_loop, session)?;
    owner_fallback(runner, event_loop)?;
    context_menu::check(runner, event_loop)?;
    grid_commit_with_tooltip(runner, event_loop)?;
    edit_nested_dropdown(runner, event_loop)?;
    eprintln!(
        "[popup-flow] retained owner focus, close/reopen/replacement, hierarchy commit and owner fallback verified"
    );

    let owner = owner(runner)?;
    let source = PopupSourceId::new();
    // Exact byte-channel blue avoids unrelated float/hex normalization changes.
    let handle = ColorPickerHandle::new(ColorValue::new(0.0, 0.0, 1.0, 1.0));
    runner.app.color_target = Some((source.clone(), handle.clone()));
    let producer = runner.popup_commands.producer();
    producer.open_custom(
        source.clone(),
        &runner
            .windows
            .get(&OWNER_KEY)
            .ok_or_else(|| io::Error::other("fixture owner is missing"))?
            .window,
        Rect::from_xywh(POPUP_ORIGIN.x, POPUP_ORIGIN.y, POPUP_WIDTH as f32, 24.0),
        Appearance::Dark.color_picker_style().popup_border_radius,
        crate::popup::ColorPickerPopup::new(
            ColorPickerPopupRequest {
                clipboard: Default::default(),
                color: handle.get(),
                style: Appearance::Dark.color_picker_style(),
                labels: Rc::new(ColorPickerLabels::for_tests()),
                logical_width: POPUP_WIDTH,
            },
            producer.clone(),
        ),
    )?;
    runner.sync_popup(event_loop)?;
    let color = source_popup(runner, &source)?;
    require(
        !color.popup.ime_allowed(),
        "new color popup unexpectedly focused a field",
    )?;
    let window = color.window_state.window.native().downgrade();
    check_owner_active(runner, color.id())?;

    // TSF and UIA should agree once an editable field actually has focus.
    // Sliders and buttons also receive Tab and legitimately have no document.
    for _ in 0..PICKER_TAB_LIMIT {
        key(runner, event_loop, owner, NamedKey::Tab)?;
        if source_popup(runner, &source)?.popup.ime_allowed() {
            break;
        }
    }
    require(
        source_popup(runner, &source)?.popup.ime_allowed(),
        "the color field was unreachable from its keyboard owner",
    )?;
    callbacks(runner, &[])?;
    check_owner_input_context(runner, true)?;
    key(runner, event_loop, owner, NamedKey::ContextMenu)?;
    check_owner_input_context(runner, false)?;
    callbacks(runner, &[])?;
    require(
        runner.popups.len() == 2,
        "focused color field did not open its keyboard menu",
    )?;
    key(runner, event_loop, owner, NamedKey::End)?;
    callbacks(runner, &[])?;
    key(runner, event_loop, owner, NamedKey::Enter)?;
    callbacks(runner, &[])?;
    require(
        runner.popups.len() == 1,
        "text-menu activation dismissed its color-picker parent",
    )?;
    check_owner_input_context(runner, true)?;
    route(
        runner,
        event_loop,
        owner,
        modifiers_changed(ModifiersState::CONTROL),
    )?;
    callbacks(runner, &[])?;
    route(
        runner,
        event_loop,
        owner,
        keyboard(Key::Character("a".into())),
    )?;
    callbacks(runner, &[])?;

    for event in [
        Ime::Enabled,
        Ime::Preedit(RED_HEX.into(), Some((0, RED_HEX.len()))),
        Ime::Commit(RED_HEX.into()),
        Ime::Disabled,
    ] {
        route(runner, event_loop, owner, ime(event))?;
        callbacks(runner, &[])?;
    }

    require(
        handle.get() == ColorValue::new(1.0, 0.0, 0.0, 1.0),
        "owner IME commit did not update the shared color to red",
    )?;
    require(
        source_popup(runner, &source)?.popup.ime_allowed(),
        "IME disabled incorrectly removed color-field focus",
    )?;
    eprintln!(
        "[popup-flow] owner keyboard/modifier/IME routing and actual red color commit verified"
    );
    let hwnd = window_hwnd(source_popup(runner, &source)?.window_state.window.native())
        .ok_or_else(|| io::Error::other("missing color-picker HWND"))?;
    Ok(ColorSession {
        automation: uia::observe_field(hwnd)?,
        source,
        window,
        handle,
    })
}

pub(crate) fn focus_external(
    runner: &mut Runner<TraceApp>,
    event_loop: &EventLoop,
    session: &ColorSession,
) -> GuiResult<ExternalSession> {
    require(
        session.handle.get() == ColorValue::new(0.0, 1.0, 0.0, 1.0),
        "native pumping changed the committed color",
    )?;
    runner.app.effects.clear();
    // The very first genuine owner blur must dismiss the picker.
    let window = helper_window(
        event_loop,
        EXTERNAL_SIZE,
        None,
        SurfaceRequirements::default(),
    );
    window.set_visible(true);
    window.focus_window();
    Ok(ExternalSession {
        window,
        popup: session.window.clone(),
    })
}
