//! Live remove-icon paint with captured geometry and originating-owner lifetime.
//!
//! Fixtures exercise the private widget on a bounded CPU surface. They do not
//! publish preferences, open windows or change removal/keyboard policy; the plain
//! icon reference keeps the expected focus and stroke metrics independent of factories.

use crate::{
    localization::LiveLanguage,
    windows::{
        editor_common::TRASH_ICON,
        splits_editor_window::{
            action::SplitsEditorCommand,
            variables::{VariablesCommand, variable_remove_button},
        },
    },
};
use livesplit_core::Lang;
use livesplit_gui::{
    FontContext, PopupCommandQueue,
    drawing::draw_rect_stroke,
    skia_safe::{
        AlphaType, Canvas, Color, ColorType, FontMgr, ImageInfo, Paint, Point, Rect, paint,
        surfaces,
    },
    theme::{Appearance, LiveAppearance},
    widgets::{Event, Icon, IconStyle, Widget},
    winit::cursor::CursorIcon,
};

// The 24-pixel icon fits inside four transparent pixels on every side.
const SIDE: i32 = 32;
const ROW_BYTES: usize = SIDE as usize * 4;
const BOUNDS: Rect = Rect {
    left: 4.0,
    top: 4.0,
    right: 28.0,
    bottom: 28.0,
};

fn pixels(draw: impl FnOnce(&Canvas)) -> Vec<u8> {
    let mut surface =
        surfaces::raster_n32_premul((SIDE, SIDE)).expect("the tiny CPU surface allocates");
    surface.canvas().clear(Color::TRANSPARENT);
    draw(surface.canvas());
    let mut pixels = vec![0; ROW_BYTES * SIDE as usize];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new((SIDE, SIDE), ColorType::RGBA8888, AlphaType::Premul, None),
        &mut pixels,
        ROW_BYTES,
        (0, 0)
    ));
    pixels
}

fn reference(fonts: &FontContext, appearance: Appearance, hovered: bool, focus: bool) -> Vec<u8> {
    pixels(|canvas| {
        if focus {
            let mut border = Paint::default();
            border.set_anti_alias(true);
            border.set_style(paint::Style::Stroke);
            border.set_stroke_width(2.0);
            border.set_color(appearance.focus_border_color());
            draw_rect_stroke(canvas, BOUNDS, 2.0, &border);
        }

        let mut icon = Icon::from_definition(&TRASH_ICON)
            .expect("the fixture's static trash definition is valid")
            .with_style(IconStyle {
                size: 24.0,
                color: if hovered {
                    appearance.text_color()
                } else {
                    appearance.muted_text_color()
                },
                stroke_width: 2.5,
                absolute_stroke_width: true,
            });
        <Icon as Widget<()>>::layout(&mut icon, fonts, BOUNDS)
            .expect("the reference icon lays out");
        <Icon as Widget<()>>::draw(&mut icon, canvas, fonts, false)
            .expect("the reference icon draws");
    })
}

#[test]
fn variable_remove_icon_follows_only_its_owner_while_retaining_focus_hover_and_command() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::Japanese);
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let mut other = LiveAppearance::new(Appearance::Light);
    const NAME: &str = "  authored.変数  ";
    let commands = PopupCommandQueue::new();

    let mut widget = variable_remove_button(
        NAME.into(),
        &language.reader(),
        owner.reader(),
        &commands.producer(),
    );

    let mut independent = variable_remove_button(
        NAME.into(),
        &language.reader(),
        other.reader(),
        &commands.producer(),
    );

    for widget in [&mut widget, &mut independent] {
        let measured = widget
            .measure(&fonts, SIDE as f32)
            .expect("the icon measures without a desktop");
        assert_eq!((measured.width, measured.height), (24.0, 24.0));
        widget.layout(&fonts, BOUNDS).expect("the icon lays out");
    }

    for focus in [false, true] {
        if focus {
            assert!(widget.focus_first());
        }

        for hovered in [false, true] {
            let update = widget.handle_event(Event::PointerPosition {
                position: if hovered {
                    BOUNDS.center()
                } else {
                    Point::new(-1.0, -1.0)
                },
            });
            // Hover updates may be stationary; only visible changes need paint.
            let stationary = widget.handle_event(Event::PointerPosition {
                position: if hovered {
                    BOUNDS.center()
                } else {
                    Point::new(-1.0, -1.0)
                },
            });
            assert!(!stationary.needs_redraw);
            assert!(update.message.is_none());

            for appearance in [Appearance::Dark, Appearance::Light, Appearance::Dark] {
                owner.set(appearance);
                let actual =
                    pixels(|canvas| widget.draw(canvas, &fonts, false).expect("the icon draws"));
                assert_eq!(actual, reference(&fonts, appearance, hovered, focus));
                assert_eq!(widget.has_focus(), focus);
                assert_eq!(widget.focused_rect(), focus.then_some(BOUNDS));

                assert_eq!(
                    widget.cursor_icon(),
                    if hovered {
                        CursorIcon::Pointer
                    } else {
                        CursorIcon::Default
                    }
                );

                assert!(!widget.frame_request().animation);
                assert_eq!(widget.frame_request().deadline.is_some(), hovered);

                assert!(
                    widget.data().command
                        == SplitsEditorCommand::Variables(VariablesCommand::RemoveCustomVariable(
                            NAME.into()
                        ))
                );

                assert_eq!(
                    pixels(|canvas| independent
                        .draw(canvas, &fonts, false)
                        .expect("the independent icon draws")),
                    reference(&fonts, Appearance::Light, false, false)
                );
            }
        }
    }

    owner.set(Appearance::Light);
    drop(owner);
    other.set(Appearance::Dark);

    assert_eq!(
        pixels(|canvas| widget
            .draw(canvas, &fonts, false)
            .expect("the retained icon draws")),
        reference(&fonts, Appearance::Light, true, true)
    );

    assert!(widget.handle_event(Event::Focused(false)).needs_redraw);
    assert!(!widget.has_focus());
    assert!(widget.handle_event(Event::CursorLeft).needs_redraw);
    assert_eq!(widget.cursor_icon(), CursorIcon::Default);
}

#[test]
fn removal_has_a_localized_accessible_name_and_routes_the_authored_variable() {
    use crate::localization::SUPPORTED_LANGUAGES;

    use livesplit_gui::{
        AccessibilityBuilder,
        accesskit::{Action, ActionRequest, Role, TreeId},
        widgets::ButtonData,
    };

    let fonts = FontContext::new(FontMgr::new());
    let commands = PopupCommandQueue::new();

    for &lang in SUPPORTED_LANGUAGES {
        let language = LiveLanguage::new(lang);
        let appearance = LiveAppearance::new(Appearance::Dark);

        let mut button = variable_remove_button(
            "fixture.variable".into(),
            &language.reader(),
            appearance.reader(),
            &commands.producer(),
        );

        button.layout(&fonts, BOUNDS).unwrap();
        let mut builder = AccessibilityBuilder::new("fixture", BOUNDS);
        let mut children = Vec::new();
        button.append_accessibility(&mut builder, &mut Vec::new(), &mut children);
        let (tree, _) = builder.finish(children).into_parts();
        let (id, node) = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Button)
            .unwrap();
        assert_eq!(node.label(), Some(button.data().label()));

        let update = button.handle_accessibility_action(
            &[],
            &ActionRequest {
                action: Action::Click,
                target_tree: TreeId::ROOT,
                target_node: *id,
                data: None,
            },
        );

        assert!(
            matches!(update.message.unwrap().command, SplitsEditorCommand::Variables(VariablesCommand::RemoveCustomVariable(name)) if name == "fixture.variable")
        );
    }
}
