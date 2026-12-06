//! Real dialog keyboard, accessibility and IME behavior without native windows.
//!
//! Test-owned clocks cross the opening guard without sleeping; localization,
//! retained input and body/footer routing use the production content and scaffold.
//! Browser links are traversed for focus only, never activated.

use crate::{
    localization::{Label, LiveLanguage, resolve},
    platform::dialog::BUTTON_ORDER,
    ui::{
        commands::{
            AboutWindowCommand, DialogContinuation, MessageDialogCommand, PromptDialogConfig,
            TextPromptCommand,
        },
        editor_controls::EditorControls,
        windows::{
            AboutWindow, DialogButtonConfig, DialogButtonLabel, FIRST_DIALOG_WINDOW_KEY_RAW,
            MAIN_WINDOW_KEY, MessageDialogWindow, QuestionDialogConfig, SumOfBestCleaningDecision,
            TextPromptDialogConfig, TextPromptDialogWindow, TextPromptSubmit, dialogs::shell::*,
        },
    },
};
use livesplit_core::Lang;
use livesplit_gui::{
    FontContext, GuiResult, NativeSwitches, WindowPresentation,
    accesskit::{Action, NodeId, Role, TreeId, TreeUpdate},
    graphics::{Canvas, Rect, surfaces, text::FontMgr},
    input::{KeyEvent, KeyLocation, PhysicalKey},
    theme::{Appearance, LiveAppearance},
    widgets::{Column, RenderState},
};
use std::{cell::Cell, collections::HashMap, rc::Rc};

// The established opening guard is 150 ms; these are independent boundary values.
const GUARDED: Duration = Duration::from_millis(149);
const ACTIVATABLE: Duration = Duration::from_millis(150);
const KEY: WindowKey = WindowKey::new(FIRST_DIALOG_WINDOW_KEY_RAW);
// Use the prompt's production logical bounds for CPU layout and accessible paths.
const WIDTH: f32 = 420.0;
const HEIGHT: f32 = 200.0;

fn key(logical_key: Key) -> KeyEvent {
    KeyEvent {
        physical_key: PhysicalKey::Unidentified,
        key_without_modifiers: logical_key.clone(),
        logical_key,
        text: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
        text_with_all_modifiers: None,
    }
}

fn press<C: DialogContent>(
    dialog: &mut DialogWindow<C>,
    name: NamedKey,
    now: Instant,
) -> Update<C::Command> {
    dialog.handle_event_with_clock(Event::KeyboardInput(&key(Key::Named(name))), || now)
}

#[track_caller]
fn tree<C: DialogContent>(
    dialog: &mut DialogWindow<C>,
    fonts: &FontContext,
) -> (TreeUpdate, HashMap<NodeId, Vec<usize>>) {
    dialog
        .accessibility_tree("fixture", fonts, WIDTH, HEIGHT)
        .expect("the real dialog lays out without a native surface")
        .into_parts()
}

#[track_caller]
fn focus_button<C: DialogContent>(dialog: &mut DialogWindow<C>, fonts: &FontContext, label: &str) {
    let (tree, paths) = tree(dialog, fonts);
    let target = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Button && node.label() == Some(label))
        .expect("the production footer contains the localized button")
        .0;

    let update = dialog.handle_accessibility_action(
        &paths[&target],
        &ActionRequest {
            action: Action::Focus,
            target_tree: TreeId::ROOT,
            target_node: target,
            data: None,
        },
    );

    assert!(update.message.is_none());
    assert!(dialog.root.footer_has_focus());
}

#[track_caller]
fn question() -> MessageDialogWindow {
    MessageDialogWindow::question(
        KEY,
        MAIN_WINDOW_KEY,
        QuestionDialogConfig {
            title: "fixture.question".into(),
            description: "fixture.body".into(),
            buttons: [
                DialogButtonLabel::Yes,
                DialogButtonLabel::No,
                DialogButtonLabel::Cancel,
            ]
            .into_iter()
            .zip([
                SumOfBestCleaningDecision::Apply,
                SumOfBestCleaningDecision::Skip,
                SumOfBestCleaningDecision::Cancel,
            ])
            .map(|(label, decision)| {
                DialogButtonConfig::new(
                    label,
                    Some(DialogContinuation::RespondSumOfBestCleaning(decision)),
                )
            })
            .collect(),
            default_button: 1,
            cancel_button: Some(2),
        },
        LiveLanguage::new(Lang::Japanese).reader(),
        LiveAppearance::new(Appearance::Dark).reader(),
    )
}

#[track_caller]
fn decision(update: Update<MessageDialogCommand>) -> SumOfBestCleaningDecision {
    let Some(MessageDialogCommand {
        dialog: KEY,
        next: Some(DialogContinuation::RespondSumOfBestCleaning(decision)),
    }) = update.message
    else {
        panic!("the selected button returns its owned decision");
    };
    decision
}

#[test]
fn question_preserves_default_focused_footer_cancel_and_opening_guard() {
    let mut dialog = question();
    let base = Instant::now();
    dialog.activation = ActivationGate::Guarded { opened_at: base };

    for name in [NamedKey::Enter, NamedKey::Escape] {
        assert!(press(&mut dialog, name, base + GUARDED).message.is_none());
    }

    assert!(
        dialog
            .handle_event_with_clock(
                Event::KeyboardInput(&key(Key::Character(" ".into()))),
                || base + GUARDED
            )
            .message
            .is_none()
    );

    assert!(matches!(
        decision(press(&mut dialog, NamedKey::Enter, base + ACTIVATABLE)),
        SumOfBestCleaningDecision::Skip
    ));
    dialog.handle_event_with_clock(Event::Focused(true), || base);
    let (initial, after_right, focused_after_right) = if BUTTON_ORDER.focuses_last() {
        (
            SumOfBestCleaningDecision::Skip,
            // Return remains the configured default on macOS after traversal;
            // Space below proves that focus still moved to the first button.
            SumOfBestCleaningDecision::Skip,
            SumOfBestCleaningDecision::Apply,
        )
    } else {
        (
            SumOfBestCleaningDecision::Apply,
            SumOfBestCleaningDecision::Skip,
            SumOfBestCleaningDecision::Skip,
        )
    };

    assert!(decision(press(&mut dialog, NamedKey::Enter, base + ACTIVATABLE)) == initial);
    press(&mut dialog, NamedKey::ArrowRight, base + ACTIVATABLE);
    assert!(decision(press(&mut dialog, NamedKey::Enter, base + ACTIVATABLE)) == after_right);
    let space = key(Key::Character(" ".into()));

    assert!(
        decision(
            dialog.handle_event_with_clock(Event::KeyboardInput(&space), || base + ACTIVATABLE)
        ) == focused_after_right
    );

    assert!(matches!(
        decision(press(&mut dialog, NamedKey::Escape, base + ACTIVATABLE)),
        SumOfBestCleaningDecision::Cancel
    ));
}

#[test]
fn interpreted_default_and_cancel_use_the_same_dialog_guard_and_responses() {
    let base = Instant::now();
    let mut dialog = question();
    dialog.activation = ActivationGate::Guarded { opened_at: base };

    for (command, expected) in [
        (EditCommand::InsertNewline, SumOfBestCleaningDecision::Skip),
        (EditCommand::Cancel, SumOfBestCleaningDecision::Cancel),
    ] {
        let event = Event::Edit {
            command,
            repeat: false,
            kill_buffer: &Default::default(),
            viewport: None,
        };

        assert!(
            dialog
                .handle_event_with_clock(event.clone(), || base + GUARDED)
                .message
                .is_none()
        );

        assert!(decision(dialog.handle_event_with_clock(event, || base + ACTIVATABLE)) == expected);
    }
}

#[test]
fn designated_default_precedes_footer_activation_while_space_keeps_its_target() {
    let fonts = FontContext::new(FontMgr::new());
    let mut dialog = question();
    let now = Instant::now() + ACTIVATABLE;
    focus_button(&mut dialog, &fonts, resolve(Label::Cancel, Lang::Japanese));
    let enter = key(Key::Named(NamedKey::Enter));

    let update = dialog.handle_event_with_policy(
        Event::KeyboardInput(&enter),
        || now,
        |_, _, footer| {
            assert!(footer);
            DialogKeyAction::Default
        },
    );

    assert!(matches!(decision(update), SumOfBestCleaningDecision::Skip));

    let space = key(Key::Character(" ".into()));
    assert!(matches!(
        decision(dialog.handle_event_with_clock(Event::KeyboardInput(&space), || now)),
        SumOfBestCleaningDecision::Cancel
    ));
}

#[test]
fn native_character_cancel_obeys_the_same_opening_guard_as_escape() {
    let mut dialog = question();
    let base = Instant::now();
    dialog.activation = ActivationGate::Guarded { opened_at: base };
    dialog.handle_event_with_clock(Event::ModifiersChanged(ModifiersState::META), || base);
    let period = key(Key::Character(".".into()));

    // Backend classification is covered in GUI tests. Here it must reach the
    // real dialog's owned cancel command, including its activation guard.
    let cancel = |_: Key<&str>, modifiers, _: bool| {
        assert_eq!(modifiers, ModifiersState::META);
        DialogKeyAction::Cancel
    };

    assert!(
        dialog
            .handle_event_with_policy(Event::KeyboardInput(&period), || base + GUARDED, cancel)
            .message
            .is_none()
    );

    assert!(matches!(
        decision(dialog.handle_event_with_policy(
            Event::KeyboardInput(&period),
            || base + ACTIVATABLE,
            cancel
        )),
        SumOfBestCleaningDecision::Cancel
    ));
}

#[test]
fn ignored_native_activation_does_not_fall_through_to_the_focused_button() {
    let fonts = FontContext::new(FontMgr::new());
    let mut dialog = question();
    let now = Instant::now() + ACTIVATABLE;
    focus_button(&mut dialog, &fonts, resolve(Label::Cancel, Lang::Japanese));
    let enter = key(Key::Named(NamedKey::Enter));

    assert!(
        dialog
            .handle_event_with_policy(
                Event::KeyboardInput(&enter),
                || now,
                |_, _, _| DialogKeyAction::Ignore
            )
            .message
            .is_none()
    );

    let space = key(Key::Character(" ".into()));
    assert!(matches!(
        decision(dialog.handle_event_with_clock(Event::KeyboardInput(&space), || now)),
        SumOfBestCleaningDecision::Cancel
    ));
}

#[test]
fn dialog_modifiers_clear_on_focus_loss_before_the_next_key() {
    let mut dialog = question();
    let now = Instant::now();
    dialog.handle_event_with_clock(Event::ModifiersChanged(ModifiersState::META), || now);
    assert_eq!(dialog.modifiers, ModifiersState::META);
    dialog.handle_event_with_clock(Event::Focused(false), || now);
    let enter = key(Key::Named(NamedKey::Enter));

    dialog.handle_event_with_policy(
        Event::KeyboardInput(&enter),
        || now,
        |_, modifiers, _| {
            assert_eq!(modifiers, ModifiersState::empty());
            DialogKeyAction::Ignore
        },
    );
}

#[test]
fn accessibility_activation_does_not_inherit_the_keyboard_opening_guard() {
    let fonts = FontContext::new(FontMgr::new());
    let mut dialog = question();
    let (tree, paths) = tree(&mut dialog, &fonts);
    let target = tree
        .nodes
        .iter()
        .find(|(_, node)| {
            node.role() == Role::Button && node.label() == Some(resolve(Label::Yes, Lang::Japanese))
        })
        .unwrap()
        .0;
    assert!(matches!(
        decision(dialog.handle_accessibility_action(
            &paths[&target],
            &ActionRequest {
                action: Action::Click,
                target_tree: TreeId::ROOT,
                target_node: target,
                data: None,
            }
        )),
        SumOfBestCleaningDecision::Apply
    ));
}

#[test]
fn prompt_focus_exposes_ime_and_preserves_owned_text_on_default_and_cancel() {
    let fonts = FontContext::new(FontMgr::new());

    let mut dialog = TextPromptDialogWindow::new(
        KEY,
        MAIN_WINDOW_KEY,
        PromptDialogConfig::Text(TextPromptDialogConfig {
            title: "fixture.prompt".into(),
            description: "fixture.body".into(),
            label: "fixture.input".into(),
            default_value: "  fixture.value  ".into(),
            confirm_label: "fixture.confirm".into(),
            submit: TextPromptSubmit::AddVariable,
        }),
        LiveLanguage::new(Lang::German).reader(),
        LiveAppearance::new(Appearance::Dark).reader(),
        &EditorControls::for_tests(),
    );

    let base = Instant::now();
    dialog.activation = ActivationGate::Guarded { opened_at: base };
    dialog.handle_event_with_clock(Event::Focused(true), || base);
    tree(&mut dialog, &fonts);
    // Cursor geometry is computed while drawing text, rather than by ordinary
    // widget layout. Exercise that same path with a bounded CPU surface.
    let mut surface = surfaces::raster_n32_premul((WIDTH as i32, HEIGHT as i32))
        .expect("the bounded CPU prompt surface allocates");
    dialog
        .render(
            surface.canvas(),
            &fonts,
            WIDTH,
            HEIGHT,
            RenderState::default(),
        )
        .expect("the prompt renders without a native window");
    assert!(dialog.ime_allowed());
    assert!(dialog.ime_cursor_area().is_some());
    let editor = dialog.editing().unwrap();
    // A native text editor validates its own Edit menu instead.
    assert_eq!(
        editor.availability.can_select_all,
        !livesplit_gui::text_input::NATIVE_EDITING
    );
    assert!(!editor.availability.can_undo);

    assert!(
        press(&mut dialog, NamedKey::Enter, base + GUARDED)
            .message
            .is_none()
    );

    assert!(matches!(
        press(&mut dialog, NamedKey::Enter, base + ACTIVATABLE).message,
        Some(TextPromptCommand::Submit {
            dialog: KEY,
            submit: TextPromptSubmit::AddVariable,
            text,
        }) if text == "  fixture.value  "
    ));

    assert!(matches!(
        press(&mut dialog, NamedKey::Escape, base + ACTIVATABLE).message,
        Some(TextPromptCommand::Close(KEY))
    ));

    focus_button(&mut dialog, &fonts, resolve(Label::Cancel, Lang::German));
    let enter = key(Key::Named(NamedKey::Enter));

    let update = dialog.handle_event_with_policy(
        Event::KeyboardInput(&enter),
        || base + ACTIVATABLE,
        |_, _, _| DialogKeyAction::Default,
    );

    assert!(matches!(
        update.message,
        Some(TextPromptCommand::Submit {
            dialog: KEY,
            submit: TextPromptSubmit::AddVariable,
            text,
        }) if text == "  fixture.value  "
    ));
}

#[test]
fn about_focuses_ok_only_once_and_keeps_immediate_escape() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::German);
    let mut dialog = AboutWindow::new(
        language.reader(),
        LiveAppearance::new(Appearance::Dark).reader(),
        EditorControls::for_tests().popups,
        Default::default(),
        None,
    );
    let now = Instant::now();
    dialog.handle_event_with_clock(Event::Focused(true), || now);
    let initial = tree(&mut dialog, &fonts).0;
    let ok = initial
        .nodes
        .iter()
        .find(|(_, node)| {
            node.role() == Role::Button && node.label() == Some(resolve(Label::Ok, Lang::German))
        })
        .unwrap()
        .0;
    assert_eq!(initial.focus, ok);

    // This is the opening state. The body must scroll from the fixed footer
    // without activating OK, taking its focus or jumping to the destination.
    // A compact viewport guarantees overflow even when building from a
    // source archive without contributor credits or release notes.
    dialog
        .accessibility_tree("fixture", &fonts, WIDTH, HEIGHT / 2.0)
        .unwrap();
    for (name, animating) in [
        (NamedKey::ArrowDown, true),
        (NamedKey::ArrowUp, false),
        (NamedKey::PageDown, true),
        (NamedKey::PageUp, false),
    ] {
        let update = press(&mut dialog, name, now);
        assert!(update.key_handled, "{name:?} with the OK button focused");
        assert!(update.message.is_none());
        assert!(dialog.root.footer_has_focus());
        assert_eq!(dialog.frame_request().animation, animating);
    }
    let space = key(Key::Character(" ".into()));
    assert!(matches!(
        dialog
            .handle_event_with_clock(Event::KeyboardInput(&space), || now)
            .message,
        Some(AboutWindowCommand::Close)
    ));

    press(&mut dialog, NamedKey::Tab, now);
    let traversed = tree(&mut dialog, &fonts).0.focus;

    assert_ne!(
        traversed, ok,
        "the informational links remain reachable through Tab"
    );

    dialog.handle_event_with_clock(Event::Focused(true), || now);
    assert_eq!(tree(&mut dialog, &fonts).0.focus, traversed);

    dialog.root.clear_focus();
    press(&mut dialog, NamedKey::PageUp, now);
    assert!(press(&mut dialog, NamedKey::PageDown, now).key_handled);
    assert!(!dialog.root.has_focus());
    assert!(matches!(
        press(&mut dialog, NamedKey::Escape, now).message,
        Some(AboutWindowCommand::Close)
    ));
}

/// A dialog body that counts the native switch passes reaching it.
struct SwitchProbe(Rc<Cell<usize>>);

impl Widget<()> for SwitchProbe {
    fn handle_event(&mut self, event: Event<'_>) -> Update<()> {
        if matches!(event, Event::PresentNativeSwitches(_)) {
            self.0.set(self.0.get() + 1);
        }
        Update::none()
    }

    fn layout(&mut self, _fonts: &FontContext, _rect: Rect) -> GuiResult<()> {
        Ok(())
    }

    fn draw(&mut self, _canvas: &Canvas, _fonts: &FontContext, _caret: bool) -> GuiResult<()> {
        Ok(())
    }
}

/// Dialog content whose body is a `SwitchProbe` and which answers nothing.
struct SwitchProbeDialog(Rc<Cell<usize>>);

impl DialogContent for SwitchProbeDialog {
    type Action = ();
    type Command = ();

    fn build_root(&self, appearance: Appearance) -> DialogScaffold<()> {
        DialogScaffold::new(
            SwitchProbe(self.0.clone()),
            Column::new(),
            appearance.dialog_scroll_style(),
            appearance.dialog_footer_style(),
        )
    }

    fn title(&self) -> Cow<'_, str> {
        Cow::Borrowed("fixture.title")
    }

    fn default_command(&self, _key: WindowKey) -> Option<()> {
        None
    }

    fn cancel_command(&self, _key: WindowKey) -> Option<()> {
        None
    }

    fn activate(&self, _key: WindowKey, _action: ()) -> Update<()> {
        Update::none()
    }
}

#[test]
fn a_dialog_presents_its_body_s_native_switches() {
    let passes = Rc::new(Cell::new(0));
    let size = LogicalSize::new(f64::from(WIDTH), f64::from(HEIGHT));
    let mut dialog = DialogWindow::with_content(
        KEY,
        MAIN_WINDOW_KEY,
        DialogGeometry {
            initial: size,
            minimum: size,
            resizable: false,
        },
        DialogInteraction {
            focus: InitialFocus::First,
            activation: ActivationPolicy::Immediate,
        },
        SwitchProbeDialog(passes.clone()),
        LiveAppearance::new(Appearance::Dark).reader(),
    );
    let fonts = FontContext::new(FontMgr::new());
    let mut surface = surfaces::raster_n32_premul((WIDTH as i32, HEIGHT as i32)).unwrap();
    dialog
        .render(
            surface.canvas(),
            &fonts,
            WIDTH,
            HEIGHT,
            RenderState::default(),
        )
        .unwrap();

    NativeSwitches::for_tests(|switches| dialog.present_native_switches(switches));

    assert_eq!(passes.get(), 1);
}
