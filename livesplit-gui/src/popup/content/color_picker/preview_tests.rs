//! The preview offers its color on activation. Pointer hover, keyboard focus and
//! accessibility inspection must work without touching the desktop clipboard.

use crate::{
    AccessibilityBuilder, ClickSettings, FontContext, PopupCommandQueue,
    accesskit::{Action, Role},
    appearance::theme::Appearance,
    graphics::{
        AlphaType, ColorType, ImageInfo, Point, Rect, Size, color::editing::ColorValue, surfaces,
        text::FontMgr,
    },
    interaction::events::{ElementState, MouseButton},
    popup::{
        PopupContent,
        content::color_picker::{
            ColorPickerPopup,
            navigation::{ColorAction, Target},
        },
        drawing::material::Backdrop,
    },
    widgets::{ColorPickerLabels, ColorPickerPopupRequest},
};
use std::rc::Rc;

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

    assert!(!picker.copy_tooltip.hovered);
    assert!(picker.handle_cursor_moved(swatch.center()).redraw_popup);
    assert!(picker.next_update_at().is_some());
    assert!(picker.copy_tooltip.hovered);
    assert!(!picker.handle_cursor_moved(swatch.center()).redraw_popup);
    assert!(
        picker
            .handle_cursor_moved(Point::new(swatch.left, swatch.top))
            .redraw_popup
    );
    assert!(!picker.copy_tooltip.hovered);
    assert!(picker.next_update_at().is_none());

    picker.traverse_actions(false);
    assert_eq!(picker.focused_action, Some(ColorAction::Sample));
    picker.traverse_actions(false);
    assert_eq!(picker.focused_action, Some(ColorAction::Copy));
    picker.traverse_actions(false);
    assert_eq!(picker.inputs.focused(), Some(0));
    assert_eq!(picker.current_color(), TRANSLUCENT);
}

#[test]
fn hovering_the_eyedropper_arms_its_own_help_and_leaving_cancels_it() {
    let (mut picker, _queue) = picker();
    let height = picker.popup_height() as f32;
    let sampler = picker.geometry().eyedropper_rect(height);
    let preview = picker.geometry().preview_rect(height);
    picker.handle_cursor_moved(preview.center());
    assert!(picker.copy_tooltip.frame_request().deadline.is_some());

    picker.handle_cursor_moved(sampler.center());
    let deadline = picker.next_update_at().unwrap();
    assert_eq!(
        picker.eyedropper_tooltip.text,
        picker.request.labels.eyedropper
    );
    assert_eq!(picker.eyedropper_tooltip.rect, sampler);
    assert_eq!(
        picker.eyedropper_tooltip.frame_request().deadline,
        Some(deadline)
    );
    assert!(picker.copy_tooltip.frame_request().deadline.is_none());
    picker.handle_cursor_moved(sampler.center());
    assert_eq!(picker.next_update_at(), Some(deadline));
    picker.handle_cursor_left();
    assert!(picker.next_update_at().is_none());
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
fn both_action_buttons_paint_the_configured_focus_weight() {
    let (mut picker, _queue) = picker();
    // A non-default weight catches painters that happen to match today's theme.
    let weight = 4.0;
    picker.request.style.focused_border_width = weight;
    picker.request.style.colors.input_focus_border = crate::graphics::Color::MAGENTA;
    let height = picker.popup_height() as f32;
    let sample = picker.geometry().eyedropper_rect(height);
    let copy = picker.geometry().preview_rect(height);
    for outer in [sample, copy.with_outset((weight, weight))] {
        picker.traverse_actions(false);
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
    picker.handle_cursor_moved(center);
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
    picker.traverse_actions(true);
    assert_eq!(swatch_pixels(&mut picker), hovered);
}

#[test]
fn successful_copy_shows_a_check_until_the_next_hover_or_focus() {
    let (mut picker, _queue) = picker();
    let preview = picker.geometry().preview_rect(picker.popup_height() as f32);
    picker.handle_cursor_moved(preview.center());
    let copy = swatch_pixels(&mut picker);
    assert!(!picker.finish_copy(false).redraw_popup);
    assert_eq!(swatch_pixels(&mut picker), copy);

    assert!(picker.finish_copy(true).redraw_popup);
    let check = swatch_pixels(&mut picker);
    assert_ne!(check, copy);
    picker.handle_cursor_moved(preview.center() + Point::new(1.0, 0.0));
    assert_eq!(swatch_pixels(&mut picker), check);
    assert!(picker.next_update_at().is_none());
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
    picker.handle_cursor_moved(preview.center());
    assert_eq!(swatch_pixels(&mut picker), copy);

    picker.handle_cursor_left();
    picker.traverse_actions(true);
    picker.finish_copy(true);
    assert_eq!(swatch_pixels(&mut picker), check);
    picker.traverse_actions(true);
    picker.traverse_actions(false);
    assert_eq!(swatch_pixels(&mut picker), copy);
}

#[test]
#[ignore = "writes the system clipboard; run only in a disposable desktop session"]
fn clicking_the_preview_copies_the_color_with_its_alpha() {
    let (mut picker, _queue) = picker();
    let mut observer = arboard::Clipboard::new().unwrap();
    observer.set_text("fixture.before").unwrap();
    let swatch = picker.geometry().preview_rect(picker.popup_height() as f32);
    picker.handle_cursor_moved(swatch.center());
    picker.handle_mouse_input(
        ElementState::Pressed,
        MouseButton::Left,
        ClickSettings::SINGLE,
    );
    picker.handle_cursor_moved(Point::new(swatch.left, swatch.top));
    picker.handle_mouse_input(
        ElementState::Released,
        MouseButton::Left,
        ClickSettings::SINGLE,
    );
    assert_eq!(observer.get_text().unwrap(), "fixture.before");
    assert!(!picker.copy_confirmed());

    picker.handle_cursor_moved(swatch.center());
    picker.handle_mouse_input(
        ElementState::Pressed,
        MouseButton::Left,
        ClickSettings::SINGLE,
    );
    let update = picker.handle_mouse_input(
        ElementState::Released,
        MouseButton::Left,
        ClickSettings::SINGLE,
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
    picker.traverse_actions(true);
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
    picker.traverse_actions(false);
    assert!(!context.target.is_live());
    assert!(picker.inputs.focused().is_some());
}
