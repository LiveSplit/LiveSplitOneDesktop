//! Shared CPU fixtures for retained editor-tab painting and keyboard routing.
//!
//! These helpers exercise real widget trees without native windows or preference
//! publication. Callers own the matching tab handle and synchronize editor state
//! after local keyboard delivery; native focus and accessibility are separate.

use crate::ui::editor_controls::*;
use livesplit_gui::{
    ClickSettings, FontContext, PopupCommandQueue, Window,
    graphics::{
        AlphaType, Canvas, Color, ColorType, ImageInfo, Point, Rect, surfaces, text::FontMgr,
    },
    input::{ElementState, Key, KeyEvent, KeyLocation, MouseButton, NamedKey, PhysicalKey},
    theme::{COMPACT_ICON_SIZE, LiveAppearance},
    widgets::{Event, Icon, Link, RenderState},
};

// A roomy logical viewport keeps both editors' tabs visible without native sizing.
const WIDTH: i32 = 1000;
const HEIGHT: i32 = 700;
// Sample inside the fill, away from the focused border, rounded corner and glyphs.
const FILL_INSET: f32 = 4.0;
// Canvas translation may round gradient interpolation by one channel value.
const COLOR_ROUNDING_TOLERANCE: u8 = 1;
// Readback is one tightly packed RGBA pixel, independent of native N32 order.
const PIXEL_BYTES: usize = 4;

#[derive(Clone)]
struct IconAction;

impl ButtonData for IconAction {
    fn label(&self) -> &str {
        "fixture.icon-action"
    }
}

#[track_caller]
fn icon_pixels(scale: f32, draw: impl FnOnce(&Canvas)) -> Vec<u8> {
    // Four logical pixels of focus gutter and six of spare surface space surround
    // the 20-pixel target; fractional scaling must not change relative placement.
    let side = (40.0 * scale) as i32;
    let mut surface = surfaces::raster_n32_premul((side, side)).unwrap();
    let canvas = surface.canvas();
    canvas.clear(Color::TRANSPARENT);
    canvas.scale((scale, scale));
    draw(canvas);
    let row_bytes = side as usize * PIXEL_BYTES;
    let mut pixels = vec![0; row_bytes * side as usize];
    assert!(canvas.read_pixels(
        &ImageInfo::new((side, side), ColorType::RGBA8888, AlphaType::Premul),
        &mut pixels,
        row_bytes,
        (0, 0)
    ));
    pixels
}

#[test]
fn compact_remove_waits_for_release_and_can_be_cancelled() {
    let fonts = FontContext::new(FontMgr::new());
    let queue = PopupCommandQueue::new();
    let window = Window::for_widget_test();
    let appearance = LiveAppearance::new(Appearance::Dark);
    let target = Rect::from_wh(COMPACT_ICON_SIZE, COMPACT_ICON_SIZE);
    let center = target.center();
    let outside = Point::new(target.right + COMPACT_ICON_SIZE, center.y);
    let mut button = compact_remove_button(
        IconAction,
        appearance.reader(),
        COMPACT_ICON_SIZE,
        &queue.producer(),
    );
    button.layout(&fonts, target).unwrap();
    let input = |state, position| Event::MouseInput {
        state,
        button: MouseButton::Left,
        position: Some(position),
        window: &window,
        click_settings: ClickSettings::SINGLE,
    };

    for (release, should_remove) in [(outside, false), (center, true)] {
        assert!(
            button
                .handle_event(input(ElementState::Pressed, center))
                .message
                .is_none()
        );
        assert_eq!(
            button
                .handle_event(input(ElementState::Released, release))
                .message
                .is_some(),
            should_remove
        );
    }
}

#[test]
fn compact_remove_and_link_actions_match_visuals_without_changing_measurement() {
    let fonts = FontContext::new(FontMgr::new());
    let queue = PopupCommandQueue::new();
    let target = Rect::from_xywh(10.0, 10.0, COMPACT_ICON_SIZE, COMPACT_ICON_SIZE);
    let outline = target.with_outset((COMPACT_ICON_PADDING, COMPACT_ICON_PADDING));

    for appearance in [Appearance::Dark, Appearance::Light] {
        for hovered in [false, true] {
            for focused in [false, true] {
                let owner = LiveAppearance::new(appearance);
                let mut remove = compact_remove_button(
                    IconAction,
                    owner.reader(),
                    COMPACT_ICON_SIZE,
                    &queue.producer(),
                );
                // Use the same artwork to isolate widget geometry and feedback.
                // The actual Run.gg link uses this exact shared style and size.
                let icon = Icon::from_definition(&TRASH_ICON).unwrap().with_style(
                    compact_action_icon_style(COMPACT_ICON_SIZE, appearance.muted_text_color()),
                );
                let mut link = Link::with_style(IconAction, compact_action_link_style(appearance))
                    .with_icon(icon);
                let measure = remove.measure(&fonts, 100.0).unwrap();
                assert_eq!(
                    (measure.width, measure.height),
                    (COMPACT_ICON_SIZE, COMPACT_ICON_SIZE)
                );
                remove.layout(&fonts, target).unwrap();
                link.layout(&fonts, outline).unwrap();
                let position = if hovered {
                    target.center()
                } else {
                    Point::new(-1.0, -1.0)
                };
                remove.handle_event(Event::PointerPosition { position });
                link.handle_event(Event::PointerPosition { position });

                if focused {
                    assert!(remove.focus_first());
                    assert!(link.focus_first());
                    assert_eq!(remove.focused_rect(), Some(outline));
                    assert_eq!(link.focused_rect(), Some(outline));
                }

                let measure = remove.measure(&fonts, 100.0).unwrap();
                assert_eq!(
                    (measure.width, measure.height),
                    (COMPACT_ICON_SIZE, COMPACT_ICON_SIZE)
                );

                for scale in [1.0, 1.25, 2.0] {
                    let actual =
                        icon_pixels(scale, |canvas| remove.draw(canvas, &fonts, false).unwrap());
                    let expected =
                        icon_pixels(scale, |canvas| link.draw(canvas, &fonts, false).unwrap());
                    assert!(
                        actual == expected,
                        "icon geometry/highlight differs: hover={hovered}, focus={focused}, scale={scale}"
                    );
                }
            }
        }
    }
}

#[test]
fn compact_remove_actions_inherit_the_ordinary_icon_focus_treatment() {
    for appearance in [Appearance::Dark, Appearance::Light] {
        let ordinary = appearance.icon_button_style();
        let remove = compact_action_style(appearance, 24.0);

        assert_eq!(remove.border_radius, ordinary.border_radius);
        assert_eq!(remove.focused_border_width, ordinary.focused_border_width);
        assert_eq!(remove.colors.focused_border, ordinary.colors.focused_border);
        assert_eq!(remove.padding_x, 0.0);
        assert_eq!(remove.padding_y, 0.0);
        assert_eq!(remove.focus_outset, COMPACT_ICON_PADDING);
        assert_eq!(remove.min_width, 24.0);
        assert_eq!(remove.min_height, 24.0);
        assert_eq!(remove.border_width, 0.0);
        assert_eq!(remove.colors.border, Color::TRANSPARENT);
    }
}

pub fn focus_tabs<Message>(
    root: &mut impl Widget<Message>,
    tabs: &SegmentedControlHandle,
    fonts: &FontContext,
) {
    root.layout(fonts, Rect::from_wh(WIDTH as f32, HEIGHT as f32))
        .expect("the CPU editor tree lays out");
    assert_eq!(tabs.selected(), 0);
    assert!(root.focus_first());

    // The GUI's key events are plain values. Probe the
    // actual forward focus order: only the tabs can change this shared selection.
    let right = KeyEvent {
        physical_key: PhysicalKey::Unidentified,
        key_without_modifiers: Key::Named(NamedKey::ArrowRight),
        logical_key: Key::Named(NamedKey::ArrowRight),
        text: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
        text_with_all_modifiers: None,
    };

    loop {
        root.handle_event(Event::KeyboardInput(&right));

        if tabs.selected() == 1 {
            assert!(root.has_focus());
            return;
        }

        assert!(
            root.advance_focus_within(false),
            "tabs are keyboard reachable"
        );
    }
}

fn pixel(canvas: &Canvas, x: i32, y: i32) -> [u8; 4] {
    assert!((0..WIDTH).contains(&x) && (0..HEIGHT).contains(&y));
    let mut rgba = [0; PIXEL_BYTES];
    assert!(canvas.read_pixels(
        &ImageInfo::new((1, 1), ColorType::RGBA8888, AlphaType::Premul),
        &mut rgba,
        PIXEL_BYTES,
        (x, y),
    ));
    rgba
}

pub fn assert_tab_paint<Message>(
    root: &mut impl Widget<Message>,
    tabs: &SegmentedControlHandle,
    fonts: &FontContext,
    appearance: Appearance,
) -> (Rect, Vec<[u8; 4]>) {
    let mut actual = surfaces::raster_n32_premul((WIDTH, HEIGHT))
        .expect("the small CPU editor surface can be allocated");
    actual.canvas().clear(Color::TRANSPARENT);
    root.render(
        actual.canvas(),
        fonts,
        WIDTH as f32,
        HEIGHT as f32,
        RenderState::default(),
    )
    .expect("the editor renders on a CPU surface");
    let rect = root.focused_rect().expect("the tabs retain focus");
    assert_eq!(rect.height(), editor_tabs_style(appearance).min_height);

    // Render the expected supplied style independently of the application tree,
    // with the same geometry and selection. No global palette is changed.
    let mut reference = surfaces::raster_n32_premul((WIDTH, HEIGHT))
        .expect("the small reference surface can be allocated");
    reference.canvas().clear(Color::TRANSPARENT);
    let mut control =
        SegmentedControl::new_with_style(tabs.clone(), Appearance::Dark.segmented_control_style())
            .with_style(editor_tabs_style(appearance));
    <SegmentedControl as Widget<()>>::focus_first(&mut control);
    <SegmentedControl as Widget<()>>::layout(&mut control, fonts, rect)
        .expect("the reference tab control lays out");
    <SegmentedControl as Widget<()>>::draw(&mut control, reference.canvas(), fonts, false)
        .expect("the reference tab control draws");
    let count = tabs.items().len();
    let mut samples = Vec::with_capacity(count);

    for index in 0..count {
        let x =
            (rect.left + rect.width() * index as f32 / count as f32 + FILL_INSET).floor() as i32;
        let y = (rect.top + FILL_INSET).floor() as i32;
        let observed = pixel(actual.canvas(), x, y);
        let expected = pixel(reference.canvas(), x, y);

        assert!(
            observed
                .into_iter()
                .zip(expected)
                .all(|(a, b)| a.abs_diff(b) <= COLOR_ROUNDING_TOLERANCE),
            "segment {index} uses its captured appearance: {observed:?} vs {expected:?}"
        );

        samples.push(observed);
    }

    (rect, samples)
}
