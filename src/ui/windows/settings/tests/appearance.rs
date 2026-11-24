//! Cached Settings presentation with real controls and independent paint owners.
//!
//! CPU fixtures provide fonts and localized text without windows, preference
//! globals, configuration I/O or native effects. Helpers are shared only with
//! this window's credential-control tests; controllers keep their existing state.

use crate::{platform::capabilities, ui::windows::settings::*};
use livesplit_gui::{
    AccessibilityBuilder, PopupCommandQueue,
    accesskit::{Rect as AccesskitRect, Role},
    graphics::{AlphaType, Color, ColorType, ImageInfo, Rect, surfaces, text::FontMgr},
    theme::{Appearance, LiveAppearance},
    widgets::{Measure, Table},
};

// A logical viewport fits all general controls and isolated section headings.
const WIDTH: i32 = 520;
const HEIGHT: i32 = 480;
const PIXEL_BYTES: usize = 4;
const ROW_BYTES: usize = WIDTH as usize * PIXEL_BYTES;

pub fn paint(
    widget: &mut impl Widget<SettingsWindowAction>,
    fonts: &FontContext,
) -> (Measure, Vec<u8>) {
    let measure = widget
        .measure(fonts, WIDTH as f32)
        .expect("CPU controls measure");
    widget
        .layout(fonts, Rect::from_wh(WIDTH as f32, HEIGHT as f32))
        .expect("CPU controls lay out");
    let mut surface =
        surfaces::raster_n32_premul((WIDTH, HEIGHT)).expect("the small CPU surface allocates");
    surface.canvas().clear(Color::TRANSPARENT);
    widget
        .draw(surface.canvas(), fonts, false)
        .expect("CPU controls draw");
    let mut pixels = vec![0; ROW_BYTES * HEIGHT as usize];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new((WIDTH, HEIGHT), ColorType::RGBA8888, AlphaType::Premul),
        &mut pixels,
        ROW_BYTES,
        (0, 0),
    ));
    (measure, pixels)
}

pub fn assert_table_palette(pixels: &[u8], appearance: Appearance) {
    // Inside the first row's left padding, outside its one-pixel border and text.
    const INSET: usize = 3;
    let offset = INSET * ROW_BYTES + INSET * PIXEL_BYTES;
    let color = appearance.light_row_color();

    assert_eq!(
        &pixels[offset..offset + PIXEL_BYTES],
        &[color.r(), color.g(), color.b(), color.a()]
    );
}

pub fn input_bounds(widget: &impl Widget<SettingsWindowAction>) -> AccesskitRect {
    let mut builder =
        AccessibilityBuilder::new("fixture", Rect::from_wh(WIDTH as f32, HEIGHT as f32));
    let mut nodes = Vec::new();
    widget.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    builder
        .finish(nodes)
        .into_parts()
        .0
        .nodes
        .iter()
        .find(|(_, node)| matches!(node.role(), Role::PasswordInput | Role::TextInput))
        .and_then(|(_, node)| node.bounds())
        .expect("the laid-out key widget exposes its input bounds")
}

pub fn assert_changed_only_within(before: &[u8], after: &[u8], bounds: AccesskitRect) {
    assert_eq!(before.len(), ROW_BYTES * HEIGHT as usize);
    assert_eq!(after.len(), before.len());
    assert!(before != after, "the live key must receive both palettes");

    for (index, (old, new)) in before
        .as_chunks::<PIXEL_BYTES>()
        .0
        .iter()
        .zip(after.as_chunks::<PIXEL_BYTES>().0)
        .enumerate()
    {
        if old != new {
            let x = (index % WIDTH as usize) as f64;
            let y = (index / WIDTH as usize) as f64;

            assert!(
                x >= bounds.x0 && x < bounds.x1 && y >= bounds.y0 && y < bounds.y1,
                "cached table paint outside the key must remain at ({x}, {y})"
            );
        }
    }
}

fn labels(widget: &impl Widget<SettingsWindowAction>) -> Vec<String> {
    let mut builder =
        AccessibilityBuilder::new("fixture", Rect::from_wh(WIDTH as f32, HEIGHT as f32));
    let mut nodes = Vec::new();
    widget.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    builder
        .finish(nodes)
        .into_parts()
        .0
        .nodes
        .iter()
        .filter_map(|(_, node)| node.label().map(str::to_owned))
        .collect()
}

#[test]
fn general_panel_captures_owner_styles_and_retains_selections_and_restart_hint() {
    let fonts = FontContext::new(FontMgr::new());
    let lang = Lang::German;

    let language = DropdownHandle::new(
        localization::dropdown_items_for(lang),
        localization::dropdown_selected_index(Some(lang)),
    );

    let theme = DropdownHandle::new(
        theme_dropdown_items(lang),
        Some(theme_dropdown_selected_index(ThemePreference::Dark)),
    );

    let always_on_top = ToggleHandle::new(true);
    let save_on_reset = ToggleHandle::new(false);
    let hardware = ToggleHandle::new(true);
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let other = LiveAppearance::new(Appearance::Light);

    let build = |appearance| {
        build_general_panel(
            lang,
            GeneralPanelControls {
                language: language.clone(),
                theme: theme.clone(),
                always_on_top: always_on_top.clone(),
                save_on_reset: save_on_reset.clone(),
                speedrun_com: ToggleHandle::new(true),
                hardware_acceleration: hardware.clone(),
                startup_hardware_acceleration: true,
            },
            appearance,
            &PopupCommandQueue::new().producer(),
        )
    };

    let mut retained = build(owner.get());
    let mut independent = build(other.get());
    let (geometry, dark) = paint(&mut retained, &fonts);
    let (_, light) = paint(&mut independent, &fonts);
    assert_table_palette(&dark, Appearance::Dark);
    assert_table_palette(&light, Appearance::Light);
    assert!(dark != light);

    for appearance in [Appearance::Light, Appearance::Dark, Appearance::Light] {
        owner.set(appearance);
        assert!(paint(&mut retained, &fonts).1 == dark);
        let mut refreshed = build(owner.get());
        let (current, pixels) = paint(&mut refreshed, &fonts);

        assert_eq!(
            (current.width, current.height),
            (geometry.width, geometry.height)
        );

        assert_table_palette(&pixels, appearance);

        assert!(
            &pixels
                == if appearance == Appearance::Dark {
                    &dark
                } else {
                    &light
                }
        );

        assert!(paint(&mut independent, &fonts).1 == light);

        assert_eq!(
            theme.selected_index(),
            Some(theme_dropdown_selected_index(ThemePreference::Dark))
        );

        assert_eq!(
            language.selected_index(),
            localization::dropdown_selected_index(Some(lang))
        );

        assert!(always_on_top.get());
        assert!(!save_on_reset.get());
    }

    drop(owner);
    assert!(paint(&mut retained, &fonts).1 == dark);

    // Checkbox changes start an animation. Keep that interaction separate from
    // exact appearance snapshots rather than sampling it at wall-clock offsets.
    for selected in [false, true] {
        hardware.set(selected);
        paint(&mut retained, &fonts);

        assert_eq!(
            labels(&retained)
                .iter()
                .any(|label| label == resolve(Label::RestartRequired, lang)),
            capabilities::offers_hardware_acceleration_setting() && !selected
        );
    }
}

#[test]
fn section_headings_capture_styles_without_changing_labels_or_geometry() {
    let fonts = FontContext::new(FontMgr::new());
    let lang = Lang::Japanese;

    let build = |appearance: Appearance| {
        build_settings_sections(
            lang,
            Table::with_style(appearance.table_style()),
            Table::with_style(appearance.table_style()),
            Column::new(),
            appearance,
            &PopupCommandQueue::new().producer(),
        )
    };

    let mut owner = LiveAppearance::new(Appearance::Dark);
    let mut retained = build(owner.get());
    let (geometry, dark) = paint(&mut retained, &fonts);
    owner.set(Appearance::Light);
    assert!(paint(&mut retained, &fonts).1 == dark);
    let mut fresh = build(owner.get());
    let (current, light) = paint(&mut fresh, &fonts);
    assert!(dark != light);

    assert_eq!(
        (current.width, current.height),
        (geometry.width, geometry.height)
    );

    for panel in [&retained, &fresh] {
        let mut builder =
            AccessibilityBuilder::new("fixture", Rect::from_wh(WIDTH as f32, HEIGHT as f32));
        let mut nodes = Vec::new();
        panel.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
        let tree = builder.finish(nodes).into_parts().0;

        for label in [
            Label::GeneralHeading,
            Label::HotkeysHeading,
            Label::TheRunGgIntegration,
        ] {
            let (heading, _) = tree
                .nodes
                .iter()
                .find(|(_, node)| {
                    node.role() == Role::Heading
                        && node.level() == Some(1)
                        && node.label() == Some(resolve(label, lang))
                })
                .unwrap();
            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, node)| node.role() == Role::Region
                        && node.children().first() == Some(heading)
                        && node.labelled_by() == [*heading])
            );
        }
    }

    owner.set(Appearance::Dark);
    let mut restored = build(owner.get());
    assert!(paint(&mut restored, &fonts).1 == dark);
    assert!(paint(&mut fresh, &fonts).1 == light);
}
