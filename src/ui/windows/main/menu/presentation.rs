//! Localized main-menu entries from typed timer/file descriptions.
//!
//! The model decides command labels and availability; this adapter owns icons,
//! group headings and popup entry shape. Callers supply the resolved saved language
//! and immutable snapshots. Building occurs only when opening a menu, never during
//! drawing, and retains no timer locks, native windows or application references.

use crate::{
    localization::{Label, resolve},
    ui::menu::model::{
        Command, Description, FileMenuDescription, FileOperation, FileTarget, KnownFile, KnownRow,
        Section, State, TimerButton, TimerControl, TimerMenu,
    },
};
use livesplit_core::{Lang, TimingMethod};
use livesplit_gui::{
    icons::{
        ARROW_DOWN_ICON, ARROW_UP_ICON, FILLED_PAUSE_ICON, FILLED_PLAY_ICON, FILLED_SQUARE_ICON,
        FOLDER_OPEN_ICON, INFO_ICON, LAYERS_ICON, LIST_ICON, LOG_OUT_ICON, PLUS_ICON, SAVE_ICON,
        SEARCH_ICON, SETTINGS_ICON, SPLIT_ICON, SQUARE_PEN_ICON, UNDO_ALL_PAUSES_ICON,
    },
    widgets::{
        IconDefinition, MenuToggleSide, PopupMenuActionMap, PopupMenuButton, PopupMenuEntry,
    },
};

// Six controls keep the established two-row layout; stroke width is in logical
// pixels and preserves the heavier Undo All Pauses glyph at the same icon size.
const TIMER_CONTROL_COLUMNS: usize = 3;
const UNDO_ALL_PAUSES_STROKE_WIDTH: f32 = 2.5;

pub fn build_main_window_menu_entries(
    state: &State,
    lang: Lang,
) -> (Vec<PopupMenuEntry>, PopupMenuActionMap<Command>) {
    let mut entries = Vec::new();
    let mut actions = PopupMenuActionMap::new();

    for (index, section) in Section::ORDER.into_iter().enumerate() {
        if index > 0 {
            entries.push(PopupMenuEntry::separator());
        }

        match section {
            Section::Timer => entries.push(timer_menu(state, lang, &mut actions)),
            Section::Comparison => {
                append_comparison_entries(&mut entries, state, lang, &mut actions)
            }
            Section::Files => entries.extend(
                state
                    .file_menus()
                    .into_iter()
                    .map(|description| file_menu(description, state, lang, &mut actions)),
            ),
            Section::Application => entries.extend([
                action_entry(
                    describe(state, Command::Settings, lang),
                    Some(&SETTINGS_ICON),
                    &mut actions,
                ),
                action_entry(
                    describe(state, Command::About, lang),
                    Some(&INFO_ICON),
                    &mut actions,
                ),
            ]),
            Section::Exit => entries.push(action_entry(
                describe(state, Command::Exit, lang),
                Some(&LOG_OUT_ICON),
                &mut actions,
            )),
        }
    }

    (entries, actions)
}

fn describe(state: &State, command: Command, lang: Lang) -> Description<'_> {
    // Every comparison index is enumerated from this exact snapshot; all other
    // commands have unconditional label identities. Absence is a renderer bug,
    // not a recoverable failure or permission to silently omit a menu item.
    state
        .describe(command, lang)
        .expect("the renderer only describes commands present in its supplied snapshot")
}

fn action_entry(
    description: Description<'_>,
    icon: Option<&'static IconDefinition>,
    actions: &mut PopupMenuActionMap<Command>,
) -> PopupMenuEntry {
    let id = actions.insert(description.command);
    let mut entry = if description.enabled {
        PopupMenuEntry::action(id, description.label)
    } else {
        PopupMenuEntry::disabled_action(id, description.label)
    }
    .with_active(description.selected);

    if let Some(icon) = icon {
        entry = entry.with_icon(icon);
    }

    if let Some(reason) = description.disabled_reason {
        entry = entry.with_tooltip(reason);
    }

    entry
}

fn timer_menu(
    state: &State,
    lang: Lang,
    actions: &mut PopupMenuActionMap<Command>,
) -> PopupMenuEntry {
    match state.timer_menu(lang) {
        TimerMenu::Start => action_entry(
            describe(state, Command::StartTimer, lang),
            Some(&FILLED_PLAY_ICON),
            actions,
        ),
        TimerMenu::Controls(buttons) => PopupMenuEntry::button_grid(
            TIMER_CONTROL_COLUMNS,
            buttons.map(|button| timer_button(button, actions)),
        ),
    }
}

fn timer_button(button: TimerButton, actions: &mut PopupMenuActionMap<Command>) -> PopupMenuButton {
    let (icon, stroke_width) = match button.control {
        TimerControl::Split => (&SPLIT_ICON, None),
        TimerControl::UndoSplit => (&ARROW_UP_ICON, None),
        TimerControl::Pause => (&FILLED_PAUSE_ICON, None),
        TimerControl::Resume => (&FILLED_PLAY_ICON, None),
        TimerControl::Reset => (&FILLED_SQUARE_ICON, None),
        TimerControl::SkipSplit => (&ARROW_DOWN_ICON, None),
        TimerControl::UndoAllPauses => (&UNDO_ALL_PAUSES_ICON, Some(UNDO_ALL_PAUSES_STROKE_WIDTH)),
    };

    PopupMenuButton {
        id: actions.insert(button.control.action()),
        icon,
        enabled: button.enabled,
        label: button.label,
        tooltip: Some(button.label),
        icon_stroke_width: stroke_width,
    }
}

fn append_comparison_entries(
    entries: &mut Vec<PopupMenuEntry>,
    state: &State,
    lang: Lang,
    actions: &mut PopupMenuActionMap<Command>,
) {
    let comparisons = state.comparisons.iter().enumerate().map(|(index, _)| {
        action_entry(
            describe(state, Command::SetComparison(index), lang),
            None,
            actions,
        )
    });
    entries.push(PopupMenuEntry::header(resolve(Label::CompareAgainst, lang)));

    entries.push(
        PopupMenuEntry::submenu(state.current_comparison.clone(), comparisons)
            .with_icon(&SEARCH_ICON),
    );

    let real_time = describe(
        state,
        Command::SetTimingMethod(TimingMethod::RealTime),
        lang,
    );

    let game_time = describe(
        state,
        Command::SetTimingMethod(TimingMethod::GameTime),
        lang,
    );

    entries.push(PopupMenuEntry::toggle(
        actions.insert(real_time.command),
        real_time.label,
        actions.insert(game_time.command),
        game_time.label,
        // Real time is the left half and game time the right, so the right
        // half is selected exactly when game time is.
        if game_time.selected {
            MenuToggleSide::Right
        } else {
            MenuToggleSide::Left
        },
    ));
}

fn file_menu(
    description: FileMenuDescription,
    state: &State,
    lang: Lang,
    actions: &mut PopupMenuActionMap<Command>,
) -> PopupMenuEntry {
    let (title, icon) = match description.target {
        FileTarget::Splits => (Label::Splits, &LIST_ICON),
        FileTarget::Layout => (Label::Layout, &LAYERS_ICON),
    };

    // Keep both editors in the Splits submenu above the file operations.
    let mut entries = Vec::with_capacity(
        FileOperation::ORDER.len() + 1 + usize::from(description.target == FileTarget::Splits),
    );

    for operation in FileOperation::ORDER {
        let icon = match operation {
            FileOperation::Edit => &SQUARE_PEN_ICON,
            FileOperation::New => &PLUS_ICON,
            FileOperation::Open => &FOLDER_OPEN_ICON,
            FileOperation::Save | FileOperation::SaveAs => &SAVE_ICON,
        };

        if operation == FileOperation::New {
            if description.target == FileTarget::Splits {
                entries.push(action_entry(
                    describe(state, Command::AutoSplitter, lang),
                    Some(&SETTINGS_ICON),
                    actions,
                ));
            }
            entries.push(PopupMenuEntry::separator());
        }

        let action = action_entry(
            describe(state, description.command(operation), lang),
            Some(icon),
            actions,
        );

        // Known files turn Open into a submenu that lists them, ending with
        // the file dialog's item.
        let known = if operation == FileOperation::Open {
            state.known_rows(description.target)
        } else {
            Vec::new()
        };

        if known.is_empty() {
            entries.push(action);
        } else {
            entries.push(open_submenu(known, action, lang, actions));
        }
    }

    PopupMenuEntry::submenu(resolve(title, lang), entries)
        .with_icon(icon)
        .with_dirty(description.dirty)
}

/// An Open submenu: one row per known file or game, then the item that opens
/// a file.
fn open_submenu(
    known: Vec<KnownRow>,
    from_file: PopupMenuEntry,
    lang: Lang,
    actions: &mut PopupMenuActionMap<Command>,
) -> PopupMenuEntry {
    let mut entries = Vec::with_capacity(known.len() + 2);

    for game in known {
        entries.push(match game {
            KnownRow::File(file) => known_file(file, actions),
            KnownRow::Categories { game, files } => PopupMenuEntry::submenu(
                game,
                files.into_iter().map(|file| known_file(file, actions)),
            ),
        });
    }

    entries.push(PopupMenuEntry::separator());
    entries.push(from_file);
    PopupMenuEntry::submenu(State::open_submenu_title(lang), entries).with_icon(&FOLDER_OPEN_ICON)
}

fn known_file(file: KnownFile, actions: &mut PopupMenuActionMap<Command>) -> PopupMenuEntry {
    PopupMenuEntry::action(actions.insert(file.command), file.label).with_active(file.selected)
}
