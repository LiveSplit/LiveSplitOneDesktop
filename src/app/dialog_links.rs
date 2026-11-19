//! Fixed links from About and Settings. The application delivers failures to
//! the original window using its current language. Closing the window discards
//! its pending results. The platform backend owns each launched process.

use crate::{
    app::LiveSplitOne,
    browser,
    localization::Label,
    window_commands::MessageDialogKind,
    windows::{ABOUT_WINDOW_KEY, SETTINGS_WINDOW_KEY},
};
use livesplit_gui::WindowKey;
use std::io;

#[derive(Clone, Copy)]
pub enum DialogLink {
    Repository,
    TheRunSetup,
}

impl DialogLink {
    fn url(self) -> &'static str {
        match self {
            Self::Repository => "https://github.com/LiveSplit/LiveSplitOne",
            Self::TheRunSetup => "https://therun.gg/livesplit",
        }
    }

    fn owner(self) -> WindowKey {
        match self {
            Self::Repository => ABOUT_WINDOW_KEY,
            Self::TheRunSetup => SETTINGS_WINDOW_KEY,
        }
    }
}

#[derive(Default)]
pub struct Pending(Vec<(DialogLink, browser::LaunchTask)>);

impl Pending {
    /// Fixed window keys can be reused. Drop subscriptions during teardown
    /// so a late result cannot target a newly opened copy of the same window.
    pub fn forget_owner(&mut self, owner: WindowKey) {
        self.0.retain(|(link, _)| link.owner() != owner);
    }
}

impl LiveSplitOne {
    pub fn open_dialog_link(&mut self, link: DialogLink) {
        if !self.has_window(link.owner()) {
            return;
        }

        let result = browser::open_from_dialog(link.url(), self.background.as_ref());
        self.accept_dialog_launch(link, result);
    }

    fn accept_dialog_launch(
        &mut self,
        link: DialogLink,
        result: io::Result<Option<browser::LaunchTask>>,
    ) {
        match result {
            Ok(None) => {}
            Ok(Some(task)) => self.dialog_links.0.push((link, task)),
            Err(error) => self.dialog_link_failed(link, error),
        }
    }

    pub fn take_dialog_link_results(&mut self) {
        let mut failures = Vec::new();
        self.dialog_links.0.retain_mut(|(link, task)| {
            let Some(result) = browser::take_result(task) else {
                return true;
            };

            if let Err(error) = result {
                failures.push((*link, error));
            }
            false
        });

        for (link, error) in failures {
            self.dialog_link_failed(link, error);
        }
    }

    fn dialog_link_failed(&mut self, link: DialogLink, error: io::Error) {
        let (title, description) = match link {
            DialogLink::Repository => (Label::OpenBrowserFailedTitle, error.to_string()),
            DialogLink::TheRunSetup => (
                Label::TheRunGgIntegration,
                self.ui_state.resolve(Label::TheRunGgSetupFailed).to_owned(),
            ),
        };

        self.open_message_dialog(
            link.owner(),
            self.ui_state.resolve(title).to_owned(),
            description,
            MessageDialogKind::Error,
        );
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        app::{dialog_links::*, test_support},
        localization::{Label, SUPPORTED_LANGUAGES, resolve},
        window_commands::{AuxiliaryWindow, MainWindowCommand},
    };
    use livesplit_gui::{BackgroundExecutor, FontContext, graphics::text::FontMgr};
    use std::future;

    #[test]
    fn dialog_links_deliver_localized_failures_and_leave_the_origin_open() {
        let fonts = FontContext::new(FontMgr::new());
        for &lang in SUPPORTED_LANGUAGES {
            let mut app = test_support::application(lang);
            for (link, window, title, description) in [
                (
                    DialogLink::Repository,
                    AuxiliaryWindow::About,
                    Label::OpenBrowserFailedTitle,
                    "fixture.launcher",
                ),
                (
                    DialogLink::TheRunSetup,
                    AuxiliaryWindow::Settings,
                    Label::TheRunGgIntegration,
                    resolve(Label::TheRunGgSetupFailed, lang),
                ),
            ] {
                app.handle_main_window_command(MainWindowCommand::OpenWindow(window));
                app.accept_dialog_launch(link, Ok(None));
                assert!(app.dialogs.is_empty());
                app.accept_dialog_launch(link, Err(io::Error::other("fixture.launcher")));
                let dialog = test_support::question(&app);
                assert_eq!(app.window_owner.get(&dialog), Some(&link.owner()));
                let content = app.window_mut(dialog).unwrap();
                let definition = content.definition(None);
                assert_eq!(definition.title, resolve(title, lang));
                let (tree, _) = content
                    .accessibility_tree(&definition.title, &fonts, 700.0, 400.0)
                    .unwrap()
                    .into_parts();
                assert!(
                    tree.nodes
                        .iter()
                        .any(|(_, n)| n.label() == Some(description)
                            || n.value() == Some(description))
                );
                app.close_window(link.owner());
                assert!(app.dialogs.is_empty());
            }
        }
    }

    #[test]
    fn closing_one_origin_discards_only_its_pending_results_before_the_key_is_reused() {
        let mut app = test_support::application(livesplit_core::Lang::French);
        let (executor, _runtime) = BackgroundExecutor::idle_for_tests().unwrap();
        for (link, window) in [
            (DialogLink::TheRunSetup, AuxiliaryWindow::Settings),
            (DialogLink::Repository, AuxiliaryWindow::About),
        ] {
            app.handle_main_window_command(MainWindowCommand::OpenWindow(window));
            app.accept_dialog_launch(link, Ok(Some(executor.spawn(future::pending()))));
        }

        app.take_dialog_link_results();
        assert_eq!(app.dialog_links.0.len(), 2);
        app.close_window(ABOUT_WINDOW_KEY);
        app.handle_main_window_command(MainWindowCommand::OpenWindow(AuxiliaryWindow::About));
        assert!(matches!(
            app.dialog_links.0.as_slice(),
            [(DialogLink::TheRunSetup, _)]
        ));
    }
}
