//! Dialog style snapshots delivered through real application construction paths.
//!
//! CPU surfaces exercise supplied colors and retained widget trees without native
//! windows, clipboard actions, preference globals or configuration I/O. Native chrome and
//! platform focus policy are outside these fixtures; all resources stay UI-thread local.

use crate::windows::WindowContent;

use livesplit_gui::{
    FontContext,
    skia_safe::{AlphaType, Color, ColorType, FontMgr, ImageInfo, surfaces},
    theme::Appearance,
    widgets::{RenderState, WidgetEvent, WidgetUpdate},
};

use super::*;
use crate::{
    app::window_dispatch::RoutedWindow,
    window_commands::{AuxiliaryWindow, MainWindowCommand},
    windows::{
        ABOUT_WINDOW_KEY, DialogButtonConfig, DialogButtonLabel, QuestionDialogConfig,
        TextPromptDialogConfig, TextPromptSubmit,
    },
};

// A fixed logical viewport exercises body and footer together; it is not a
// baseline for native window sizes, font rasterization or screen scaling.
pub(super) const WIDTH: i32 = 520;
pub(super) const HEIGHT: i32 = 320;
const ROW_BYTES: usize = WIDTH as usize * 4;

#[derive(Clone, Copy)]
enum Dialog {
    Message,
    Question,
    Prompt,
    About,
}

fn open(app: &mut LiveSplitOne, dialog: Dialog) -> WindowKey {
    // Production rejects a dialog without an existing logical owner. The
    // in-memory owner avoids constructing the timer window or native resources.
    let owner = add_dialog(app);
    match dialog {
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
        Dialog::Prompt => app.open_text_prompt_dialog(
            owner,
            TextPromptDialogConfig {
                title: String::new(),
                description: "fixture.prompt".into(),
                label: "fixture.input".into(),
                placeholder: String::new(),
                default_value: "fixture.value".into(),
                confirm_label: "fixture.confirm".into(),
                submit: TextPromptSubmit::AddVariable,
            },
        ),
        Dialog::About => {
            app.apply_update(WidgetUpdate::with_message(MainWindowCommand::OpenWindow(
                AuxiliaryWindow::About,
            )));
            return ABOUT_WINDOW_KEY;
        }
    }
    WindowKey::new(app.next_dialog_key - 1)
}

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
pub(super) fn paint(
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
fn dialogs_capture_their_applications_appearance_and_keep_existing_trees_across_restore() {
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
        window(&mut first, old).dispatch_event(WidgetEvent::Focused(true));
        let captured = paint(window(&mut first, old), &fonts, Appearance::Dark);
        let light = paint(window(&mut other, independent), &fonts, Appearance::Light);
        assert_ne!(captured, light);

        first
            .ui_state
            .set_preferences(Some(Lang::English), ThemePreference::Light);
        // Production refresh calls this hook. These dialogs deliberately keep
        // their construction styles, including prompt input state and cached art.
        window(&mut first, old).theme_changed();
        assert_eq!(
            paint(window(&mut first, old), &fonts, Appearance::Dark),
            captured
        );
        let fresh = open(&mut first, dialog);
        if fresh != old {
            paint(window(&mut first, fresh), &fonts, Appearance::Light);
        }
        first.ui_state.restore_from_config(&Config::default());
        window(&mut first, old).theme_changed();
        assert_eq!(
            paint(window(&mut first, old), &fonts, Appearance::Dark),
            captured
        );
        if fresh != old {
            window(&mut first, fresh).theme_changed();
            paint(window(&mut first, fresh), &fonts, Appearance::Light);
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
