//! Windowless click and focus checks for real controls at a viewport clip.
//! Handle values and queued popup requests stand in for application and native
//! popup state. The tests lay out the viewport between press and release.

use crate::{
    ClickSettings, FontContext, Window,
    appearance::theme::{Appearance, Motion},
    graphics::{Color, Point, Rect, text::FontMgr},
    interaction::{
        events::{ElementState, MouseButton, MouseScrollDelta, ScrollSource, TouchPhase},
        scroll::wheel,
    },
    popup::{PopupCommand, PopupCommandQueue, PopupOpen},
    widgets::{
        Column, Dropdown, DropdownHandle, Event, Spacer, Toggle, ToggleHandle, Widget,
        containers::{ScrollPanel, TableViewport, TableViewportColors},
    },
};
use dpi::PhysicalPosition;

// Logical pixels. Settings paint into the top inset while scrolling, but
// a focus reveal aligns to the content edge below it, past the test pointer.
const BOUNDS: Rect = Rect::from_wh(240.0, 100.0);
const CLIPPED_AMOUNTS: [f32; 2] = [1.0, 10.0];
// The table owns a one-pixel border inside its outer bounds.
const TABLE_BORDER: f32 = 1.0;

#[derive(Clone, Copy, Debug)]
enum Pane {
    Settings,
    Table,
}

const PANES: [Pane; 2] = [Pane::Settings, Pane::Table];

impl Pane {
    fn clip_top(self) -> f32 {
        match self {
            Self::Settings => BOUNDS.top,
            Self::Table => BOUNDS.top + TABLE_BORDER,
        }
    }

    fn press_position(self, clipped: f32) -> Point {
        Point::new(BOUNDS.center_x(), self.clip_top() + clipped * 0.5)
    }

    #[track_caller]
    fn fixture(
        self,
        fonts: &FontContext,
        control: impl Widget<()> + 'static,
        clipped: f32,
    ) -> Box<dyn Widget<()>> {
        let appearance = Appearance::Dark.with_motion(Motion::Reduced);
        let (mut style, top_inset) = match self {
            Self::Settings => {
                let style = appearance.dialog_scroll_style();
                let top_inset = style.content_padding.top;
                (style, top_inset)
            }
            Self::Table => (appearance.panel_style(), 0.0),
        };
        style.wheel_glide = true;
        let body = Column::new()
            .push(control)
            .push(Spacer::new(BOUNDS.height()));

        let mut pane: Box<dyn Widget<()>> = match self {
            Self::Settings => Box::new(ScrollPanel::new(style, body)),
            Self::Table => Box::new(TableViewport::new(
                style,
                0.0,
                Spacer::new(0.0),
                body,
                || TableViewportColors {
                    fill: Color::TRANSPARENT,
                    border: Color::TRANSPARENT,
                },
            )),
        };
        pane.layout(fonts, BOUNDS).unwrap();
        pane.handle_event(Event::PointerPosition {
            position: BOUNDS.center(),
        });
        pane.handle_event(Event::MouseWheel {
            delta: &MouseScrollDelta::PixelDelta(PhysicalPosition::new(
                0.0,
                -f64::from(top_inset + clipped),
            )),
            phase: TouchPhase::Moved,
            source: ScrollSource::Touchpad,
        });
        pane.layout(fonts, BOUNDS).unwrap();
        pane
    }
}

fn primary_button(
    pane: &mut dyn Widget<()>,
    window: &Window,
    state: ElementState,
    position: Point,
) {
    pane.handle_event(Event::MouseInput {
        state,
        button: MouseButton::Left,
        window,
        position: Some(position),
        click_settings: ClickSettings::SINGLE,
    });
}

#[track_caller]
fn press_clipped_control(
    pane: &mut dyn Widget<()>,
    kind: Pane,
    window: &Window,
    clipped: f32,
) -> (Point, Rect) {
    let position = kind.press_position(clipped);
    pane.handle_event(Event::PointerPosition { position });
    // AppKit owns scrolling animation on macOS. A wheel step in the
    // windowless fixture would move the clipped target immediately there.
    // Where the app glides, queue a notch to check that the press cancels it.
    if wheel::GLIDES {
        pane.handle_event(Event::MouseWheel {
            delta: &MouseScrollDelta::wheel_steps(0.0, -1.0),
            phase: TouchPhase::Moved,
            source: ScrollSource::Wheel,
        });
        assert!(
            pane.frame_request().animation,
            "{kind:?} did not start gliding"
        );
    }

    primary_button(pane, window, ElementState::Pressed, position);
    assert!(!pane.frame_request().animation, "{kind:?} kept gliding");
    let original = pane
        .focused_rect()
        .expect("press focuses the visible control");
    assert!(original.contains(position));
    assert!((kind.clip_top() - original.top - clipped).abs() < 0.01);
    (position, original)
}

#[track_caller]
fn release_clipped_control(
    pane: &mut dyn Widget<()>,
    fonts: &FontContext,
    window: &Window,
    position: Point,
    release_at: Point,
) {
    // A redraw can land while the mouse is held. Refresh hover at the real
    // pointer position just as a frame does after placing the children.
    pane.layout(fonts, BOUNDS).unwrap();
    pane.handle_event(Event::PointerPosition { position });
    // The native button packet may arrive without a separate motion packet.
    primary_button(pane, window, ElementState::Released, release_at);
    pane.layout(fonts, BOUNDS).unwrap();
}

fn release_points(kind: Pane, clipped: f32) -> [Point; 3] {
    let position = kind.press_position(clipped);
    [
        position,
        Point::new(position.x, BOUNDS.center_y()),
        // The child contains this point but the visible viewport does not.
        Point::new(position.x, kind.clip_top() - clipped * 0.5),
    ]
}

#[test]
fn clipped_toggle_activates_once_at_the_original_pointer_position() {
    let fonts = FontContext::new(FontMgr::new());
    let window = Window::for_widget_test();

    for kind in PANES {
        for clipped in CLIPPED_AMOUNTS {
            for release_at in release_points(kind, clipped) {
                let handle = ToggleHandle::new(false);
                let toggle =
                    Toggle::new_with_style("", handle.clone(), Appearance::Dark.toggle_style());
                let mut pane = kind.fixture(&fonts, toggle, clipped);

                let (position, original) =
                    press_clipped_control(&mut *pane, kind, &window, clipped);
                assert!(!handle.get(), "{kind:?} toggled on press");
                release_clipped_control(&mut *pane, &fonts, &window, position, release_at);
                assert_eq!(
                    handle.get(),
                    release_at == position,
                    "{kind:?}, clipped by {clipped}"
                );
                assert_eq!(
                    pane.focused_rect(),
                    Some(original),
                    "{kind:?} moved the control"
                );
            }
        }
    }
}

#[test]
fn clipped_dropdown_opens_only_on_release_at_its_layout_anchor() {
    let fonts = FontContext::new(FontMgr::new());
    let window = Window::for_popup_test();

    for kind in PANES {
        for clipped in CLIPPED_AMOUNTS {
            for release_at in release_points(kind, clipped) {
                let queue = PopupCommandQueue::new();
                let dropdown = Dropdown::with_overlay_style(
                    DropdownHandle::new(["fixture.item"], Some(0)),
                    "fixture.placeholder",
                    Appearance::Dark.dropdown_style(),
                    &queue.producer(),
                );
                let mut pane = kind.fixture(&fonts, dropdown, clipped);

                let (position, anchor) = press_clipped_control(&mut *pane, kind, &window, clipped);
                assert!(queue.drain().is_empty(), "{kind:?} opened on press");
                release_clipped_control(&mut *pane, &fonts, &window, position, release_at);
                let commands = queue.drain();
                if release_at != position {
                    assert!(commands.is_empty(), "{kind:?} opened after dragging away");
                } else {
                    assert!(
                        matches!(
                            commands.as_slice(),
                            [PopupCommand::Open { popup: PopupOpen::Dropdown { request, .. } }]
                                if request.anchor.rect == anchor
                        ),
                        "{kind:?} should open once at the original anchor, clipped by {clipped}"
                    );
                }
                assert_eq!(
                    pane.focused_rect(),
                    Some(anchor),
                    "{kind:?} moved the control"
                );
            }
        }
    }
}

#[test]
fn keyboard_focus_still_reveals_a_clipped_control() {
    let fonts = FontContext::new(FontMgr::new());

    for kind in PANES {
        let toggle = Toggle::new_with_style(
            "",
            ToggleHandle::new(false),
            Appearance::Dark.toggle_style(),
        );
        let mut pane = kind.fixture(&fonts, toggle, CLIPPED_AMOUNTS[0]);
        // This is the viewport entry point the parent uses when Tab enters
        // the pane from outside its focus group.
        assert!(pane.focus_first());
        pane.layout(&fonts, BOUNDS).unwrap();

        let focused = pane.focused_rect().expect("Tab reaches the control");
        assert!(
            focused.top >= kind.clip_top(),
            "{kind:?} did not reveal focus"
        );
    }
}
