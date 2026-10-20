//! Localized main-menu entries from typed timer/file descriptions.
//!
//! The model decides section order and command availability; this adapter owns
//! icons, labels and popup entry shape. Callers supply the resolved saved language
//! and immutable snapshots. Building occurs only when opening a menu, never during
//! drawing, and retains no timer locks, native windows or application references.

use crate::{
    localization::{Label, resolve},
    windows::{
        MainWindowDialogState,
        main_window::menu::model::{
            FileMenuDescription, FileOperation, FileTarget, MainWindowMenuAction,
            MainWindowMenuState, MenuSection, TimerButton, TimerControl, TimerMenu,
        },
    },
};
use livesplit_core::{Lang, TimingMethod};
use livesplit_gui::{
    icons::{
        ARROW_DOWN_ICON, ARROW_UP_ICON, FILLED_PAUSE_ICON, FILLED_PLAY_ICON, FILLED_SQUARE_ICON,
        FOLDER_OPEN_ICON, INFO_ICON, LAYERS_ICON, LIST_ICON, LOG_OUT_ICON, PLUS_ICON, SAVE_ICON,
        SEARCH_ICON, SETTINGS_ICON, SPLIT_ICON, SQUARE_PEN_ICON, UNDO_ALL_PAUSES_ICON,
    },
    widgets::{IconDefinition, PopupMenuActionMap, PopupMenuButton, PopupMenuEntry},
};

// Six controls keep the established two-row layout; stroke width is in logical
// pixels and preserves the heavier Undo All Pauses glyph at the same icon size.
const TIMER_CONTROL_COLUMNS: usize = 3;
const UNDO_ALL_PAUSES_STROKE_WIDTH: f32 = 2.5;

pub fn build_main_window_menu_entries(
    state: &MainWindowMenuState,
    dialog_state: MainWindowDialogState,
    lang: Lang,
) -> (
    Vec<PopupMenuEntry>,
    PopupMenuActionMap<MainWindowMenuAction>,
) {
    let mut entries = Vec::new();
    let mut actions = PopupMenuActionMap::new();

    for (index, section) in MenuSection::ORDER.into_iter().enumerate() {
        if index > 0 {
            entries.push(PopupMenuEntry::separator());
        }

        match section {
            MenuSection::Timer => entries.push(timer_menu(state.timer_menu(), lang, &mut actions)),
            MenuSection::Comparison => {
                append_comparison_entries(&mut entries, state, lang, &mut actions)
            }
            MenuSection::Files => entries.extend(
                state
                    .file_menus(dialog_state.splits_modified, dialog_state.layout_modified)
                    .into_iter()
                    .map(|description| file_menu(description, lang, &mut actions)),
            ),
            MenuSection::Application => entries.extend([
                action_entry(
                    MainWindowMenuAction::Settings,
                    Label::Settings,
                    &SETTINGS_ICON,
                    true,
                    lang,
                    &mut actions,
                ),
                action_entry(
                    MainWindowMenuAction::About,
                    Label::About,
                    &INFO_ICON,
                    true,
                    lang,
                    &mut actions,
                ),
            ]),
            MenuSection::Exit => entries.push(action_entry(
                MainWindowMenuAction::Exit,
                Label::Exit,
                &LOG_OUT_ICON,
                true,
                lang,
                &mut actions,
            )),
        }
    }
    (entries, actions)
}

fn action_entry(
    action: MainWindowMenuAction,
    label: Label,
    icon: &'static IconDefinition,
    enabled: bool,
    lang: Lang,
    actions: &mut PopupMenuActionMap<MainWindowMenuAction>,
) -> PopupMenuEntry {
    let label = resolve(label, lang);

    if enabled {
        PopupMenuEntry::action(actions.insert(action), label)
    } else {
        PopupMenuEntry::disabled_action(actions.insert(action), label)
    }
    .with_icon(icon)
}

fn timer_menu(
    menu: TimerMenu,
    lang: Lang,
    actions: &mut PopupMenuActionMap<MainWindowMenuAction>,
) -> PopupMenuEntry {
    match menu {
        TimerMenu::Start => action_entry(
            MainWindowMenuAction::StartTimer,
            Label::StartTimer,
            &FILLED_PLAY_ICON,
            true,
            lang,
            actions,
        ),
        TimerMenu::Controls(buttons) => PopupMenuEntry::button_grid(
            TIMER_CONTROL_COLUMNS,
            buttons.map(|button| timer_button(button, lang, actions)),
        ),
    }
}

fn timer_button(
    button: TimerButton,
    lang: Lang,
    actions: &mut PopupMenuActionMap<MainWindowMenuAction>,
) -> PopupMenuButton {
    let (label, icon, stroke_width) = match button.control {
        TimerControl::Split => (Label::Split, &SPLIT_ICON, None),
        TimerControl::UndoSplit => (Label::UndoSplit, &ARROW_UP_ICON, None),
        TimerControl::Pause => (Label::Pause, &FILLED_PAUSE_ICON, None),
        TimerControl::Resume => (Label::Resume, &FILLED_PLAY_ICON, None),
        TimerControl::Reset => (Label::Reset, &FILLED_SQUARE_ICON, None),
        TimerControl::SkipSplit => (Label::SkipSplit, &ARROW_DOWN_ICON, None),
        TimerControl::UndoAllPauses => (
            Label::UndoAllPauses,
            &UNDO_ALL_PAUSES_ICON,
            Some(UNDO_ALL_PAUSES_STROKE_WIDTH),
        ),
    };
    PopupMenuButton {
        id: actions.insert(button.control.action()),
        icon,
        enabled: button.enabled,
        label: resolve(label, lang),
        tooltip: Some(resolve(label, lang)),
        icon_stroke_width: stroke_width,
    }
}

fn append_comparison_entries(
    entries: &mut Vec<PopupMenuEntry>,
    state: &MainWindowMenuState,
    lang: Lang,
    actions: &mut PopupMenuActionMap<MainWindowMenuAction>,
) {
    let comparisons = state
        .comparisons
        .iter()
        .enumerate()
        .map(|(index, comparison)| {
            PopupMenuEntry::action(
                actions.insert(MainWindowMenuAction::SetComparison(index)),
                comparison,
            )
            .with_active(comparison == &state.current_comparison)
        });
    entries.push(PopupMenuEntry::header(resolve(Label::CompareAgainst, lang)));
    entries.push(
        PopupMenuEntry::submenu(state.current_comparison.clone(), comparisons)
            .with_icon(&SEARCH_ICON),
    );
    entries.push(PopupMenuEntry::toggle(
        actions.insert(MainWindowMenuAction::SetTimingMethod(
            TimingMethod::RealTime,
        )),
        resolve(Label::RealTime, lang),
        actions.insert(MainWindowMenuAction::SetTimingMethod(
            TimingMethod::GameTime,
        )),
        resolve(Label::GameTime, lang),
        state.current_timing_method == TimingMethod::GameTime,
    ));
}

fn file_menu(
    description: FileMenuDescription,
    lang: Lang,
    actions: &mut PopupMenuActionMap<MainWindowMenuAction>,
) -> PopupMenuEntry {
    let (title, icon) = match description.target {
        FileTarget::Splits => (Label::Splits, &LIST_ICON),
        FileTarget::Layout => (Label::Layout, &LAYERS_ICON),
    };
    // Each operation contributes one row; the sole divider separates Edit from
    // the four file operations. The capacity covers exactly those entries.
    let mut entries = Vec::with_capacity(FileOperation::ORDER.len() + 1);

    for operation in FileOperation::ORDER {
        let (label, icon) = match operation {
            FileOperation::Edit => (Label::Edit, &SQUARE_PEN_ICON),
            FileOperation::New => (Label::New, &PLUS_ICON),
            FileOperation::Open => (Label::Open, &FOLDER_OPEN_ICON),
            FileOperation::Save => (Label::Save, &SAVE_ICON),
            FileOperation::SaveAs => (Label::SaveAs, &SAVE_ICON),
        };

        if operation == FileOperation::New {
            entries.push(PopupMenuEntry::separator());
        }

        let command = description.command(operation);
        let mut entry = action_entry(command.action, label, icon, command.enabled, lang, actions);

        if !command.enabled {
            entry = entry.with_tooltip(resolve(Label::EditWhileRunningError, lang));
        }

        entries.push(entry);
    }

    PopupMenuEntry::submenu(resolve(title, lang), entries)
        .with_icon(icon)
        .with_dirty(description.dirty)
}
