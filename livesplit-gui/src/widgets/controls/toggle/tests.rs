//! Windowless constructor compatibility, switch semantics and captured paint.
//!
//! Independent handles compare the explicit constructor with the fluent replacement
//! path. Tests own CPU fonts/surfaces and settle clocks explicitly; they publish
//! no global appearance and create no native windows or entrance animations.

use crate::{
    AccessibilityBuilder, NativeSwitch,
    appearance::theme::{Appearance, Motion},
    graphics::{AlphaType, ColorType, ImageInfo, surfaces, text::FontMgr},
    interaction::events::{KeyEvent, KeyLocation, PhysicalKey},
    widgets::controls::toggle::*,
};
use accesskit::TreeId;
use std::time::Duration;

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

#[test]
fn a_switch_without_inline_text_centers_its_track_and_hit_target() {
    let fonts = FontContext::new(FontMgr::new());
    let style = custom_style(Appearance::Dark);
    let cell = Rect::from_xywh(12.0, 8.0, 240.0, 40.0);
    let mut switch: Toggle<()> = Toggle::new_with_style("", ToggleHandle::new(false), style);
    switch.layout(&fonts, cell).unwrap();
    let layout = switch.layout.unwrap();
    assert_eq!(layout.track_rect.center(), cell.center());
    assert_eq!(layout.rect, layout.track_rect);

    for (position, over_switch) in [
        (Point::new(cell.left + 1.0, cell.center_y()), false),
        (cell.center(), true),
    ] {
        switch.handle_event(Event::PointerPosition { position });
        assert_eq!(switch.hovered, over_switch);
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
        &ImageInfo::new((WIDTH, HEIGHT), ColorType::RGBA8888, AlphaType::Premul),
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
                physical_key: PhysicalKey::Unidentified,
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

#[test]
fn native_switch_clicks_apply_as_input_with_one_message() {
    let handle = ToggleHandle::new(false);
    let mut widget = Toggle::new_with_style("", handle.clone(), custom_style(Appearance::Dark))
        .with_message(MESSAGE);
    let own = NativeSwitch::for_slot(&widget.native);

    // AppKit only records the chosen value. Nothing applies it until the
    // runner delivers the click as input, and it needs no frame of its own.
    widget.native.set_mounted(true);
    widget.native.activate(true);
    assert!(!widget.frame_request().needs_frame());
    assert!(!handle.get());

    // Another toggle's click leaves this one's pending click alone.
    let update = widget.handle_event(Event::NativeSwitchActivated(NativeSwitch::unowned()));
    assert_eq!(update.message, None);
    assert!(widget.native.has_activation());

    let update = widget.handle_event(Event::NativeSwitchActivated(own));
    assert!(handle.get());
    assert_eq!(update.message, Some(MESSAGE));
    assert!(update.needs_redraw);
    assert_eq!(widget.visual_progress, 1.0);
    assert!(widget.animation.is_none());
    assert!(!widget.native.has_activation());

    // Another delivery without a new click changes nothing.
    let update = widget.handle_event(Event::NativeSwitchActivated(own));
    assert_eq!(update.message, None);
    assert!(!update.needs_redraw);

    // A native value that already matches the handle sends no message.
    widget.native.activate(true);
    let update = widget.handle_event(Event::NativeSwitchActivated(own));
    assert_eq!(update.message, None);
    assert!(!widget.native.has_activation());
}

#[test]
fn two_pending_native_clicks_reach_only_their_own_toggles() {
    let first_handle = ToggleHandle::new(false);
    let second_handle = ToggleHandle::new(false);
    let mut first =
        Toggle::new_with_style("", first_handle.clone(), custom_style(Appearance::Dark))
            .with_message(MESSAGE);
    let mut second =
        Toggle::new_with_style("", second_handle.clone(), custom_style(Appearance::Dark))
            .with_message(MESSAGE);
    first.native.activate(true);
    second.native.activate(true);

    // The first click's event changes only the first toggle, so the
    // application synchronizes that change before the second is applied.
    let event = Event::NativeSwitchActivated(NativeSwitch::for_slot(&first.native));
    assert_eq!(first.handle_event(event.clone()).message, Some(MESSAGE));
    assert_eq!(second.handle_event(event).message, None);
    assert!(first_handle.get());
    assert!(!second_handle.get());
    assert!(second.native.has_activation());

    let event = Event::NativeSwitchActivated(NativeSwitch::for_slot(&second.native));
    assert_eq!(first.handle_event(event.clone()).message, None);
    assert_eq!(second.handle_event(event).message, Some(MESSAGE));
    assert!(second_handle.get());
}

#[test]
fn only_painted_toggles_publish_their_track_within_the_visible_clip() {
    let fonts = FontContext::new(FontMgr::new());
    let handle = ToggleHandle::new(true);
    let mut widget: Toggle<u8> =
        Toggle::new_with_style("module.label", handle, custom_style(Appearance::Light));
    let measure = widget
        .measure(&fonts, WIDTH as f32 - INSET * 2.0)
        .expect("the switch measures");
    let bounds = Rect::from_xywh(INSET, INSET, measure.width, measure.height);
    widget.layout(&fonts, bounds).expect("the switch lays out");
    let clip = Rect::from_xywh(0.0, INSET + 4.0, WIDTH as f32, HEIGHT as f32);
    widget.set_viewport(clip);

    let mut frame = SwitchFrame::default();
    widget.handle_event(Event::PresentNativeSwitches(&frame));
    assert!(
        frame.projections().is_empty(),
        "an unpainted toggle has no visible track to cover"
    );

    paint(&mut widget, &fonts);
    widget.handle_event(Event::PresentNativeSwitches(&frame));
    let published = frame.projections();
    assert_eq!(published.len(), 1);
    let geometry = published[0].geometry;
    assert_eq!(geometry.track, widget.layout.expect("laid out").track_rect);
    assert_eq!(geometry.viewport, clip);
    assert!(geometry.on);
    assert!(Rc::ptr_eq(&published[0].slot, &widget.native));
    published.clear();

    // Publication consumes the paint, so a later frame without one is empty.
    widget.handle_event(Event::PresentNativeSwitches(&frame));
    assert!(frame.projections().is_empty());
}

#[test]
fn a_mounted_native_switch_replaces_the_painted_track_but_not_the_label() {
    let fonts = FontContext::new(FontMgr::new());
    let mut widget: Toggle<u8> = Toggle::new_with_style(
        "module.label",
        ToggleHandle::new(true),
        custom_style(Appearance::Dark),
    );
    let measure = widget
        .measure(&fonts, WIDTH as f32 - INSET * 2.0)
        .expect("the switch measures");
    widget
        .layout(
            &fonts,
            Rect::from_xywh(INSET, INSET, measure.width, measure.height),
        )
        .expect("the switch lays out");
    let track = widget.layout.expect("laid out").track_rect;
    let painted_track = |pixels: &[u8]| {
        let (x, y) = (track.center_x() as usize, track.center_y() as usize);
        pixels[y * ROW_BYTES + x * 4 + 3] != 0
    };

    let retained = paint(&mut widget, &fonts);
    assert!(painted_track(&retained));

    widget.native.set_mounted(true);
    let native = paint(&mut widget, &fonts);
    assert!(!painted_track(&native), "AppKit draws the track itself");
    let label = widget.layout.expect("laid out").label_rect;
    let label_ink = |pixels: &[u8]| {
        (label.top as usize..label.bottom as usize)
            .flat_map(|y| (label.left as usize..label.right as usize).map(move |x| (x, y)))
            .filter(|&(x, y)| pixels[y * ROW_BYTES + x * 4 + 3] != 0)
            .count()
    };
    assert_eq!(label_ink(&native), label_ink(&retained));
}
