//! Application-owned native menu cache and validated command delivery.
//!
//! The presentation child renders the shared command model, not window content.
//! Comparisons and known splits and layouts are the only variable command
//! identities: changing them invalidates old tokens, also because known files
//! sit between fixed commands and so move their slots. Phase, language and enabled-state
//! refreshes keep identities stable, and every selection checks current
//! availability.

use crate::{
    app::{
        LiveSplitOne,
        menu_bar::presentation::{build, description},
    },
    application_menu::{Command, State},
    localization::locale,
    windows::MainWindow,
};
use livesplit_core::Lang;
use livesplit_gui::menu_bar::{Command as Selection, Definition};

mod presentation;
#[cfg(test)]
mod tests;

struct Cached {
    state: State,
    lang: Lang,
    permitted: bool,
    bar: Definition,
    commands: Vec<Command>,
}

// Application-wide windows do not act on the timer behind an editor's draft.
// Their commands remain available; file/timer commands need timer interaction.
fn admits(command: Command, timer_permitted: bool) -> bool {
    timer_permitted || matches!(command, Command::Settings | Command::About)
}

/// Cached presentation and stable command slots for the application's native bar.
#[derive(Default)]
pub struct Cache {
    current: Option<Cached>,
    revision: u64,
    generation: u64,
}

impl Cache {
    /// Refresh only when borrowed timer state, language or interaction admission
    /// changes. No timer/content/native references are retained in a publication.
    pub fn refresh(&mut self, main: Option<&MainWindow>, lang: Lang, permitted: bool) {
        let Some(main) = main else {
            self.current = None;
            return;
        };

        if self.current.as_ref().is_some_and(|cached| {
            locale(cached.lang) == locale(lang)
                && cached.permitted == permitted
                && main.menu_state_matches(&cached.state)
        }) {
            return;
        }

        let state = main.menu_state();

        if !self.current.as_ref().is_some_and(|cached| {
            cached.state.comparisons == state.comparisons
                && cached.state.known_splits == state.known_splits
                && cached.state.known_layouts == state.known_layouts
        }) {
            self.generation = self
                .generation
                .checked_add(1)
                .expect("menu generations cannot exhaust u64 during one application lifetime");
        }

        self.revision = self
            .revision
            .checked_add(1)
            .expect("menu publications cannot exhaust u64 during one application lifetime");
        let (bar, commands) = build(&state, lang, permitted, self.revision, self.generation);
        self.current = Some(Cached {
            state,
            lang,
            permitted,
            bar,
            commands,
        });
    }

    /// Lend the owned publication; absent once the logical timer has closed.
    pub fn bar(&self) -> Option<&Definition> {
        self.current.as_ref().map(|cached| &cached.bar)
    }

    /// Resolve against the most recently refreshed state. Wrong generations,
    /// missing slots and currently disabled commands are harmless no-ops.
    pub fn resolve(&self, selection: Selection) -> Option<Command> {
        let cached = self.current.as_ref()?;

        if selection.generation != self.generation {
            return None;
        }

        let command = *cached.commands.get(selection.index)?;

        if !admits(command, cached.permitted) {
            return None;
        }

        description(&cached.state, command, cached.lang)
            .filter(|description| description.enabled)?;
        Some(command)
    }
}

impl LiveSplitOne {
    /// Publish current timer-command admission without mutating window content.
    pub fn refresh_native_menu(&mut self) {
        // File/timer actions target the timer, not an editor's unsaved draft.
        // Disable those while auxiliary content owns the interaction; global
        // Settings/About stay available. Auto-splitter admission is unchanged.
        let permitted = !self.has_auxiliary_windows();

        self.menu_bar.refresh(
            self.main_window.as_ref(),
            self.ui_state.effective_language(),
            permitted,
        );
    }

    /// Revalidate before applying the existing window/workflow update route.
    pub fn apply_native_menu(&mut self, selection: Selection) {
        self.refresh_native_menu();
        let Some(command) = self.menu_bar.resolve(selection) else {
            return;
        };

        if let Some(main) = &mut self.main_window {
            let update = main.apply_menu_command(command);
            self.global_redraw_requested |= self.apply_update(update);
        }
    }
}
