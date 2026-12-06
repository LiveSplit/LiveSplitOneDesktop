//! Exercises the saved renderer choice, the restart question and its handoff
//! to the ordinary quit workflow without writing preferences or starting a process.

use crate::{
    app::tests::support::{application, question, respond},
    localization::{Label, SUPPORTED_LANGUAGES, resolve},
    platform::capabilities,
    storage::config::WriteError,
    ui::{
        commands::{AuxiliaryWindow, MainWindowCommand},
        windows::{MAIN_WINDOW_KEY, SETTINGS_WINDOW_KEY},
    },
};
use livesplit_gui::{FontContext, QuitReason, graphics::text::FontMgr};
use std::io;

#[test]
fn only_a_newly_saved_renderer_change_offers_restart() {
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        let mut app = application(lang);
        let startup = app.ui_state.startup_hardware_acceleration;
        let settings = MainWindowCommand::OpenWindow(AuxiliaryWindow::Settings);
        app.handle_main_window_command(settings.clone());
        app.finish_settings_save(Err(WriteError::Io {
            path: "fixture.config.json".into(),
            source: io::Error::other("fixture write failed"),
        }));
        assert!(app.windows.contains(SETTINGS_WINDOW_KEY));
        let error = question(&app);
        assert_eq!(
            app.windows.ownership().owner(error),
            Some(SETTINGS_WINDOW_KEY)
        );
        app.close_window(error);

        app.finish_settings_save(Ok(!startup));
        assert!(!app.windows.contains(SETTINGS_WINDOW_KEY));
        if capabilities::HARDWARE_ACCELERATION_RELAUNCH.is_some() {
            let dialog = question(&app);
            assert_eq!(app.windows.ownership().owner(dialog), Some(MAIN_WINDOW_KEY));
            assert_eq!(
                app.windows.get_mut(dialog).unwrap().definition(None).title,
                resolve(Label::RestartQuestionTitle, lang)
            );
            respond(&mut app, &fonts, Label::Later);
        }
        assert!(!app.windows.has_dialogs());
        assert!(app.windows.contains(MAIN_WINDOW_KEY));

        // Saving unrelated preferences after Later and reverting to the active
        // renderer are both valid edits that can finish immediately.
        for saved in [!startup, startup] {
            app.handle_main_window_command(settings.clone());
            app.finish_settings_save(Ok(saved));
            assert!(!app.windows.has_dialogs());
        }
        drop(app.request_quit(QuitReason::Application));
        assert!(!app.pending.restart_observer().take_approved());
    }
}

#[cfg(target_os = "windows")]
#[test]
fn restart_button_follows_save_confirmation_and_only_authorizes_its_own_quit() {
    let fonts = FontContext::new(FontMgr::new());

    use crate::app::tests::support::dirty_splits;

    for (answer, restart) in [(Label::Cancel, false), (Label::No, true)] {
        let mut app = application(livesplit_core::Lang::German);
        let after_shutdown = app.pending.restart_observer();
        dirty_splits(&app);
        app.handle_main_window_command(MainWindowCommand::OpenWindow(AuxiliaryWindow::Settings));
        app.finish_settings_save(Ok(!app.ui_state.startup_hardware_acceleration));
        respond(&mut app, &fonts, Label::RestartNow);
        assert!(app.windows.contains(MAIN_WINDOW_KEY));
        respond(&mut app, &fonts, answer);

        if !restart {
            assert!(app.windows.contains(MAIN_WINDOW_KEY));
            // An ordinary quit following a cancelled restart is still a quit.
            drop(app.request_quit(QuitReason::Application));
            respond(&mut app, &fonts, Label::No);
        }
        assert!(!app.windows.contains(MAIN_WINDOW_KEY));
        drop(app);
        assert_eq!(after_shutdown.take_approved(), restart);
        assert!(!after_shutdown.take_approved());
    }
}
