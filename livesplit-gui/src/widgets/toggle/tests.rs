//! Windowless constructor compatibility, switch semantics and captured paint.
//!
//! Independent handles compare the explicit constructor with the fluent replacement
//! path. Tests own CPU fonts/surfaces and settle clocks explicitly; they publish
//! no global appearance and create no native windows or entrance animations.

use crate::{
    AccessibilityBuilder,
    theme::{Appearance, Motion},
    widgets::toggle::*,
};
use accesskit::TreeId;
use skia_safe::{AlphaType, ColorType, FontMgr, ImageInfo, surfaces};
use std::time::Duration;
use winit::{
    event::KeyEvent,
    keyboard::{KeyLocation, NativeKeyCode, PhysicalKey},
};

// Bounded logical viewport for a custom switch plus an authored Unicode label.
const WIDTH: i32 = 480;
const HEIGHT: i32 = 100;
const ROW_BYTES: usize = WIDTH as usize * 4;
const INSET: f32 = 8.0;
// A nonzero, short transition distinguishes settled paint from in-flight frames.
const TRANSITION: Duration = Duration::from_millis(80);
const MESSAGE: u8 = 7;

#[test]
fn reduced_motion_settles_switches_and_cancels_frame_demand() {
    for appearance in [Appearance::Dark, Appearance::Light] {
        let handle = ToggleHandle::new(false);
        let mut widget: Toggle<()> =
            Toggle::new_with_style("", handle.clone(), appearance.toggle_style());
        widget.focus_first();
        handle.toggle();
        widget.start_animation_to_current_state(Instant::now());
        assert!(widget.frame_request().animation);

        let reduced = appearance.with_motion(Motion::Reduced).toggle_style();
        assert_eq!(reduced.animation_duration, Duration::ZERO);
        widget = widget.with_style(reduced);
        assert_eq!(widget.visual_progress, 1.0);
        assert_eq!(widget.frame_request(), FrameRequest::default());
        assert!(widget.focused && widget.focus_visible);

        // Shared-handle changes take the same path as direct input and do not
        // leave a latent animation deadline when decorative motion is disabled.
        handle.toggle();
        widget.sync_animation(Instant::now());
        assert_eq!(widget.visual_progress, 0.0);
        assert_eq!(widget.frame_request(), FrameRequest::default());

        widget = widget.with_style(appearance.toggle_style());
        assert_eq!(widget.frame_request(), FrameRequest::default());
        handle.toggle();
        widget.start_animation_to_current_state(Instant::now());
        assert!(widget.frame_request().animation);
    }
}

fn custom_style(appearance: Appearance) -> ToggleStyle {
    let mut style = appearance.toggle_style();
    // Distinct logical-pixel metrics expose accidental default substitution.
    style.track_width = 54.0;
    style.track_height = 26.0;
    style.thumb_inset = 3.0;
    style.label_gap = 9.0;
    style.border_width = 1.5;
    style.focused_border_width = 2.5;
    style.animation_duration = TRANSITION;
    style
}

fn paint(widget: &mut Toggle<u8>, fonts: &FontContext) -> Vec<u8> {
    let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT))
        .expect("the bounded switch CPU surface allocates");
    surface.canvas().clear(Color::TRANSPARENT);
    widget
        .draw(surface.canvas(), fonts, false)
        .expect("the switch draws on CPU");
    let mut pixels = vec![0; ROW_BYTES * HEIGHT as usize];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new(
            (WIDTH, HEIGHT),
            ColorType::RGBA8888,
            AlphaType::Premul,
            None
        ),
        &mut pixels,
        ROW_BYTES,
        (0, 0),
    ));
    pixels
}

fn tree(widget: &Toggle<u8>) -> accesskit::TreeUpdate {
    let mut builder =
        AccessibilityBuilder::new("fixture", Rect::from_wh(WIDTH as f32, HEIGHT as f32));
    let mut nodes = Vec::new();
    widget.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    builder.finish(nodes).into_parts().0
}

fn assert_same(actual: &mut Toggle<u8>, reference: &mut Toggle<u8>, fonts: &FontContext) {
    assert!(
        paint(actual, fonts) == paint(reference, fonts),
        "switch paint matches the fluent replacement path"
    );

    assert_eq!(actual.frame_request(), reference.frame_request());
    assert_eq!(actual.focused_rect(), reference.focused_rect());
    assert_eq!(actual.cursor_icon(), reference.cursor_icon());
    let actual_tree = tree(actual);
    let reference_tree = tree(reference);
    assert_eq!(actual_tree.focus, reference_tree.focus);
    assert_eq!(actual_tree.nodes.len(), reference_tree.nodes.len());

    for ((_, actual), (_, expected)) in actual_tree.nodes.iter().zip(&reference_tree.nodes) {
        assert_eq!(actual.role(), expected.role());
        assert_eq!(actual.label(), expected.label());
        assert_eq!(actual.bounds(), expected.bounds());
        assert_eq!(actual.toggled(), expected.toggled());
    }
}

#[test]
fn explicit_style_matches_original_paint_layout_keyboard_and_accessibility() {
    let fonts = FontContext::new(FontMgr::new());

    for appearance in [Appearance::Dark, Appearance::Light] {
        for initial in [false, true] {
            let style = custom_style(appearance);
            let mut actual =
                Toggle::new_with_style("module.選択", ToggleHandle::new(initial), style.clone())
                    .with_accessibility_label("module.accessible")
                    .with_message(MESSAGE);
            let mut reference = Toggle::new_with_style(
                "module.選択",
                ToggleHandle::new(initial),
                Appearance::Dark.toggle_style(),
            )
            .with_style(style)
            .with_accessibility_label("module.accessible")
            .with_message(MESSAGE);
            assert_eq!(actual.visual_progress, if initial { 1.0 } else { 0.0 });
            assert!(actual.animation.is_none() && !actual.frame_request().animation);
            let actual_measure = actual
                .measure(&fonts, WIDTH as f32 - INSET * 2.0)
                .expect("the explicit switch measures");
            let reference_measure = reference
                .measure(&fonts, WIDTH as f32 - INSET * 2.0)
                .expect("the replacement switch measures");

            assert_eq!(
                (actual_measure.width, actual_measure.height),
                (reference_measure.width, reference_measure.height)
            );

            let bounds = Rect::from_xywh(INSET, INSET, actual_measure.width, actual_measure.height);
            actual
                .layout(&fonts, bounds)
                .expect("the explicit switch lays out");
            reference
                .layout(&fonts, bounds)
                .expect("the replacement switch lays out");
            assert_same(&mut actual, &mut reference, &fonts);
            let position = Point::new(INSET + 1.0, INSET + 1.0);

            for widget in [&mut actual, &mut reference] {
                let update = widget.handle_event(Event::PointerPosition { position });
                assert!(update.needs_redraw && update.message.is_none());
                assert!(widget.focus_first());
            }

            assert_same(&mut actual, &mut reference, &fonts);

            let key = KeyEvent {
                physical_key: PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
                logical_key: Key::Named(NamedKey::Enter),
                text: None,
                location: KeyLocation::Standard,
                state: ElementState::Pressed,
                repeat: false,
                key_without_modifiers: Key::Named(NamedKey::Enter),
                text_with_all_modifiers: None,
            };

            for widget in [&mut actual, &mut reference] {
                let update = widget.handle_event(Event::KeyboardInput(&key));
                assert_eq!(update.message, Some(MESSAGE));
                assert!(update.needs_redraw && widget.frame_request().animation);
                assert_eq!(widget.handle.get(), !initial);
            }

            // Advance past both starts without sleeping or requiring a Window
            // for a frame event. Identical targets then have deterministic paint.
            let settled = Instant::now() + TRANSITION;
            actual.sync_animation(settled);
            reference.sync_animation(settled);
            assert_same(&mut actual, &mut reference, &fonts);

            for widget in [&mut actual, &mut reference] {
                let target_node = tree(widget)
                    .nodes
                    .into_iter()
                    .find(|(_, node)| node.role() == Role::Switch)
                    .map(|(id, _)| id)
                    .expect("the laid-out switch exposes its accessible node");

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
                assert_eq!(widget.handle.get(), initial);
            }

            let settled = Instant::now() + TRANSITION;
            actual.sync_animation(settled);
            reference.sync_animation(settled);
            assert_same(&mut actual, &mut reference, &fonts);
            assert!(!actual.frame_request().animation);
        }
    }
}

struct ChangingLabel(ToggleHandle);

impl From<ChangingLabel> for String {
    fn from(label: ChangingLabel) -> Self {
        label.0.toggle();
        "module.label".to_owned()
    }
}

#[test]
fn constructor_samples_progress_before_caller_label_conversion() {
    for appearance in [Appearance::Dark, Appearance::Light] {
        let handle = ToggleHandle::new(false);
        let label = ChangingLabel(handle.clone());
        let widget: Toggle<()> = Toggle::new_with_style(label, handle, custom_style(appearance));
        assert_eq!(widget.label, "module.label");
        assert!(widget.handle.get());
        assert_eq!(widget.visual_progress, 0.0);
        assert!(widget.animation.is_none() && widget.layout.is_none());
        assert!(!widget.focused && !widget.focus_visible && !widget.hovered && !widget.pressed);
    }
}

#[test]
fn fluent_style_replacement_preserves_existing_focus_gesture_and_animation_state() {
    let fonts = FontContext::new(FontMgr::new());
    let mut widget = Toggle::new_with_style(
        "module.label",
        ToggleHandle::new(false),
        custom_style(Appearance::Dark),
    )
    .with_accessibility_label("module.accessible")
    .with_message(MESSAGE);
    let bounds = Rect::from_xywh(INSET, INSET, 300.0, 32.0);
    widget
        .layout(&fonts, bounds)
        .expect("the retained switch lays out");
    widget.focus_first();
    widget.handle_event(Event::PointerPosition {
        position: Point::new(10.0, 10.0),
    });
    widget.handle.toggle();
    widget.start_animation_to_current_state(Instant::now());
    widget.pressed = true;
    let progress = widget.visual_progress;
    let animation = widget
        .animation
        .map(|a| (a.started_at, a.from_progress, a.to_progress));
    let cursor = widget.cursor_position;
    widget = widget.with_style(custom_style(Appearance::Light));
    assert_eq!(widget.visual_progress, progress);

    assert_eq!(
        widget
            .animation
            .map(|a| (a.started_at, a.from_progress, a.to_progress)),
        animation
    );

    assert_eq!(widget.cursor_position, cursor);
    assert_eq!(widget.focused_rect(), Some(bounds));
    assert!(widget.focused && widget.focus_visible && widget.hovered && widget.pressed);
    assert!(widget.handle.get());
    assert_eq!(widget.message, Some(MESSAGE));

    assert_eq!(
        widget.accessibility_label.as_deref(),
        Some("module.accessible")
    );

    assert_eq!(
        widget.style.colors.track_off,
        Appearance::Light.toggle_style().colors.track_off
    );
}
