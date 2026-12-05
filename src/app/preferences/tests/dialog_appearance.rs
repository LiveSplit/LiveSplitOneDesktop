//! Dialog style snapshots delivered through real application construction paths.
//!
//! CPU surfaces exercise supplied colors and retained widget trees without native
//! windows, clipboard actions, preference globals or configuration I/O. Native chrome and
//! platform focus policy are outside these fixtures; all resources stay UI-thread local.

use crate::{
    app::{preferences::tests::*, windows::dispatch::RoutedWindow},
    ui::{
        commands::{AuxiliaryWindow, MainWindowCommand, PromptDialogConfig},
        windows::{
            ABOUT_WINDOW_KEY, DialogButtonConfig, DialogButtonLabel, QuestionDialogConfig,
            TextPromptDialogConfig, TextPromptSubmit, WindowContent,
        },
    },
};
use livesplit_gui::{
    FontContext,
    accesskit::Role,
    graphics::{AlphaType, Color, ColorType, ImageInfo, surfaces, text::FontMgr},
    theme::Appearance,
    widgets::{Event, RenderState, Update},
};

// A fixed logical viewport exercises body and footer together; it is not a
// baseline for native window sizes, font rasterization or screen scaling.
pub const WIDTH: i32 = 520;
pub const HEIGHT: i32 = 320;
const ROW_BYTES: usize = WIDTH as usize * 4;

#[derive(Clone, Copy)]
enum Dialog {
    Message,
    Question,
    Prompt,
    CopyComparison,
    About,
}

#[track_caller]
fn open(app: &mut LiveSplitOne, dialog: Dialog) -> WindowKey {
    // Production rejects a dialog without an existing logical owner. The
    // in-memory owner avoids constructing the timer window or native resources.
    let owner = add_dialog(app);

    let key = match dialog {
        Dialog::Message => app.open_message_dialog(
            owner,
            String::new(),
            "fixture.message".into(),
            MessageDialogKind::Error,
        ),
        Dialog::Question => app.open_question_dialog(
            owner,
            QuestionDialogConfig {
                title: String::new(),
                description: "fixture.question".into(),
                buttons: vec![DialogButtonConfig::new(DialogButtonLabel::Cancel, None)],
                default_button: 0,
                cancel_button: Some(0),
            },
        ),
        Dialog::Prompt => app.open_prompt_dialog(
            owner,
            PromptDialogConfig::Text(TextPromptDialogConfig {
                title: String::new(),
                description: "fixture.prompt".into(),
                label: "fixture.input".into(),
                default_value: "fixture.value".into(),
                confirm_label: "fixture.confirm".into(),
                submit: TextPromptSubmit::AddVariable,
            }),
        ),
        Dialog::CopyComparison => app.open_prompt_dialog(
            owner,
            PromptDialogConfig::CopyComparison {
                comparisons: vec!["fixture.comparison".into()],
            },
        ),
        Dialog::About => {
            app.apply_update(Update::with_message(MainWindowCommand::OpenWindow(
                AuxiliaryWindow::About,
            )));
            return ABOUT_WINDOW_KEY;
        }
    };

    key.expect("the fixture owner is open")
}

#[track_caller]
fn window(app: &mut LiveSplitOne, key: WindowKey) -> &mut dyn RoutedWindow {
    if key == ABOUT_WINDOW_KEY {
        app.about_window.as_mut().expect("About has been opened")
    } else {
        app.dialogs
            .get_mut(&key)
            .expect("dialog has been opened")
            .as_mut()
    }
}

// Shared with editor-shell fixtures because their scroll/footer chrome has the
// same contract. Compare repeated renders locally, not against platform goldens.
#[track_caller]
pub fn paint(
    window: &mut dyn WindowContent,
    fonts: &FontContext,
    appearance: Appearance,
) -> Vec<u8> {
    let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT))
        .expect("the small CPU fixture surface can be allocated");
    surface.canvas().clear(Color::TRANSPARENT);
    window
        .render(
            surface.canvas(),
            fonts,
            WIDTH as f32,
            HEIGHT as f32,
            RenderState::default(),
        )
        .expect("dialog widgets render with the supplied fonts and CPU surface");
    let mut pixels = vec![0; ROW_BYTES * HEIGHT as usize];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new((WIDTH, HEIGHT), ColorType::RGBA8888, AlphaType::Premul),
        &mut pixels,
        ROW_BYTES,
        (0, 0),
    ));
    // Both samples avoid child text and controls. Distinct application choices
    // must reach both scaffold regions even when no global preference is published.
    let background = appearance.panel_background_color();
    let expected = [
        background.r(),
        background.g(),
        background.b(),
        background.a(),
    ];

    for y in [1, HEIGHT as usize - 2] {
        let offset = y * ROW_BYTES + 4;
        assert_eq!(&pixels[offset..offset + 4], &expected);
    }

    pixels
}

#[test]
fn prompt_instructions_use_the_body_text_color() {
    let fonts = FontContext::new(FontMgr::new());

    for (theme, appearance) in [
        (ThemePreference::Dark, Appearance::Dark),
        (ThemePreference::Light, Appearance::Light),
    ] {
        let mut app = application(Config::default());
        app.ui_state.set_preferences(None, theme);

        for dialog in [Dialog::Prompt, Dialog::CopyComparison] {
            let key = open(&mut app, dialog);
            let window = window(&mut app, key);
            let pixels = paint(window, &fonts, appearance);
            let (tree, _) = window
                .accessibility_tree("fixture", &fonts, WIDTH as f32, HEIGHT as f32)
                .unwrap()
                .into_parts();
            let bounds = tree
                .nodes
                .iter()
                .find(|(_, node)| node.role() == Role::Label)
                .and_then(|(_, node)| node.bounds())
                .expect("the prompt exposes its instruction paragraph");

            // Sample only the instruction. The input and footer also use the
            // foreground color and would otherwise hide a muted paragraph.
            let color = appearance.text_color();
            let foreground = [color.r(), color.g(), color.b(), color.a()];
            let (rgba, _) = pixels.as_chunks::<4>();
            let (rows, _) = rgba.as_chunks::<{ WIDTH as usize }>();
            assert!(
                rows[bounds.y0 as usize..bounds.y1 as usize]
                    .iter()
                    .any(|row| row[bounds.x0 as usize..bounds.x1 as usize].contains(&foreground))
            );
        }
    }
}

#[test]
fn open_dialogs_match_their_applications_preview_and_restore() {
    let fonts = FontContext::new(FontMgr::new());

    for dialog in [
        Dialog::Message,
        Dialog::Question,
        Dialog::Prompt,
        Dialog::About,
    ] {
        let mut first = application(Config::default());
        let mut other = application(Config::default());
        other
            .ui_state
            .set_preferences(Some(Lang::English), ThemePreference::Light);
        let old = open(&mut first, dialog);
        let independent = open(&mut other, dialog);
        window(&mut first, old).dispatch_event(Event::Focused(true));
        let captured = paint(window(&mut first, old), &fonts, Appearance::Dark);
        window(&mut other, independent).dispatch_event(Event::Focused(true));
        let light = paint(window(&mut other, independent), &fonts, Appearance::Light);
        assert_ne!(captured, light);

        first.preview_ui_preferences(Some(Lang::English), ThemePreference::Light);
        assert!(paint(window(&mut first, old), &fonts, Appearance::Light) == light);

        let fresh = open(&mut first, dialog);

        if fresh != old {
            paint(window(&mut first, fresh), &fonts, Appearance::Light);
        }

        first.restore_ui_preferences_from_config();

        assert_eq!(
            paint(window(&mut first, old), &fonts, Appearance::Dark),
            captured
        );

        if fresh != old {
            paint(window(&mut first, fresh), &fonts, Appearance::Dark);
            let restored = open(&mut first, dialog);
            paint(window(&mut first, restored), &fonts, Appearance::Dark);
        }

        assert_eq!(
            paint(window(&mut other, independent), &fonts, Appearance::Light),
            light
        );

        // A newly opened About window is still a singleton; using another
        // application above covers its light construction without closing effects.
        drop(first);

        assert_eq!(
            paint(window(&mut other, independent), &fonts, Appearance::Light),
            light
        );
    }
}
