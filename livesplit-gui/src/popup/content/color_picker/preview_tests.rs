//! The preview offers its color on activation. Pointer hover, keyboard focus and
//! accessibility inspection must work without touching the desktop clipboard.

use crate::{
    AccessibilityBuilder, ClickSettings, FontContext, PopupCommandQueue,
    accesskit::{Action, Role},
    appearance::theme::{Appearance, Motion},
    graphics::{
        AlphaType, ColorType, ImageInfo, Point, Rect, Size, color::editing::ColorValue, surfaces,
        text::FontMgr,
    },
    interaction::events::{ElementState, MouseButton},
    popup::{
        PopupContent,
        content::color_picker::{
            ColorPickerPopup,
            channel::Channel,
            fields::model::ColorPickerMode,
            navigation::{ColorAction, Target},
            palette::{Palette, Preset},
        },
        drawing::material::Backdrop,
    },
    widgets::{ColorPickerLabels, ColorPickerPopupRequest},
};
use std::{rc::Rc, time::Instant};

const TRANSLUCENT: ColorValue = ColorValue::new(1.0, 0.0, 0.0, 0.5);

#[track_caller]
fn picker() -> (ColorPickerPopup, PopupCommandQueue) {
    let queue = PopupCommandQueue::new();
    let style = Appearance::Dark.color_picker_style();
    let request = ColorPickerPopupRequest {
        color: TRANSLUCENT,
        clipboard: Default::default(),
        labels: Rc::new(ColorPickerLabels::for_tests()),
        logical_width: f64::from(style.popup_width),
        style,
    };
    let mut picker = ColorPickerPopup::new(request, queue.producer());
    picker.prepare(&FontContext::new(FontMgr::new())).unwrap();
    (picker, queue)
}

#[test]
fn copy_is_reachable_at_rest_and_hover_tracks_only_the_circle() {
    let (mut picker, _queue) = picker();
    let height = picker.popup_height() as f32;
    let sample = picker.geometry().eyedropper_rect(height);
    let swatch = picker.geometry().preview_rect(height);
    assert!(sample.right < swatch.left);
    assert!(matches!(
        Target::at(&picker, swatch.center()),
        Some(Target::Action(ColorAction::Copy))
    ));

    let mut tree = AccessibilityBuilder::new("fixture", Rect::from_wh(300.0, height));
    let nodes = picker.accessibility_nodes(&mut tree);
    let (tree, _) = tree.finish(nodes).into_parts();
    let (_, button) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some(&picker.request.labels.copy_color))
        .unwrap();
    assert_eq!(button.role(), Role::ColorWell);
    assert_eq!(button.value(), Some("#FF000080"));
    assert!(button.supports_action(Action::Click));
    assert!(button.supports_action(Action::Focus));

    assert!(!picker.help.state.hovered);
    assert!(picker.move_pointer(swatch.center(), None).redraw_popup);
    assert!(picker.frame_request().deadline.is_some());
    assert!(picker.help.state.hovered);
    assert!(!picker.move_pointer(swatch.center(), None).redraw_popup);
    assert!(
        picker
            .move_pointer(Point::new(swatch.left, swatch.top), None)
            .redraw_popup
    );
    assert!(!picker.help.state.hovered);
    assert!(picker.frame_request().deadline.is_none());

    picker.tab(false);
    assert_eq!(
        picker.focused_target(),
        Some(Target::Channel(Channel::Saturation))
    );
    picker.tab(false);
    assert_eq!(
        picker.focused_target(),
        Some(Target::Action(ColorAction::Sample))
    );
    picker.tab(false);
    assert_eq!(
        picker.focused_target(),
        Some(Target::Action(ColorAction::Copy))
    );
    picker.tab(false);
    assert_eq!(picker.focused_target(), Some(Target::Channel(Channel::Hue)));
    assert_eq!(picker.current_color(), TRANSLUCENT);
}

#[test]
fn hovering_the_eyedropper_arms_its_own_help_and_leaving_cancels_it() {
    let (mut picker, _queue) = picker();
    let height = picker.popup_height() as f32;
    let sampler = picker.geometry().eyedropper_rect(height);
    let preview = picker.geometry().preview_rect(height);
    picker.move_pointer(preview.center(), None);
    assert!(picker.help.state.frame_request().deadline.is_some());

    picker.move_pointer(sampler.center(), None);
    let deadline = picker.frame_request().deadline.unwrap();
    assert_eq!(picker.help.state.text, picker.request.labels.eyedropper);
    assert_eq!(picker.help.state.rect, sampler);
    assert_eq!(picker.help.state.frame_request().deadline, Some(deadline));
    picker.move_pointer(sampler.center(), None);
    assert_eq!(picker.frame_request().deadline, Some(deadline));
    picker.handle_cursor_left();
    assert!(picker.frame_request().deadline.is_none());
}

/// Both the standalone and embedded editor paint through this path.
#[track_caller]
fn pixels(picker: &mut ColorPickerPopup, region: Rect) -> Vec<u8> {
    let width = picker.request.logical_width as f32;
    let height = picker.popup_height() as f32;
    let mut surface =
        surfaces::raster_n32_premul((width.ceil() as i32, height.ceil() as i32)).unwrap();
    let backdrop = Backdrop::for_content(
        picker.request.style.colors.popup_fill,
        Appearance::Dark,
        false,
    );
    picker
        .render_controls(
            surface.canvas(),
            &FontContext::new(FontMgr::new()),
            Size::new(width, height),
            false,
            Appearance::Dark,
            backdrop,
        )
        .unwrap();
    let info = ImageInfo::new(
        (region.width() as i32, region.height() as i32),
        ColorType::RGBA8888,
        AlphaType::Premul,
    );
    let stride = info.min_row_bytes();
    let mut pixels = vec![0; stride * info.height() as usize];
    assert!(surface.canvas().read_pixels(
        &info,
        &mut pixels,
        stride,
        (region.left as i32, region.top as i32)
    ));
    pixels
}

#[track_caller]
fn swatch_pixels(picker: &mut ColorPickerPopup) -> Vec<u8> {
    let rect = picker.geometry().preview_rect(picker.popup_height() as f32);
    pixels(
        picker,
        rect.with_inset((rect.width() * 0.25, rect.height() * 0.25)),
    )
}

#[test]
fn every_icon_offers_its_localized_name_as_soon_as_it_is_hovered() {
    let (mut picker, _queue) = picker();
    // The wide grid also includes the transparent swatch. Exercise the real
    // hit test so a missing tooltip on any row fails here.
    let style = &picker.request.style;
    picker.request.logical_width =
        f64::from(Palette::Wide.width(style) + 2.0 * style.popup_padding);
    let palette = picker.geometry().palette;
    let actions = [ColorAction::Sample, ColorAction::Copy, ColorAction::Format]
        .into_iter()
        .chain(palette.iter().map(ColorAction::Preset));
    for action in actions {
        let rect = Target::Action(action).rect(&picker);
        picker.move_pointer(rect.center(), None);
        assert_eq!(picker.help.state.text, action.label(&picker.request.labels));
        assert_eq!(picker.help.state.rect, rect);
        let started = picker.help.state.hover_started_at.unwrap();
        assert_eq!(picker.frame_request().deadline, Some(started));
    }
    assert_eq!(picker.help.state.text, picker.request.labels.transparent);
    picker.handle_cursor_left();
    assert!(picker.frame_request().deadline.is_none());
}

#[test]
fn each_caption_shows_only_its_expanded_name() {
    for origin in [Point::default(), Point::new(12.0, 84.0)] {
        let (mut picker, _queue) = picker();
        picker.origin = origin;
        let width = picker.request.logical_width as f32;
        let height = picker.popup_height() as f32;
        let labels = Rc::clone(&picker.request.labels);
        let focus = picker.focused_target();

        for (mode, expected) in [
            (ColorPickerMode::Hex, &[&labels.hex, &labels.alpha][..]),
            (
                ColorPickerMode::Rgb,
                &[&labels.red, &labels.green, &labels.blue, &labels.alpha][..],
            ),
            (
                ColorPickerMode::Hsv,
                &[
                    &labels.hue,
                    &labels.saturation,
                    &labels.value,
                    &labels.alpha,
                ][..],
            ),
        ] {
            assert_eq!(picker.inputs.borrow().mode(), mode);
            let mut tree =
                AccessibilityBuilder::new("fixture", Rect::from_wh(width, origin.y + height));
            let nodes = picker.accessibility_nodes(&mut tree);
            let (tree, _) = tree.finish(nodes).into_parts();
            for (index, label) in expected.iter().copied().enumerate() {
                let caption = picker.geometry().caption_rect(index, width, height);
                picker.move_pointer(caption.center(), None);
                assert_eq!(Target::at(&picker, caption.center()), None);
                assert_eq!(picker.focused_target(), focus);
                assert_eq!(picker.help.state.rect, caption);
                assert_eq!(picker.help.state.text, label.as_str());
                let started = picker.help.state.hover_started_at.unwrap();
                assert_eq!(picker.frame_request().deadline, Some(started));
                let (_, field) = tree
                    .nodes
                    .iter()
                    .find(|(_, node)| {
                        node.role() == Role::TextInput && node.label() == Some(label.as_str())
                    })
                    .unwrap();
                assert_eq!(field.description(), None);
            }

            let field = picker.geometry().input_rect(0, width, height);
            picker.move_pointer(field.center(), None);
            assert!(picker.frame_request().deadline.is_none());

            // A keyboard or accessibility action can change the format while
            // the pointer stays inside the first caption in both layouts.
            let caption = picker.geometry().caption_rect(0, width, height);
            picker.move_pointer(Point::new(caption.left + 1.0, caption.center_y()), None);
            picker.activate_action(ColorAction::Format);
            assert_eq!(picker.help.state.text, mode.next().input_label(0, &labels));
            assert!(picker.frame_request().deadline.is_some());
        }
    }
}

#[test]
fn slider_help_leaves_the_adjustment_surface_clear_during_a_drag() {
    let (mut picker, _queue) = picker();
    for channel in [Channel::Hue, Channel::Opacity] {
        let track = Target::Channel(channel).rect(&picker);
        picker.move_pointer(track.center(), None);
        assert_eq!(picker.help.state.rect, track);
        assert_eq!(
            picker.help.state.text,
            channel.label(&picker.request.labels)
        );
        assert!(picker.frame_request().deadline.is_some());

        picker.handle_mouse_input(
            ElementState::Pressed,
            MouseButton::Left,
            Some(track.center()),
            ClickSettings::SINGLE,
            None,
        );
        assert!(picker.frame_request().deadline.is_none());
        let copy = Target::Action(ColorAction::Copy).rect(&picker).center();
        picker.move_pointer(copy, None);
        assert!(picker.frame_request().deadline.is_none());
        picker.handle_mouse_input(
            ElementState::Released,
            MouseButton::Left,
            Some(copy),
            ClickSettings::SINGLE,
            None,
        );
        picker.move_pointer(
            Target::Channel(Channel::Saturation).rect(&picker).center(),
            None,
        );
        assert!(picker.frame_request().deadline.is_none());
    }
}

#[test]
fn preset_focus_follows_the_circle_and_hover_uses_the_foreground_ink() {
    let (mut picker, _queue) = picker();
    let target = Target::Action(ColorAction::Preset(Preset::FIRST));
    let rect = target.rect(&picker);
    let pixel = |x: f32, y: f32| Rect::from_xywh(x.floor(), y.floor(), 1.0, 1.0);
    let corner = pixel(rect.left, rect.top);
    let edge = pixel(rect.center_x(), rect.top - 1.0);
    let idle_corner = pixels(&mut picker, corner);
    let idle_edge = pixels(&mut picker, edge);
    picker.focus(Some(target), true);
    assert_ne!(pixels(&mut picker, edge), idle_edge);
    assert_eq!(pixels(&mut picker, corner), idle_corner);
    picker.focus(None, false);
    picker.move_pointer(rect.center(), None);
    picker.advance_feedback(Instant::now() + picker.request.style.swatch_hover_duration);
    let ink = picker.request.style.colors.button_hover_border;
    assert_eq!(ink, crate::graphics::Color::WHITE);
    assert_eq!(
        pixels(&mut picker, pixel(rect.center_x(), rect.top + 1.0)),
        [ink.r(), ink.g(), ink.b(), ink.a()]
    );
    assert!(!picker.frame_request().animation);
}

#[test]
fn preset_press_is_cancellable_and_settles_under_both_motion_preferences() {
    for motion in [Motion::Full, Motion::Reduced] {
        let (mut picker, _queue) = picker();
        picker.request.style = Appearance::Dark.with_motion(motion).color_picker_style();
        let action = ColorAction::Preset(Preset::FIRST);
        let center = Target::Action(action).rect(&picker).center();
        let original = picker.current_color();
        let click = |picker: &mut ColorPickerPopup, state, at| {
            picker.handle_mouse_input(
                state,
                MouseButton::Left,
                Some(at),
                ClickSettings::SINGLE,
                None,
            )
        };
        click(&mut picker, ElementState::Pressed, center);
        assert_eq!(picker.current_color(), original);
        let settle = picker
            .request
            .style
            .swatch_hover_duration
            .max(picker.request.style.swatch_press_duration);
        picker.advance_feedback(Instant::now() + settle);
        assert_eq!(picker.palette_feedback.swatch(Preset::FIRST).press, 1.0);
        assert!(
            click(&mut picker, ElementState::Released, Point::default())
                .result
                .is_none()
        );
        assert_eq!(picker.current_color(), original);
        click(&mut picker, ElementState::Pressed, center);
        assert_eq!(
            click(&mut picker, ElementState::Released, center).result,
            Some(crate::PopupValue::Color(Preset::FIRST.apply(original)))
        );
        assert_eq!(picker.frame_request().animation, motion == Motion::Full);
        assert!(picker.frame_request().deadline.is_none());
        picker.advance_feedback(Instant::now() + settle);
        assert_eq!(picker.palette_feedback.swatch(Preset::FIRST).press, 0.0);
        assert!(!picker.frame_request().animation);
    }
}

#[test]
fn opacity_drag_publishes_the_position_delivered_with_release() {
    let (mut picker, _queue) = picker();
    let opacity = Target::Channel(Channel::Opacity);
    let bounds = opacity.rect(&picker);
    picker.handle_mouse_input(
        ElementState::Pressed,
        MouseButton::Left,
        Some(bounds.center()),
        ClickSettings::SINGLE,
        None,
    );
    assert_eq!(picker.focused_target(), Some(opacity));
    let update = picker.handle_mouse_input(
        ElementState::Released,
        MouseButton::Left,
        Some(Point::new(bounds.left - 1.0, bounds.center_y())),
        ClickSettings::SINGLE,
        None,
    );
    assert_eq!(
        update.result,
        Some(crate::PopupValue::Color(TRANSLUCENT.with_alpha(0.0)))
    );
    assert!(update.redraw_owner);
    assert!(picker.move_pointer(bounds.center(), None).result.is_none());
}

#[test]
fn both_action_buttons_paint_the_configured_focus_weight() {
    let (mut picker, _queue) = picker();
    // A non-default weight catches painters that happen to match today's theme.
    let weight = 4.0;
    picker.request.style.focused_border_width = weight;
    picker.request.style.colors.input_focus_border = crate::graphics::Color::MAGENTA;
    let height = picker.popup_height() as f32;
    let sample = picker.geometry().eyedropper_rect(height);
    let copy = picker.geometry().preview_rect(height);
    picker.tab(false);
    for outer in [sample, copy.with_outset((weight, weight))] {
        picker.tab(false);
        // Sample across the upper edge, away from either glyph. The circular
        // edge is antialiased, so count pixels with majority focus coverage.
        let strip = Rect::from_xywh(
            outer.center_x().floor(),
            outer.top.floor() - 1.0,
            1.0,
            weight + 3.0,
        );
        let ink = pixels(&mut picker, strip);
        assert_eq!(
            ink.as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[0] > 170 && p[1] < 80 && p[2] > 170)
                .count(),
            weight as usize
        );
    }
}

#[test]
fn the_copy_glyph_appears_on_hover_or_keyboard_focus() {
    let (mut picker, _queue) = picker();
    let center = picker
        .geometry()
        .preview_rect(picker.popup_height() as f32)
        .center();
    let idle = swatch_pixels(&mut picker);
    picker.move_pointer(center, None);
    let hovered = swatch_pixels(&mut picker);
    // The red swatch has no white pixels until the white copy glyph is visible.
    let has_white_glyph = |pixels: &[u8]| {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|[_, green, blue, _]| *green > 220 && *blue > 220)
    };
    assert!(has_white_glyph(&hovered));
    assert!(!has_white_glyph(&idle));
    picker.handle_cursor_left();
    assert_eq!(swatch_pixels(&mut picker), idle);
    picker.focus(Some(Target::Action(ColorAction::Copy)), true);
    assert_eq!(swatch_pixels(&mut picker), hovered);
}

#[test]
fn successful_copy_shows_a_check_until_the_next_hover_or_focus() {
    let (mut picker, _queue) = picker();
    let preview = picker.geometry().preview_rect(picker.popup_height() as f32);
    picker.move_pointer(preview.center(), None);
    let copy = swatch_pixels(&mut picker);
    assert!(!picker.finish_copy(false).redraw_popup);
    assert_eq!(swatch_pixels(&mut picker), copy);

    assert!(picker.finish_copy(true).redraw_popup);
    let check = swatch_pixels(&mut picker);
    assert_ne!(check, copy);
    picker.move_pointer(preview.center() + Point::new(1.0, 0.0), None);
    assert_eq!(swatch_pixels(&mut picker), check);
    assert!(picker.frame_request().deadline.is_none());
    let mut tree = AccessibilityBuilder::new("fixture", preview);
    let nodes = picker.accessibility_nodes(&mut tree);
    let (tree, _) = tree.finish(nodes).into_parts();
    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.role() == Role::Status
                && node.live() == Some(crate::accesskit::Live::Polite)
                && node.label() == Some(&picker.request.labels.color_copied))
    );

    picker.handle_cursor_left();
    picker.move_pointer(preview.center(), None);
    assert_eq!(swatch_pixels(&mut picker), copy);

    picker.handle_cursor_left();
    picker.focus(Some(Target::Action(ColorAction::Copy)), true);
    picker.finish_copy(true);
    assert_eq!(swatch_pixels(&mut picker), check);
    picker.tab(true);
    picker.tab(false);
    assert_eq!(swatch_pixels(&mut picker), copy);
}

#[test]
#[ignore = "writes the system clipboard; run only in a disposable desktop session"]
fn clicking_the_preview_copies_the_color_with_its_alpha() {
    let (mut picker, _queue) = picker();
    let mut observer = arboard::Clipboard::new().unwrap();
    observer.set_text("fixture.before").unwrap();
    let swatch = picker.geometry().preview_rect(picker.popup_height() as f32);
    picker.move_pointer(swatch.center(), None);
    picker.handle_mouse_input(
        ElementState::Pressed,
        MouseButton::Left,
        None,
        ClickSettings::SINGLE,
        None,
    );
    picker.move_pointer(Point::new(swatch.left, swatch.top), None);
    picker.handle_mouse_input(
        ElementState::Released,
        MouseButton::Left,
        None,
        ClickSettings::SINGLE,
        None,
    );
    assert_eq!(observer.get_text().unwrap(), "fixture.before");
    assert!(!picker.copy_confirmed());

    picker.move_pointer(swatch.center(), None);
    picker.handle_mouse_input(
        ElementState::Pressed,
        MouseButton::Left,
        None,
        ClickSettings::SINGLE,
        None,
    );
    let update = picker.handle_mouse_input(
        ElementState::Released,
        MouseButton::Left,
        None,
        ClickSettings::SINGLE,
        None,
    );
    assert_eq!(observer.get_text().unwrap(), "#FF000080");
    assert!(picker.copy_confirmed());
    assert!(update.redraw_popup);
    assert!(update.result.is_none());
    assert_eq!(picker.current_color(), TRANSLUCENT);
}

#[test]
fn editing_the_focused_preview_publishes_the_color_and_expires_on_tab() {
    let (mut picker, _queue) = picker();
    picker.focus(Some(Target::Action(ColorAction::Copy)), true);
    let context = picker.editing().unwrap();
    assert!(context.availability.can_copy && context.availability.can_paste);
    let mut tree = AccessibilityBuilder::new(
        "fixture",
        Rect::from_wh(300.0, picker.popup_height() as f32),
    );
    let nodes = picker.accessibility_nodes(&mut tree);
    let (tree, paths) = tree.finish(nodes).into_parts();
    let request = crate::accesskit::ActionRequest {
        action: Action::SetValue,
        data: Some(crate::accesskit::ActionData::Value("#847a".into())),
        target_node: tree.focus,
        target_tree: crate::accesskit::TreeId::ROOT,
    };
    let update = picker.handle_accessibility_request(&paths[&tree.focus], &request);
    assert_eq!(
        update.result,
        Some(crate::PopupValue::Color(
            ColorValue::from_hex("#884477AA").unwrap()
        ))
    );
    assert!(picker.editing().unwrap().target.matches(&context.target));
    picker.tab(false);
    assert!(!context.target.is_live());
    assert_eq!(picker.focused_target(), Some(Target::Channel(Channel::Hue)));
}
