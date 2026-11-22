//! Captured run-editor shell colors, footer routing and retained editor state.
//!
//! The parent supplies real CPU editors with explicit runtime inputs. These tests
//! own fonts and local publishers, never create native windows or publish global
//! preferences, and keep inner feature appearance separate from the outer shell.

mod action;
mod auto_splitter;
mod metadata;
mod segment;
mod variable;

use crate::{
    localization::{Label, LiveLanguage, resolve},
    platform::dialog::BUTTON_ORDER,
    ui::{
        commands::SplitsEditorWindowCommand,
        windows::{
            WindowWidget,
            editors::splits::{
                controller::tests::{window_with_appearance, window_with_appearance_reader},
                shell::{
                    action::{SplitsEditorAction, SplitsEditorCommand},
                    layout::splits_editor_root,
                },
            },
        },
    },
};
use livesplit_core::Lang;
use livesplit_gui::{
    AccessibilityBuilder, AccessibilityTreeState, FontContext, WindowPresentation,
    accesskit::{Action, ActionRequest, NodeId, Rect as AccesskitRect, Role, TreeId, TreeUpdate},
    graphics::{AlphaType, Canvas, Color, ColorType, ImageInfo, Rect, surfaces, text::FontMgr},
    theme::{Appearance, LiveAppearance},
    widgets::{
        Button, ButtonEnabledHandle, ButtonStyle, Column, RenderState, SegmentedControlHandle,
        Slot, SlotHandle, Widget,
    },
};

// Match the roomy editor-tab fixture so metadata, body and footer all fit.
pub const WIDTH: i32 = 1000;
pub const HEIGHT: i32 = 700;
pub const PIXEL_BYTES: usize = 4;
const ROW_BYTES: usize = WIDTH as usize * PIXEL_BYTES;
// Expected footer metrics in logical pixels, independent of the shared factory.
const FOOTER_HORIZONTAL_PADDING: f64 = 20.0;
const FOOTER_VERTICAL_PADDING: f64 = 16.0;
const FOOTER_BUTTON_GAP: f64 = 12.0;

#[track_caller]
pub fn rasterize(draw: impl FnOnce(&Canvas)) -> Vec<u8> {
    let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT))
        .expect("the bounded CPU shell surface allocates");
    surface.canvas().clear(Color::TRANSPARENT);
    draw(surface.canvas());
    let mut pixels = vec![0; ROW_BYTES * HEIGHT as usize];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new((WIDTH, HEIGHT), ColorType::RGBA8888, AlphaType::Premul),
        &mut pixels,
        ROW_BYTES,
        (0, 0),
    ));
    pixels
}

#[track_caller]
pub fn paint(root: &mut impl Widget<SplitsEditorAction>, fonts: &FontContext) -> Vec<u8> {
    rasterize(|canvas| {
        root.render(
            canvas,
            fonts,
            WIDTH as f32,
            HEIGHT as f32,
            RenderState::default(),
        )
        .expect("the real editor shell renders on CPU");
    })
}

/// Draw a slot in its actual root layout without remeasuring or refreshing input.
/// Its opaque table fill lets callers attribute full-frame changes exactly, rather
/// than guessing a rectangle or exempting unrelated controls from pixel checks.
#[track_caller]
pub fn paint_slot(slot: &SlotHandle<SplitsEditorAction>, fonts: &FontContext) -> Vec<u8> {
    rasterize(|canvas| {
        Slot::new(slot.clone())
            .draw(canvas, fonts, false)
            .expect("the already-laid-out CPU slot draws");
    })
}

#[track_caller]
pub fn assert_only_slot_paint_changed(
    before: &[u8],
    after: &[u8],
    slot_before: &[u8],
    slot_after: &[u8],
) {
    assert_eq!(before.len(), after.len());
    assert_eq!(before.len(), slot_before.len());
    assert_eq!(before.len(), slot_after.len());
    assert!(before != after, "the live slot must observe publication");

    for (index, (old, new)) in before
        .as_chunks::<PIXEL_BYTES>()
        .0
        .iter()
        .zip(after.as_chunks::<PIXEL_BYTES>().0)
        .enumerate()
    {
        if old != new {
            let offset = index * PIXEL_BYTES;

            assert_eq!(
                old,
                &slot_before[offset..offset + PIXEL_BYTES],
                "old changed pixel belongs to the slot"
            );

            assert_eq!(
                new,
                &slot_after[offset..offset + PIXEL_BYTES],
                "new changed pixel belongs to the slot"
            );
        }
    }
}

#[track_caller]
pub fn tree(root: &impl Widget<SplitsEditorAction>) -> AccessibilityTreeState {
    let mut builder =
        AccessibilityBuilder::new("fixture", Rect::from_wh(WIDTH as f32, HEIGHT as f32));
    let mut nodes = Vec::new();
    root.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    builder.finish(nodes)
}

#[track_caller]
fn button(tree: &TreeUpdate, label: Label, lang: Lang) -> (NodeId, AccesskitRect) {
    tree.nodes
        .iter()
        .find_map(|(id, node)| {
            (node.role() == Role::Button && node.label() == Some(resolve(label, lang))).then(|| {
                (
                    *id,
                    node.bounds().expect("footer buttons expose their bounds"),
                )
            })
        })
        .expect("the shell exposes its localized footer button")
}

fn request(action: Action, target_node: NodeId) -> ActionRequest {
    ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node,
        data: None,
    }
}

#[track_caller]
fn assert_background(pixels: &[u8], appearance: Appearance) {
    let color = appearance.panel_background_color();
    let expected = [color.r(), color.g(), color.b(), color.a()];
    // Both samples are outside content and footer controls, inside the flat cards.
    const INSET: usize = 2;

    for y in [INSET, HEIGHT as usize - INSET] {
        let offset = y * ROW_BYTES + INSET * PIXEL_BYTES;
        assert_eq!(&pixels[offset..offset + PIXEL_BYTES], expected);
    }
}

/// Row footers keep intrinsic widths; fixed rails wrap labels within their width.
/// Both policies compare the supplied style's measured height and all paint.
pub enum ButtonReference {
    Measured(ButtonStyle),
    Stretched(ButtonStyle),
}

#[track_caller]
pub fn assert_button_paint(
    pixels: &[u8],
    bounds: AccesskitRect,
    action: SplitsEditorAction,
    appearance: Appearance,
    enabled: bool,
    fonts: &FontContext,
    reference: ButtonReference,
) {
    // Draw a plain button independently of the shell, with the supplied reference
    // style and actual measured bounds. Clearing to the shell fill also checks
    // the background visible through rounded corners instead of ignoring them.
    let expected = rasterize(|canvas| {
        canvas.clear(appearance.panel_background_color());

        let (style, stretched) = match reference {
            ButtonReference::Measured(style) => (style, false),
            ButtonReference::Stretched(style) => (style, true),
        };

        let mut reference = Button::with_style(action, style)
            .with_enabled_handle(ButtonEnabledHandle::new(enabled));

        if stretched {
            reference = reference.wrap_label();
        }

        let measured = reference
            .measure(
                fonts,
                if stretched {
                    bounds.width() as f32
                } else {
                    WIDTH as f32
                },
            )
            .expect("the reference button measures");

        if stretched {
            assert!(f64::from(measured.width) <= bounds.width());
        } else {
            assert_eq!(f64::from(measured.width), bounds.width());
        }

        assert_eq!(f64::from(measured.height), bounds.height());
        reference
            .layout(
                fonts,
                Rect::new(
                    bounds.x0 as f32,
                    bounds.y0 as f32,
                    bounds.x1 as f32,
                    bounds.y1 as f32,
                ),
            )
            .expect("the reference button lays out");
        reference
            .draw(canvas, fonts, false)
            .expect("the reference button paints");
    });

    for y in bounds.y0.floor() as usize..bounds.y1.ceil() as usize {
        let start = y * ROW_BYTES + bounds.x0.floor() as usize * PIXEL_BYTES;
        let end = y * ROW_BYTES + bounds.x1.ceil() as usize * PIXEL_BYTES;
        // An enclosing viewport clip can change the final antialias blend by
        // up to two 8-bit steps (less than 1% of a channel). Keep geometry and control state exact while allowing
        // that insignificant rounding in the independently rasterized button.
        let max_delta = pixels[start..end]
            .iter()
            .zip(&expected[start..end])
            .map(|(actual, expected)| actual.abs_diff(*expected))
            .max()
            .unwrap_or(0);

        assert!(
            max_delta <= 2,
            "button paint differs by {max_delta} at row {y}"
        );
    }
}

#[test]
fn shell_uses_captured_body_footer_and_button_styles_without_changing_geometry_or_commands() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::German);

    for appearance in [Appearance::Dark, Appearance::Light] {
        let confirm_enabled = ButtonEnabledHandle::new(true);

        let mut root = splits_editor_root(
            SlotHandle::new(Column::new()),
            SlotHandle::new(Column::new()),
            SlotHandle::new(Column::new()),
            SegmentedControlHandle::new([resolve(Label::RealTime, language.get())], 0),
            confirm_enabled.clone(),
            &language.reader(),
            appearance,
        );

        let mut geometry = None;

        for enabled in [true, false, true] {
            confirm_enabled.set(enabled);
            let pixels = paint(&mut root, &fonts);
            assert_background(&pixels, appearance);
            let (tree, paths) = tree(&root).into_parts();
            let (confirm, confirm_bounds) = button(&tree, Label::Ok, language.get());
            let (cancel, cancel_bounds) = button(&tree, Label::Cancel, language.get());
            // Metrics stay exact in either native order; response identity and
            // each button's painted style are still checked independently below.
            let [leading, trailing] = BUTTON_ORDER.pair(confirm_bounds, cancel_bounds);
            assert_eq!(trailing.x1, f64::from(WIDTH) - FOOTER_HORIZONTAL_PADDING);
            assert_eq!(trailing.y1, f64::from(HEIGHT) - FOOTER_VERTICAL_PADDING);
            assert_eq!(leading.y1, trailing.y1);
            assert_eq!(trailing.x0 - leading.x1, FOOTER_BUTTON_GAP);

            if let Some(previous) = geometry.replace((confirm_bounds, cancel_bounds)) {
                assert_eq!((confirm_bounds, cancel_bounds), previous);
            }

            for (bounds, command, enabled) in [
                (confirm_bounds, SplitsEditorCommand::ConfirmClose, enabled),
                (cancel_bounds, SplitsEditorCommand::CancelClose, true),
            ] {
                assert_button_paint(
                    &pixels,
                    bounds,
                    command.with_language(&language.reader()),
                    appearance,
                    enabled,
                    &fonts,
                    ButtonReference::Measured(appearance.dialog_button_style()),
                );
            }

            let update = root
                .handle_accessibility_action(&paths[&confirm], &request(Action::Click, confirm));

            assert!(
                update.message.map(|action| action.command)
                    == enabled.then_some(SplitsEditorCommand::ConfirmClose)
            );

            let update =
                root.handle_accessibility_action(&paths[&cancel], &request(Action::Click, cancel));

            assert!(
                update.message.map(|action| action.command)
                    == Some(SplitsEditorCommand::CancelClose)
            );
        }
    }
}

#[test]
fn editor_repaints_the_whole_window_while_retaining_focus_and_draft_history() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::Japanese);
    let mut appearance = LiveAppearance::new(Appearance::Dark);
    let mut editor = window_with_appearance_reader(&language, appearance.reader());
    let independent_pixels = paint(&mut editor.shell.root, &fonts);
    assert_background(&independent_pixels, Appearance::Dark);
    let (initial, paths) = tree(&editor.shell.root).into_parts();
    let (cancel, cancel_bounds) = button(&initial, Label::Cancel, language.get());
    editor
        .shell
        .root
        .handle_accessibility_action(&paths[&cancel], &request(Action::Focus, cancel));
    const DRAFT: &str = "  uncommitted.ゲーム <tag>  ";
    // Only the portable engine's undo check reads the original value.
    #[cfg(not(target_os = "macos"))]
    let original = editor.metadata.game_name.text();
    editor.metadata.game_name.with_field_mut(|field| {
        field.input.select_all();
        field.input.insert_text(DRAFT);
    });
    let captured = paint(&mut editor.shell.root, &fonts);
    appearance.set(Appearance::Light);
    editor.theme_changed();
    let refreshed = paint(&mut editor.shell.root, &fonts);
    assert_background(&refreshed, Appearance::Light);
    let (current, current_paths) = tree(&editor.shell.root).into_parts();
    assert_eq!(current.focus, cancel);
    assert_eq!(current_paths[&cancel], paths[&cancel]);

    assert_eq!(
        button(&current, Label::Cancel, language.get()).1,
        cancel_bounds
    );

    editor.metadata.game_name.with_field_mut(|field| {
        assert_eq!(field.input.text(), DRAFT);
        // The model's undo history belongs to the portable editing engine; macOS
        // edits text natively (`livesplit_gui::text_input::NATIVE_EDITING`).
        #[cfg(not(target_os = "macos"))]
        {
            assert!(field.input.undo());
            assert_eq!(field.input.text(), original);
            assert!(field.input.redo());
            assert_eq!(field.input.text(), DRAFT);
        }
    });
    let mut fresh = window_with_appearance(&language, appearance.get());
    fresh.metadata.game_name.with_field_mut(|field| {
        field.input.select_all();
        field.input.insert_text(DRAFT);
    });
    paint(&mut fresh.shell.root, &fonts);
    fresh
        .shell
        .root
        .handle_accessibility_action(&paths[&cancel], &request(Action::Focus, cancel));
    assert!(paint(&mut fresh.shell.root, &fonts) == refreshed);
    appearance.set(Appearance::Dark);
    editor.theme_changed();
    drop(appearance);
    assert!(paint(&mut editor.shell.root, &fonts) == captured);
    let update = editor
        .handle_accessibility_action(&current_paths[&cancel], &request(Action::Click, cancel));
    assert!(matches!(
        update.message,
        Some(SplitsEditorWindowCommand::Cancel)
    ));
}
