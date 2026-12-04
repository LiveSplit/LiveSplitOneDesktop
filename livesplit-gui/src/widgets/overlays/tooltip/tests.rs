//! Windowless tooltip construction, child forwarding and deadline compatibility.
//!
//! Fixtures own CPU fonts/surfaces and UI-thread observations. They settle hover
//! clocks explicitly and create no native windows. Publication tests own their
//! queues; paint fixtures need no live consumer. Native focus belongs to the runtime.

use crate::{
    appearance::theme::Appearance,
    graphics::{AlphaType, Color, ColorType, ImageInfo, Point, surfaces, text::FontMgr},
    interaction::events::{ElementState, Key, KeyEvent, KeyLocation, NamedKey, PhysicalKey},
    popup as popup_runtime,
    widgets::{Spacer, Toggle, ToggleHandle, overlays::tooltip::*},
};
use accesskit::{Action, ActionRequest, Role, TreeId};
use std::{cell::Cell, ptr, rc::Rc, time::Instant};

// Bounded logical viewport and child bounds keep paint fixtures small and avoid
// platform-dependent preferred child sizes changing their placement.
const WIDTH: i32 = 480;
const HEIGHT: i32 = 100;
const ROW_BYTES: usize = WIDTH as usize * 4;
const INSET: f32 = 8.0;
const CHILD_WIDTH: f32 = 300.0;
const CHILD_HEIGHT: f32 = 42.0;
// Distinct delays expose accidental default substitution and deadline ordering.
const HOVER_DELAY: Duration = Duration::from_millis(80);
const SHORT_DELAY: Duration = Duration::from_millis(20);
const CHILD_DELAY: Duration = Duration::from_millis(10);
const LATE_CHILD_DELAY: Duration = Duration::from_millis(200);
const MESSAGE: u8 = 7;

fn bounds() -> Rect {
    Rect::from_xywh(INSET, INSET, CHILD_WIDTH, CHILD_HEIGHT)
}

#[test]
fn a_tooltip_keeps_its_help_when_its_child_caption_is_clipped() {
    use crate::widgets::{Button, ButtonData, LabelHit};

    #[derive(Clone)]
    struct Caption(&'static str);
    impl ButtonData for Caption {
        fn label(&self) -> &str {
            self.0
        }
    }

    let queue = crate::PopupCommandQueue::new();
    let fonts = FontContext::new(FontMgr::new());
    let style = Appearance::Dark.button_style();
    let caption = "fixture.long caption with several words";
    let mut button = Tooltip::with_overlay_style(
        Button::with_style(Caption(caption), style),
        "fixture.help",
        Appearance::Dark.tooltip_style(),
        &queue.producer(),
    );
    let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT)).unwrap();
    for (width, expected) in [
        (60.0, format!("{caption}\nfixture.help")),
        (460.0, "fixture.help".into()),
    ] {
        let rect = Rect::from_wh(width, CHILD_HEIGHT);
        button.layout(&fonts, rect).unwrap();
        button.draw(surface.canvas(), &fonts, false).unwrap();
        button.handle_event(Event::PointerPosition {
            position: rect.center(),
        });
        let reported_to_window = LabelHit::inspect(
            rect.center(),
            &fonts,
            |hit| {
                button.handle_event(Event::InspectLabel(hit));
            },
            |_, _| {},
        );
        assert!(!reported_to_window);
        assert_eq!(button.state.text, expected);
        let published = tree(&button);
        let (_, node) = published
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::Button)
            .unwrap();
        assert_eq!(node.label(), Some(caption));
        assert_eq!(node.description(), Some("fixture.help"));
        assert!(
            !published
                .nodes
                .iter()
                .any(|(_, n)| n.role() == Role::Tooltip)
        );
        assert!(button.frame_request().deadline.is_some());
    }
}

#[test]
fn tooltip_close_uses_its_supplied_queue_and_clears_visibility_after_consumer_drop() {
    use crate::popup::{PopupCommand, PopupCommandQueue};

    let commands = PopupCommandQueue::new();
    let independent = PopupCommandQueue::new();

    let mut tooltip = Tooltip::with_overlay_style(
        Spacer::new(0.0),
        "fixture.tooltip",
        Appearance::Dark.tooltip_style(),
        &commands.producer(),
    );

    // Emulate a visible request without creating a native popup or owner window.
    tooltip.state.popup_visible = true;
    let update = Widget::<()>::handle_event(&mut tooltip, Event::CursorLeft);
    assert!(update.needs_redraw);
    assert!(!tooltip.state.popup_visible);
    assert!(matches!(
        &commands.drain()[..],
        [PopupCommand::Close { .. }]
    ));
    assert!(independent.drain().is_empty());
    drop(commands);
    tooltip.state.popup_visible = true;
    let update = Widget::<()>::handle_event(&mut tooltip, Event::Focused(false));
    assert!(update.needs_redraw);
    assert!(!tooltip.state.popup_visible);
    assert!(independent.drain().is_empty());
}

fn style(appearance: Appearance) -> TooltipStyle {
    let mut style = appearance.tooltip_style();
    // Logical-pixel metrics exercise captured tooltip measurement and wrapping.
    style.delay = TooltipDelay::Fixed(HOVER_DELAY);
    style.font_size = 17.0;
    style.max_width = 230.0;
    style.padding_x = 13.0;
    style.padding_y = 7.0;
    style.offset_y = 9.0;
    style
}

fn child(appearance: Appearance) -> Toggle<u8> {
    let mut style = appearance.toggle_style();
    // Child activation is synchronous; hover deadlines remain the only clock in
    // these paint comparisons, so no sleep or native frame event is necessary.
    style.animation_duration = Duration::ZERO;
    Toggle::new_with_style("module.選択", ToggleHandle::new(false), style).with_message(MESSAGE)
}

fn paint(widget: &mut Tooltip<u8>, fonts: &FontContext) -> Vec<u8> {
    let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT))
        .expect("the bounded tooltip child CPU surface allocates");
    surface.canvas().clear(Color::TRANSPARENT);
    widget
        .draw(surface.canvas(), fonts, false)
        .expect("the tooltip child draws on CPU");
    let mut pixels = vec![0; ROW_BYTES * HEIGHT as usize];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new((WIDTH, HEIGHT), ColorType::RGBA8888, AlphaType::Premul),
        &mut pixels,
        ROW_BYTES,
        (0, 0),
    ));
    pixels
}

fn tree<M>(widget: &Tooltip<M>) -> accesskit::TreeUpdate {
    let mut builder =
        AccessibilityBuilder::new("fixture", Rect::from_wh(WIDTH as f32, HEIGHT as f32));
    let mut nodes = Vec::new();
    widget.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    builder.finish(nodes).into_parts().0
}

fn assert_same(actual: &mut Tooltip<u8>, reference: &mut Tooltip<u8>, fonts: &FontContext) {
    assert!(
        paint(actual, fonts) == paint(reference, fonts),
        "tooltip child paint matches the fluent replacement path"
    );

    assert_eq!(actual.state.popup_size, reference.state.popup_size);
    assert_eq!(actual.state.rect, reference.state.rect);
    assert_eq!(actual.state.text, reference.state.text);

    assert_eq!(
        actual.state.style.background,
        reference.state.style.background
    );

    assert_eq!(actual.state.style.border, reference.state.style.border);
    assert_eq!(actual.state.style.text, reference.state.style.text);
    assert_eq!(actual.state.style.offset_y, reference.state.style.offset_y);
    assert_eq!(actual.frame_request(), reference.frame_request());
    assert_eq!(actual.has_focus(), reference.has_focus());
    assert_eq!(actual.focused_rect(), reference.focused_rect());
    assert_eq!(actual.cursor_icon(), reference.cursor_icon());
    let actual_tree = tree(actual);
    let reference_tree = tree(reference);
    assert_eq!(actual_tree.focus, reference_tree.focus);
    assert_eq!(actual_tree.nodes.len(), reference_tree.nodes.len());

    for ((_, actual), (_, expected)) in actual_tree.nodes.iter().zip(&reference_tree.nodes) {
        assert_eq!(actual.role(), expected.role());
        assert_eq!(actual.bounds(), expected.bounds());
        assert_eq!(actual.label(), expected.label());
        assert_eq!(actual.toggled(), expected.toggled());
    }
}

#[test]
fn explicit_style_matches_original_measurement_child_forwarding_and_hover_deadlines() {
    let fonts = FontContext::new(FontMgr::new());

    let key = KeyEvent {
        physical_key: PhysicalKey::Unidentified,
        logical_key: Key::Named(NamedKey::Enter),
        text: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
        key_without_modifiers: Key::Named(NamedKey::Enter),
        text_with_all_modifiers: None,
    };

    for appearance in [Appearance::Dark, Appearance::Light] {
        for text in ["", "module.説明 module.long-help module.additional-help"] {
            let mut actual = Tooltip::with_overlay_style(
                child(appearance),
                text,
                style(appearance),
                &popup_runtime::PopupCommandQueue::new().producer(),
            );

            let mut reference = Tooltip::with_overlay_style(
                child(appearance),
                text,
                Appearance::Dark.tooltip_style(),
                &popup_runtime::PopupCommandQueue::new().producer(),
            )
            .with_style(style(appearance));
            let measure = actual
                .measure(&fonts, WIDTH as f32)
                .expect("the explicit tooltip measures");
            let expected = reference
                .measure(&fonts, WIDTH as f32)
                .expect("the replacement tooltip measures");

            assert_eq!(
                (measure.width, measure.height),
                (expected.width, expected.height)
            );

            for widget in [&mut actual, &mut reference] {
                widget
                    .layout(&fonts, bounds())
                    .expect("the tooltip child lays out");

                assert!(
                    !widget.state.hovered
                        && !widget.state.popup_visible
                        && widget.state.hover_started_at.is_none()
                );

                assert_eq!(widget.frame_request(), FrameRequest::default());
            }

            assert_same(&mut actual, &mut reference, &fonts);
            let now = Instant::now();

            for widget in [&mut actual, &mut reference] {
                let update = widget.handle_event(Event::PointerPosition {
                    position: Point::new(10.0, 10.0),
                });

                assert!(
                    update.message.is_none()
                        && widget.state.hovered
                        && widget.state.hover_started_at.is_some()
                );

                // Align clocks after real pointer forwarding without sleeping or
                // manufacturing a frame event that requires a native window.
                widget.state.start_hover(now);

                assert_eq!(
                    widget.frame_request(),
                    FrameRequest::deadline((!text.is_empty()).then_some(now + HOVER_DELAY))
                );

                assert!(widget.focus_first());
                let update = widget.handle_event(Event::KeyboardInput(&key));
                assert_eq!(update.message, Some(MESSAGE));
                assert!(update.needs_redraw);
            }

            assert_same(&mut actual, &mut reference, &fonts);

            for widget in [&mut actual, &mut reference] {
                let target_node = tree(widget)
                    .nodes
                    .into_iter()
                    .find(|(_, node)| node.role() == Role::Switch)
                    .map(|(id, _)| id)
                    .expect("the tooltip forwards the child's accessible switch");

                let update = widget.handle_accessibility_action(
                    &[],
                    &ActionRequest {
                        action: Action::Click,
                        target_tree: TreeId::ROOT,
                        target_node,
                        data: None,
                    },
                );

                assert_eq!(update.message, Some(MESSAGE));
                widget.handle_event(Event::CursorLeft);

                assert!(
                    !widget.state.hovered
                        && !widget.state.popup_visible
                        && widget.state.hover_started_at.is_none()
                );

                assert_eq!(widget.frame_request(), FrameRequest::default());
            }

            assert_same(&mut actual, &mut reference, &fonts);
        }
    }
}

// These observations are owned by the fixture on one UI thread. The child keeps
// only Cell handles, with no reference back to its wrapper or strong cycle.
struct ObservedChild {
    frame: Rc<Cell<FrameRequest>>,
    drops: Rc<Cell<usize>>,
}

impl Widget for ObservedChild {
    fn handle_event(&mut self, _event: Event<'_>) -> Update<()> {
        Update::none()
    }

    fn frame_request(&self) -> FrameRequest {
        self.frame.get()
    }
}

impl Drop for ObservedChild {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

#[test]
fn fluent_style_and_delay_replacement_preserve_child_state_and_merge_live_deadlines() {
    let fonts = FontContext::new(FontMgr::new());
    let now = Instant::now();
    let frame = Rc::new(Cell::new(FrameRequest::new(
        true,
        Some(now + LATE_CHILD_DELAY),
    )));
    let drops = Rc::new(Cell::new(0));

    let mut widget = Tooltip::with_overlay_style(
        ObservedChild {
            frame: frame.clone(),
            drops: drops.clone(),
        },
        "module.help",
        style(Appearance::Dark),
        &popup_runtime::PopupCommandQueue::new().producer(),
    );

    widget
        .measure(&fonts, WIDTH as f32)
        .expect("the tooltip measures");
    widget
        .layout(&fonts, bounds())
        .expect("the tooltip lays out");
    widget.handle_event(Event::PointerPosition {
        position: Point::new(10.0, 10.0),
    });
    widget.state.start_hover(now);
    let child = ptr::from_ref(widget.child.as_ref());
    let popup_size = widget.state.popup_size;
    widget = widget
        .with_style(style(Appearance::Light))
        .with_delay(SHORT_DELAY);
    assert!(ptr::eq(child, widget.child.as_ref()));
    assert_eq!(drops.get(), 0);
    assert_eq!(widget.state.rect, bounds());
    assert_eq!(widget.state.popup_size, popup_size);
    assert_eq!(widget.state.text, "module.help");
    assert!(widget.state.hovered && !widget.state.popup_visible);
    assert_eq!(widget.state.hover_started_at, Some(now));

    assert_eq!(
        widget.frame_request(),
        FrameRequest::new(true, Some(now + SHORT_DELAY))
    );

    frame.set(FrameRequest::new(true, Some(now + CHILD_DELAY)));
    assert_eq!(widget.frame_request(), frame.get());
    widget = widget.with_delay(Duration::ZERO);

    assert_eq!(widget.frame_request(), FrameRequest::new(true, Some(now)));

    widget.state.set_text("");
    assert_eq!(widget.frame_request(), frame.get());
    widget.measure(&fonts, WIDTH as f32).unwrap();
    assert_eq!(widget.frame_request(), frame.get());
    widget.handle_event(Event::CursorLeft);
    assert_eq!(widget.frame_request(), frame.get());
    drop(widget);
    assert_eq!(drops.get(), 1);
}

struct ObservedText {
    child_drops: Rc<Cell<usize>>,
    conversions: Rc<Cell<usize>>,
}

impl From<ObservedText> for String {
    fn from(text: ObservedText) -> Self {
        assert_eq!(
            text.child_drops.get(),
            0,
            "the child remains owned during caller conversion"
        );

        text.conversions.set(text.conversions.get() + 1);
        "module.help".to_owned()
    }
}

#[test]
fn constructor_converts_text_once_and_retains_the_child_until_wrapper_drop() {
    for appearance in [Appearance::Dark, Appearance::Light] {
        let drops = Rc::new(Cell::new(0));
        let conversions = Rc::new(Cell::new(0));

        let child = ObservedChild {
            frame: Rc::new(Cell::new(FrameRequest::default())),
            drops: drops.clone(),
        };

        let text = ObservedText {
            child_drops: drops.clone(),
            conversions: conversions.clone(),
        };

        let widget = Tooltip::with_overlay_style(
            child,
            text,
            style(appearance),
            &popup_runtime::PopupCommandQueue::new().producer(),
        );

        assert_eq!(conversions.get(), 1);
        assert_eq!(drops.get(), 0);
        assert_eq!(widget.state.text, "module.help");
        assert!(widget.state.rect.is_empty() && widget.state.popup_size == (0.0, 0.0));

        assert!(
            !widget.state.hovered
                && !widget.state.popup_visible
                && widget.state.hover_started_at.is_none()
        );

        assert_eq!(widget.frame_request(), FrameRequest::default());
        drop(widget);
        assert_eq!(drops.get(), 1);
    }
}
