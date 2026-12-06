//! Hermetic popup placement, local focus/input and child-identity tests.
//!
//! These tests stop before native parent attachment, window creation and runner
//! dispatch. Opaque IDs and raw-handle tokens are classification fixtures only:
//! they must never become borrowed handles or reach FFI. Constructors/sizing still
//! read inherited appearance; fixtures explicitly omit fonts and do
//! not mutate globals, shape text or assert localized strings. Native focus,
//! deferred closure and parent lifetime require separate runner/desktop coverage.

mod appearance;

use crate::{
    WindowTheme,
    appearance::theme::{Appearance, LiveAppearance},
    graphics::Point,
    interaction::events::{
        ElementState, Ime, Key, KeyEvent, KeyLocation, ModifiersState, NamedKey, PhysicalKey,
    },
    platform::{
        window::popup::{PopupHandle, PopupRole as Role, popup_opening_focus, x11_popup_role},
        windowing::WindowEvent,
    },
    popup::{ColorPickerPopup, PopupClose, commands::PopupCommandQueue, window::*},
    text::editor::EditCommand,
    widgets::{
        ColorPickerLabels, ColorPickerPopupRequest, ColorValue, DropdownStyle, PopupMenuEntry,
        PopupMenuInitialSelection,
    },
};
// The custom text menu exists only with the portable editing engine.
#[cfg(not(native_text))]
use crate::{
    text::editor::TextInputContextMenuState,
    widgets::overlays::text_menu::TextInputContextMenuPopupRequest,
};
// Placement is translated into winit's attributes, so only the winit backend
// can inspect it here; the Win32 backend places popups itself.
#[cfg(winit_backend)]
use crate::platform::windowing::{
    MonitorBounds, SurfaceRequirements, winit::definition::popup_placement_attributes,
};
#[cfg(winit_backend)]
use dpi::{LogicalPosition, LogicalSize, Position};
use raw_window_handle::{
    AppKitWindowHandle, HandleError, RawWindowHandle, WaylandWindowHandle, Win32WindowHandle,
    XcbWindowHandle, XlibWindowHandle,
};
use std::{
    ffi,
    num::{NonZeroIsize, NonZeroU32},
    ptr::NonNull,
    rc::Rc,
};
#[cfg(winit_backend)]
use winit::window::{
    WindowAnchor, WindowAttributes, WindowConstraintAdjustment, WindowGravity, WindowLevel,
    WindowPositioner, WindowType,
};

// Distinct logical/desktop coordinates make an accidental coordinate-space swap
// observable. Quarter pixels are exactly representable in both f32 and f64.
const LOGICAL_X: f64 = 17.25;
const LOGICAL_Y: f64 = 29.5;
const SCREEN_POSITION: PhysicalPosition<i32> = PhysicalPosition::new(-200, 350);
const LOGICAL_WIDTH: f64 = 160.0;
// A button narrower than its popup catches accidental left-edge alignment.
const ANCHOR_WIDTH: f64 = 100.0;
const ANCHOR_HEIGHT: f64 = 36.0;
const TOOLTIP_HEIGHT: f64 = 24.0;

type Effects = (bool, bool, bool, bool);
const NO_EFFECT: Effects = (false, false, false, false);
const CLOSE: Effects = (false, false, true, false);
const CLOSE_HIERARCHY: Effects = (false, false, true, true);

#[derive(Clone, Copy, Debug)]
enum Fixture {
    Dropdown,
    Menu,
    Submenu,
    // The custom text menu exists only with the portable editing engine.
    #[cfg(not(native_text))]
    ContextMenu,
    ColorPicker,
    Tooltip,
}

const FIXTURES: &[Fixture] = &[
    Fixture::Dropdown,
    Fixture::Menu,
    Fixture::Submenu,
    #[cfg(not(native_text))]
    Fixture::ContextMenu,
    Fixture::ColorPicker,
    Fixture::Tooltip,
];

/// The placement attributes the winit backend builds for `popup`, before
/// attaching its native parent, so tests can inspect synthetic handle variants
/// without passing them to native attachment or window creation.
#[cfg(winit_backend)]
fn placement(popup: &PopupWindow, parent: Option<RawWindowHandle>) -> WindowAttributes {
    popup_placement_attributes(
        &popup.spec(SurfaceRequirements::default(), None),
        parent,
        || (1.0, MonitorBounds::Unknown),
    )
}

#[test]
fn non_editing_popups_do_not_apply_or_bubble_native_text_commands() {
    for fixture in [
        Fixture::Dropdown,
        Fixture::Menu,
        Fixture::Submenu,
        #[cfg(not(native_text))]
        Fixture::ContextMenu,
        Fixture::Tooltip,
    ] {
        let mut popup = fixture.make();
        assert!(!popup.ime_allowed());

        for command in [EditCommand::Undo, EditCommand::Copy, EditCommand::Cancel] {
            assert_eq!(
                effects(popup.handle_edit_command(command, false, &Default::default())),
                NO_EFFECT
            );
        }
    }
}

impl Fixture {
    fn make(self) -> PopupWindow {
        self.make_with(Vec::new())
    }

    /// The fixture's popup, where the menu fixtures open with `menu_entries`
    /// as their rows. A menu's rows are fixed when it opens, so a test that
    /// needs rows chooses them here. The other fixtures ignore them.
    fn make_with(self, menu_entries: Vec<PopupMenuEntry>) -> PopupWindow {
        // WindowId recommends a native into_raw/from_raw round trip. This safe
        // integer wrapper is instead test-only identity: no fixture registers,
        // queries or dispatches it to a native window or the application runner.
        const OWNER_TOKEN: usize = 1;
        let owner = WindowId::from_raw(OWNER_TOKEN);
        let source = PopupSourceId::new();
        let logical_position = Point::new(LOGICAL_X as f32, LOGICAL_Y as f32);

        let rect_anchor = RectAnchor {
            rect: Rect::from_xywh(
                logical_position.x,
                logical_position.y,
                ANCHOR_WIDTH as f32,
                ANCHOR_HEIGHT as f32,
            ),
            screen_position: SCREEN_POSITION,
        };

        match self {
            Self::Dropdown => PopupWindow::dropdown(
                source,
                owner,
                DropdownPopupRequest {
                    hints: Default::default(),
                    // A one-pixel row preserves the empty fixture's height without
                    // depending on font initialization or shaping.
                    style: DropdownStyle {
                        popup_item_height: 1.0,
                        ..Appearance::Dark.dropdown_style()
                    },
                    items: Vec::new(),
                    selected: None,
                    anchor: RectAnchor {
                        rect: Rect::from_xywh(
                            logical_position.x,
                            logical_position.y,
                            LOGICAL_WIDTH as f32,
                            ANCHOR_HEIGHT as f32,
                        ),
                        screen_position: SCREEN_POSITION,
                    },
                },
                None,
                LiveAppearance::new(Appearance::Dark).reader(),
            ),
            Self::Menu | Self::Submenu => PopupWindow::menu(
                source,
                owner,
                PopupMenuPopupRequest {
                    entries: menu_entries,
                    anchor: if matches!(self, Self::Submenu) {
                        PopupAnchor::Beside(rect_anchor.rect)
                    } else {
                        PopupAnchor::Point(logical_position)
                    },
                    screen_position: SCREEN_POSITION,
                    logical_width: LOGICAL_WIDTH,

                    max_logical_height: None,
                    initial_selection: PopupMenuInitialSelection::None,
                },
                None,
                LiveAppearance::new(Appearance::Dark).reader(),
                // Local focus/geometry fixtures publish no descendant effects.
                PopupCommandQueue::new().producer(),
                false,
            ),
            #[cfg(not(native_text))]
            Self::ContextMenu => PopupWindow::text_input_context_menu(
                source,
                owner,
                TextInputContextMenuPopup::new(TextInputContextMenuPopupRequest {
                    initial_selection: PopupMenuInitialSelection::None,
                    state: TextInputContextMenuState::default(),
                    position: logical_position,
                    screen_position: SCREEN_POSITION,
                    logical_width: LOGICAL_WIDTH,
                }),
            ),
            Self::ColorPicker => PopupWindow::custom(
                source,
                owner,
                rect_anchor,
                Appearance::Dark.color_picker_style().popup_border_radius,
                ColorPickerPopup::new(
                    ColorPickerPopupRequest {
                        clipboard: Default::default(),
                        color: ColorValue::new(0.25, 0.5, 0.75, 1.0),
                        style: Appearance::Dark.color_picker_style(),
                        labels: Rc::new(ColorPickerLabels::for_tests()),
                        logical_width: LOGICAL_WIDTH,
                    },
                    PopupCommandQueue::new().producer(),
                ),
            ),
            Self::Tooltip => PopupWindow::tooltip(
                source,
                owner,
                TooltipPopupRequest {
                    text: String::new(),
                    style: Appearance::Dark.tooltip_style(),
                    anchor: rect_anchor,
                    logical_width: LOGICAL_WIDTH,
                    logical_height: TOOLTIP_HEIGHT,
                },
            ),
        }
    }

    fn wants_focus(self) -> bool {
        !matches!(self, Self::Tooltip)
    }

    fn owner_blur(self) -> Effects {
        match self {
            Self::Dropdown | Self::Menu => CLOSE_HIERARCHY,
            #[cfg(not(native_text))]
            Self::ContextMenu => CLOSE_HIERARCHY,
            Self::ColorPicker => CLOSE_HIERARCHY,
            Self::Submenu | Self::Tooltip => NO_EFFECT,
        }
    }

    fn local_blur(self) -> Effects {
        match self {
            Self::Dropdown => CLOSE,
            #[cfg(not(native_text))]
            Self::ContextMenu => CLOSE,
            Self::ColorPicker => CLOSE,
            Self::Menu | Self::Submenu => CLOSE_HIERARCHY,
            Self::Tooltip => NO_EFFECT,
        }
    }

    fn x11_role(self) -> Role {
        match self {
            Self::Dropdown => Role::Combo,
            Self::ColorPicker => Role::Combo,
            Self::Menu | Self::Submenu => Role::PopupMenu,
            #[cfg(not(native_text))]
            Self::ContextMenu => Role::PopupMenu,
            Self::Tooltip => Role::Tooltip,
        }
    }
}

fn effects(update: PopupUpdate) -> Effects {
    (
        update.redraw_popup,
        update.redraw_owner,
        update.should_close(),
        update.close == PopupClose::Hierarchy,
    )
}

// These safe constructors build inert variant tokens, not usable native handles.
// Never pass them to PopupWindow::definition, borrowed-handle APIs or FFI.
fn win32_handle() -> RawWindowHandle {
    RawWindowHandle::Win32(Win32WindowHandle::new(NonZeroIsize::MIN))
}

fn wayland_handle() -> RawWindowHandle {
    RawWindowHandle::Wayland(WaylandWindowHandle::new(NonNull::<u8>::dangling().cast()))
}

fn xlib_handle() -> RawWindowHandle {
    const WINDOW_TOKEN: ffi::c_ulong = 1;
    RawWindowHandle::Xlib(XlibWindowHandle::new(WINDOW_TOKEN))
}

fn xcb_handle() -> RawWindowHandle {
    RawWindowHandle::Xcb(XcbWindowHandle::new(NonZeroU32::MIN))
}

fn appkit_handle() -> RawWindowHandle {
    RawWindowHandle::AppKit(AppKitWindowHandle::new(NonNull::<u8>::dangling().cast()))
}

fn opened_handles() -> [(Result<RawWindowHandle, HandleError>, bool); 7] {
    // The boolean is the independent contract: Win32 and X11 clear initial handoff
    // suppression. Both documented query errors leave the state as it was.
    [
        (Ok(xlib_handle()), true),
        (Ok(xcb_handle()), true),
        (Ok(win32_handle()), true),
        (Ok(wayland_handle()), false),
        (Ok(appkit_handle()), false),
        (Err(HandleError::NotSupported), false),
        (Err(HandleError::Unavailable), false),
    ]
}

#[cfg(winit_backend)]
#[track_caller]
fn assert_common_attributes(attributes: &WindowAttributes) {
    assert!(!attributes.decorations);
    assert!(!attributes.resizable);
    assert!(attributes.transparent);
    assert_eq!(attributes.window_level, WindowLevel::AlwaysOnTop);
    assert!(attributes.visible);
    assert!(attributes.parent_window().is_none());
}

#[test]
fn pressing_the_owners_native_frame_dismisses_its_interactive_popup() {
    for fixture in [Fixture::Menu, Fixture::ColorPicker, Fixture::Dropdown] {
        assert_eq!(
            effects(
                fixture
                    .make()
                    .handle_owner_event(&WindowEvent::FramePressed)
            ),
            CLOSE_HIERARCHY,
            "{fixture:?}"
        );
    }
}

#[test]
fn constructors_preserve_focus_participation_and_initial_owner_blur_suppression() {
    for &fixture in FIXTURES {
        let mut popup = fixture.make();
        assert_eq!(popup.wants_focus(), fixture.wants_focus(), "{fixture:?}");

        assert_eq!(
            matches!(popup.focus, PopupFocus::AwaitingOwnerBlur(_)),
            fixture.wants_focus(),
            "{fixture:?}"
        );

        assert_eq!(
            effects(popup.handle_owner_event(&WindowEvent::Focused(true))),
            NO_EFFECT,
            "{fixture:?}"
        );

        assert_eq!(
            matches!(popup.focus, PopupFocus::AwaitingOwnerBlur(_)),
            fixture.wants_focus(),
            "owner focus gain consumed suppression for {fixture:?}"
        );
    }
}

#[test]
fn completion_lists_keep_owner_focus_and_close_before_composition_delivery() {
    let make = || {
        PopupWindow::suggestions(
            PopupSourceId::new(),
            WindowId::from_raw(1),
            DropdownPopupRequest {
                hints: Default::default(),
                style: Appearance::Dark.dropdown_style(),
                items: vec!["fixture.choice".into()],
                selected: None,
                anchor: RectAnchor {
                    rect: Rect::from_xywh(
                        LOGICAL_X as f32,
                        LOGICAL_Y as f32,
                        LOGICAL_WIDTH as f32,
                        ANCHOR_HEIGHT as f32,
                    ),
                    screen_position: SCREEN_POSITION,
                },
            },
            None,
            LiveAppearance::new(Appearance::Dark).reader(),
        )
    };

    let mut popup = make();
    assert!(!popup.wants_focus());
    assert!(popup.accepts_owner_input());
    assert!(popup.retains_owner_focus());
    #[cfg(winit_backend)]
    for parent in [None, Some(wayland_handle())] {
        assert!(!placement(&popup, parent).active);
    }

    // No composition has started yet. Empty preedit is also delivered when an
    // input method clears its marked range, so it must not dismiss the list.
    for event in [
        Ime::Enabled,
        Ime::Preedit(String::new(), None),
        Ime::Disabled,
    ] {
        assert_eq!(
            effects(popup.handle_owner_event(&WindowEvent::Ime(event))),
            NO_EFFECT
        );
    }

    for focused in [true, false] {
        assert_eq!(effects(popup.handle_focused(focused)), NO_EFFECT);
    }

    for event in [
        WindowEvent::Ime(Ime::Preedit("入力".into(), Some((0, "入力".len())))),
        WindowEvent::Ime(Ime::Commit("入力".into())),
        WindowEvent::Focused(false),
    ] {
        assert_eq!(effects(make().handle_owner_event(&event)), CLOSE_HIERARCHY);
    }
}

#[test]
fn a_native_owner_composition_closes_completion_lists_like_a_preedit() {
    // A native text editor composes in its own view, so the root input
    // method's preedit never arrives. Its composition stands in for it.
    let mut list = PopupWindow::suggestions(
        PopupSourceId::new(),
        WindowId::from_raw(1),
        DropdownPopupRequest {
            hints: Default::default(),
            style: Appearance::Dark.dropdown_style(),
            items: vec!["fixture.choice".into()],
            selected: None,
            anchor: RectAnchor {
                rect: Rect::from_xywh(
                    LOGICAL_X as f32,
                    LOGICAL_Y as f32,
                    LOGICAL_WIDTH as f32,
                    ANCHOR_HEIGHT as f32,
                ),
                screen_position: SCREEN_POSITION,
            },
        },
        None,
        LiveAppearance::new(Appearance::Dark).reader(),
    );
    assert_eq!(effects(list.handle_owner_composition()), CLOSE_HIERARCHY);

    // Popups that keep their own focus ignore owner composition, as before.
    for &fixture in FIXTURES {
        assert_eq!(
            effects(fixture.make().handle_owner_composition()),
            NO_EFFECT,
            "{fixture:?}"
        );
    }
}

#[test]
fn grabbed_menu_waits_for_native_dismissal_during_submenu_handoff() {
    let mut menu = Fixture::Menu.make();
    menu.observe_opened_focus(popup_opening_focus(Ok(wayland_handle()), true));

    // The focused child can disappear before the compositor returns focus
    // to the root. No live popup has keyboard focus during that interval.
    assert_eq!(
        effects(menu.handle_owner_event(&WindowEvent::Focused(false))),
        NO_EFFECT
    );
    assert_eq!(effects(menu.handle_focused(false)), NO_EFFECT);
    assert_eq!(effects(menu.handle_focused(true)), NO_EFFECT);
    assert_eq!(
        effects(menu.handle_keyboard_input(&key_event(
            Key::Named(NamedKey::Escape),
            ElementState::Pressed,
        ))),
        CLOSE
    );
}

#[test]
fn opened_handle_policy_preserves_first_owner_blur_contract() {
    for &fixture in FIXTURES {
        for (handle, clears_suppression) in opened_handles() {
            let mut popup = fixture.make();
            popup.observe_opened_focus(popup_opening_focus(handle, false));

            assert_eq!(
                matches!(popup.focus, PopupFocus::AwaitingOwnerBlur(_)),
                fixture.wants_focus() && !clears_suppression,
                "{fixture:?}, clears suppression: {clears_suppression}"
            );

            assert_eq!(
                effects(popup.handle_owner_event(&WindowEvent::Focused(false))),
                if clears_suppression {
                    fixture.owner_blur()
                } else {
                    NO_EFFECT
                },
                "first owner blur for {fixture:?}"
            );

            assert!(
                !matches!(popup.focus, PopupFocus::AwaitingOwnerBlur(_)),
                "{fixture:?}"
            );

            assert_eq!(
                effects(popup.handle_owner_event(&WindowEvent::Focused(false))),
                fixture.owner_blur(),
                "subsequent owner blur for {fixture:?}"
            );
        }
    }
}

#[test]
fn retained_or_failed_handle_policy_does_not_rearm_consumed_owner_blur_suppression() {
    for &fixture in FIXTURES {
        for (handle, _) in opened_handles()
            .into_iter()
            .filter(|(_, clears_suppression)| !clears_suppression)
        {
            let mut popup = fixture.make();

            assert_eq!(
                effects(popup.handle_owner_event(&WindowEvent::Focused(false))),
                NO_EFFECT,
                "initial owner blur for {fixture:?}"
            );

            assert!(
                !matches!(popup.focus, PopupFocus::AwaitingOwnerBlur(_)),
                "{fixture:?}"
            );

            popup.observe_opened_focus(popup_opening_focus(handle, false));

            assert!(
                !matches!(popup.focus, PopupFocus::AwaitingOwnerBlur(_)),
                "{fixture:?}"
            );

            assert_eq!(
                effects(popup.handle_owner_event(&WindowEvent::Focused(false))),
                fixture.owner_blur(),
                "later owner blur for {fixture:?}"
            );
        }
    }
}

#[cfg(winit_backend)]
fn expected_positioner(fixture: Fixture) -> WindowPositioner {
    let (anchor, size, gravity, flip) =
        if matches!(fixture, Fixture::ColorPicker | Fixture::Tooltip) {
            (
                WindowAnchor::Bottom,
                LogicalSize::new(ANCHOR_WIDTH, ANCHOR_HEIGHT),
                WindowGravity::Bottom,
                WindowConstraintAdjustment::FLIP_Y,
            )
        } else if matches!(fixture, Fixture::Dropdown | Fixture::Submenu) {
            let (corner, width) = if matches!(fixture, Fixture::Dropdown) {
                (WindowAnchor::BottomLeft, LOGICAL_WIDTH)
            } else {
                (WindowAnchor::TopRight, ANCHOR_WIDTH)
            };
            (
                corner,
                LogicalSize::new(width, ANCHOR_HEIGHT),
                WindowGravity::BottomRight,
                WindowConstraintAdjustment::FLIP_X | WindowConstraintAdjustment::FLIP_Y,
            )
        } else {
            (
                WindowAnchor::TopLeft,
                LogicalSize::new(1.0, 1.0),
                WindowGravity::BottomRight,
                WindowConstraintAdjustment::FLIP_X | WindowConstraintAdjustment::FLIP_Y,
            )
        };
    WindowPositioner::new(
        anchor,
        (
            LogicalPosition::new(LOGICAL_X, LOGICAL_Y).into(),
            size.into(),
        ),
        LogicalPosition::new(0.0, 0.0).into(),
        gravity,
        flip | WindowConstraintAdjustment::SLIDE_X | WindowConstraintAdjustment::SLIDE_Y,
    )
}

#[cfg(winit_backend)]
#[test]
fn wayland_grabs_focusable_popups_and_fits_them_to_their_anchor() {
    for &fixture in FIXTURES {
        let popup = fixture.make();
        let attributes = placement(&popup, Some(wayland_handle()));
        assert_common_attributes(&attributes);
        assert_eq!(attributes.window_type, WindowType::Popup, "{fixture:?}");
        assert_eq!(attributes.active, fixture.wants_focus(), "{fixture:?}");

        assert_eq!(
            attributes.positioner,
            Some(expected_positioner(fixture)),
            "{fixture:?}"
        );
    }
}

#[cfg(winit_backend)]
#[test]
fn desktop_fallback_preserves_physical_placement_and_common_window_flags() {
    for &fixture in FIXTURES {
        for parent in [Some(xlib_handle()), Some(xcb_handle()), None] {
            let popup = fixture.make();
            let attributes = placement(&popup, parent);
            assert_common_attributes(&attributes);
            assert_eq!(attributes.window_type, WindowType::Window, "{fixture:?}");
            assert_eq!(attributes.active, fixture.wants_focus(), "{fixture:?}");

            assert_eq!(
                attributes.position,
                Some(Position::Physical(
                    if matches!(fixture, Fixture::ColorPicker | Fixture::Tooltip) {
                        PhysicalPosition::new(
                            SCREEN_POSITION.x + ((ANCHOR_WIDTH - LOGICAL_WIDTH) / 2.0) as i32,
                            SCREEN_POSITION.y + ANCHOR_HEIGHT as i32,
                        )
                    } else if matches!(fixture, Fixture::Dropdown) {
                        PhysicalPosition::new(
                            SCREEN_POSITION.x,
                            SCREEN_POSITION.y + ANCHOR_HEIGHT as i32,
                        )
                    } else if matches!(fixture, Fixture::Submenu) {
                        PhysicalPosition::new(
                            SCREEN_POSITION.x + ANCHOR_WIDTH as i32,
                            SCREEN_POSITION.y,
                        )
                    } else {
                        SCREEN_POSITION
                    }
                )),
                "{fixture:?}"
            );

            assert!(attributes.positioner.is_none(), "{fixture:?}");
        }
    }
}

#[cfg(winit_backend)]
#[test]
fn appkit_popups_use_parent_relative_positions_and_defer_activation_until_show() {
    for &fixture in FIXTURES {
        let popup = fixture.make();
        // Attribute construction only classifies this synthetic handle. Native
        // parenting is tested separately with real windows on AppKit.
        let attributes = placement(&popup, Some(appkit_handle()));
        assert_common_attributes(&attributes);
        assert_eq!(attributes.window_type, WindowType::Popup, "{fixture:?}");
        assert!(!attributes.active, "{fixture:?}");

        assert_eq!(
            attributes.positioner,
            Some(expected_positioner(fixture)),
            "{fixture:?}",
        );
    }
}

#[test]
fn local_focus_loss_requests_per_kind_closure_and_focus_gain_is_inert() {
    for &fixture in FIXTURES {
        let mut popup = fixture.make();

        assert_eq!(
            effects(popup.handle_focused(true)),
            NO_EFFECT,
            "{fixture:?}"
        );

        assert_eq!(
            effects(popup.handle_focused(false)),
            fixture.local_blur(),
            "{fixture:?}"
        );
    }
}

#[test]
fn x11_roles_follow_popup_content_and_require_an_x11_parent() {
    for &fixture in FIXTURES {
        let popup = fixture.make();

        for parent in [xlib_handle(), xcb_handle()] {
            assert_eq!(
                x11_popup_role(|| popup.kind.native_role(), Some(parent)),
                Some(fixture.x11_role()),
                "{fixture:?}, {parent:?}"
            );
        }

        for parent in [
            Some(win32_handle()),
            Some(wayland_handle()),
            Some(appkit_handle()),
            None,
        ] {
            assert_eq!(
                x11_popup_role(|| popup.kind.native_role(), parent),
                None,
                "{fixture:?}, {parent:?}"
            );
        }
    }
}

// The GUI's key events are plain values. This is local content input, not an
// OS event or a fabricated native keyboard handle/scancode.
fn key_event(logical_key: Key, state: ElementState) -> KeyEvent {
    KeyEvent {
        physical_key: PhysicalKey::Unidentified,
        key_without_modifiers: logical_key.clone(),
        logical_key,
        text: None,
        location: KeyLocation::Standard,
        state,
        repeat: false,
        text_with_all_modifiers: None,
    }
}

#[test]
fn keyboard_escape_ignores_releases_for_every_popup_kind() {
    for &fixture in FIXTURES {
        let expected = match fixture {
            Fixture::Dropdown | Fixture::Menu | Fixture::Submenu => [CLOSE, NO_EFFECT],
            #[cfg(not(native_text))]
            Fixture::ContextMenu => [CLOSE, NO_EFFECT],
            Fixture::Tooltip => [NO_EFFECT, NO_EFFECT],
            Fixture::ColorPicker => [CLOSE, NO_EFFECT],
        };

        for (state, expected) in [ElementState::Pressed, ElementState::Released]
            .into_iter()
            .zip(expected)
        {
            let mut popup = fixture.make();
            let modifiers = popup.handle_modifiers_changed(ModifiersState::SHIFT);
            let keyboard =
                popup.handle_keyboard_input(&key_event(Key::Named(NamedKey::Escape), state));

            assert_eq!(
                [effects(modifiers), effects(keyboard)],
                [NO_EFFECT, expected],
                "{fixture:?}, {state:?}"
            );
        }
    }
}

#[test]
fn ime_is_inert_without_editing_content_or_a_focused_color_field() {
    for &fixture in FIXTURES {
        let mut popup = fixture.make();
        assert!(!popup.ime_allowed(), "{fixture:?}");
        // Unicode payloads are supplied content, not application-owned UI text.
        let updates = [
            Ime::Enabled,
            Ime::Preedit("入力".into(), Some((0, "入力".len()))),
            Ime::Commit("入力".into()),
            Ime::Disabled,
        ]
        .map(|event| effects(popup.handle_ime(event)));
        assert_eq!(updates, [NO_EFFECT; 4], "{fixture:?}");
        assert!(!popup.ime_allowed(), "{fixture:?}");
    }
}

// This drives the portable editing engine. AppKit routes input to native fields.
#[cfg(not(native_text))]
#[test]
fn color_picker_keyboard_focus_and_ime_commit_report_ordered_updates() {
    const RED_HEX: &str = "#FF0000";
    const REDRAW: Effects = (true, false, false, false);
    const REDRAW_BOTH: Effects = (true, true, false, false);
    let mut popup = Fixture::ColorPicker.make();
    assert!(!popup.ime_allowed());
    // Tab through the non-text controls until the first editable channel.
    let tab = key_event(Key::Named(NamedKey::Tab), ElementState::Pressed);
    for _ in 0..6 {
        let focused = popup.handle_keyboard_input(&tab);
        assert!(focused.redraw_popup && !focused.redraw_owner && !focused.should_close());
        if popup.ime_allowed() {
            break;
        }
    }
    assert!(popup.ime_allowed());
    let modifiers = popup.handle_modifiers_changed(ModifiersState::CONTROL);
    let selected = popup.handle_keyboard_input(&key_event(
        Key::Character("a".into()),
        ElementState::Pressed,
    ));
    assert_eq!([effects(modifiers), effects(selected)], [NO_EFFECT, REDRAW]);

    let updates = [
        Ime::Enabled,
        Ime::Preedit(RED_HEX.into(), Some((0, RED_HEX.len()))),
        Ime::Commit(RED_HEX.into()),
        Ime::Disabled,
    ]
    .map(|event| effects(popup.handle_ime(event)));
    assert_eq!(updates, [REDRAW, REDRAW, REDRAW_BOTH, REDRAW]);
    // Disabling IME clears preedit but does not remove field focus.
    assert!(popup.ime_allowed());
}

#[test]
fn child_replacement_closes_only_the_matching_menu_source_slot() {
    use crate::{
        graphics::Rect,
        popup::content::menu::{MenuTooltip, MenuTooltipTarget, OpenSubmenu},
    };

    // The seeded submenu and tooltip both refer to this actual request entry.
    // They are seeded as replacements already recorded, so the old children's
    // closes below arrive after the new sources, as they can when a submenu
    // is replaced (see `PopupWindow::child_closed`).
    const ENTRY_INDEX: usize = 0;
    let mut parent = Fixture::Menu.make_with(vec![PopupMenuEntry::Submenu {
        label: String::new(),
        entries: Vec::new(),
        enabled: true,
        active: false,
        dirty: false,
        icon: None,
        tooltip: Some("".into()),
    }]);
    let old_child = Fixture::Submenu.make();
    let new_child = Fixture::Submenu.make();
    let old_tooltip = Fixture::Tooltip.make();
    let new_tooltip = Fixture::Tooltip.make();
    let unrelated = Fixture::Submenu.make();
    let PopupKind::Menu(menu) = &mut parent.kind else {
        panic!("the menu fixture must contain menu content");
    };

    menu.submenu = Some(OpenSubmenu::requested(
        ENTRY_INDEX,
        new_child.source_id.clone(),
        Rect::default(),
    ));
    menu.tooltip = MenuTooltip::Open {
        target: MenuTooltipTarget::Entry(ENTRY_INDEX),
        source_id: new_tooltip.source_id.clone(),
    };

    let state = |parent: &PopupWindow| {
        let PopupKind::Menu(menu) = &parent.kind else {
            panic!("the menu fixture must retain menu content");
        };
        (
            menu.submenu_source().map(|id| new_child.source_matches(id)),
            menu.open_submenu_index(),
            menu.tooltip
                .open_source()
                .map(|id| new_tooltip.source_matches(id)),
            menu.tooltip
                .open_target()
                .map(|target| matches!(target, MenuTooltipTarget::Entry(ENTRY_INDEX))),
        )
    };

    let mut observed = vec![state(&parent)];

    for closed in [
        &old_child,
        &old_tooltip,
        &unrelated,
        &new_child,
        &new_child,
        &new_tooltip,
        &new_tooltip,
    ] {
        parent.child_closed(closed);
        observed.push(state(&parent));
    }

    assert_eq!(
        observed,
        [
            (Some(true), Some(ENTRY_INDEX), Some(true), Some(true)),
            (Some(true), Some(ENTRY_INDEX), Some(true), Some(true)),
            (Some(true), Some(ENTRY_INDEX), Some(true), Some(true)),
            (Some(true), Some(ENTRY_INDEX), Some(true), Some(true)),
            (None, None, Some(true), Some(true)),
            (None, None, Some(true), Some(true)),
            (None, None, None, None),
            (None, None, None, None),
        ]
    );
}

#[test]
fn an_open_popup_keeps_its_window_in_the_theme_its_content_paints() {
    for fixture in [
        Fixture::Dropdown,
        Fixture::Menu,
        Fixture::Submenu,
        #[cfg(not(native_text))]
        Fixture::ContextMenu,
        Fixture::Tooltip,
    ] {
        let mut popup = fixture.make();
        // The first paint gives the window its content's theme, then repaints
        // in the same appearance leave it alone.
        let opened = popup.window_theme_change(Appearance::Dark);
        assert!(opened.is_some());
        assert_eq!(popup.window_theme_change(Appearance::Dark), None);

        // Menus repaint every color from the live appearance, so their window
        // follows a switch once. Captured styles keep the theme of their own
        // colors, and their window keeps it with them.
        let follows = !matches!(fixture, Fixture::Dropdown | Fixture::Tooltip);
        let switched = popup.window_theme_change(Appearance::Light);
        if follows {
            assert_eq!(opened, Some(WindowTheme::Dark));
            assert_eq!(switched, Some(WindowTheme::Light));
        } else {
            assert_eq!(switched, None);
        }
        assert_eq!(popup.window_theme_change(Appearance::Light), None);
    }
}

#[test]
fn menus_pass_their_owner_to_children_and_other_popups_own_theirs() {
    // Stand-in tokens only; they never reach a native API.
    let owner = PopupHandle::for_test(NonZeroIsize::new(7).unwrap());
    let own_window = PopupHandle::for_test(NonZeroIsize::new(8).unwrap());

    for &fixture in FIXTURES {
        let popup = fixture.make();

        // The backend creates every popup with the owner the manager resolved.
        assert_eq!(
            popup
                .spec(
                    crate::platform::windowing::SurfaceRequirements::default(),
                    Some(owner)
                )
                .native_owner,
            Some(owner)
        );

        // A whole menu hierarchy stays owned by the window the root menu opened
        // from; any other popup owns what it opens, such as a text menu.
        let expected = if matches!(fixture, Fixture::Menu | Fixture::Submenu) {
            owner
        } else {
            own_window
        };
        assert_eq!(
            popup.owner_for_children(Some(owner), Some(own_window)),
            Some(expected)
        );
    }
}

#[test]
fn every_popup_publishes_a_window_with_its_content_under_the_document() {
    use crate::{
        accessibility::{DOCUMENT_NODE_ID, ROOT_NODE_ID},
        accesskit::Role as AccessRole,
        popup::PopupAccessibilityInputs,
        text::editor::test_context_menu_labels,
    };

    let labels = test_context_menu_labels();

    for &fixture in FIXTURES {
        let popup = fixture.make();
        let (tree, _) = popup
            .accessibility_tree(
                LOGICAL_WIDTH as f32,
                TOOLTIP_HEIGHT as f32,
                PopupAccessibilityInputs {
                    text_input_menu_labels: &labels,
                },
            )
            .into_parts();
        let node = |id| {
            tree.nodes
                .iter()
                .find(|(node_id, _)| *node_id == id)
                .map(|(_, node)| node)
                .unwrap()
        };

        assert_eq!(node(ROOT_NODE_ID).role(), AccessRole::Window, "{fixture:?}");
        let content: Vec<_> = node(DOCUMENT_NODE_ID)
            .children()
            .iter()
            .map(|&id| node(id).role())
            .collect();
        let expected = match fixture {
            Fixture::Dropdown => vec![AccessRole::ListBox],
            Fixture::Menu | Fixture::Submenu => vec![AccessRole::Menu],
            #[cfg(not(native_text))]
            Fixture::ContextMenu => vec![AccessRole::Menu],
            Fixture::ColorPicker => vec![AccessRole::Group],
            Fixture::Tooltip => vec![AccessRole::Tooltip],
        };
        assert_eq!(content, expected, "{fixture:?}");
    }
}
