//! Localized native menu publications from the shared application command model.
//!
//! All fixed command slots retain their order across phases and languages; only
//! the trailing comparison list changes identity. Native selectors and modifier
//! masks belong to the platform. Focused Edit actions have their own contract,
//! independent of timer commands and opaque application selection identities.

use crate::{
    app::menu::admits,
    localization::{Label, resolve},
    ui::menu::model::{Command, FileOperation, FileTarget, KnownFile, KnownRow, State},
};
use livesplit_core::{Lang, TimerPhase, TimingMethod};
use livesplit_gui::{
    input::Navigation,
    menu_bar::{Command as Selection, Definition, Group, Item, Role, Shortcut, SystemAction},
    text_input::editing,
};

// Product identity is not translated; templates determine its grammatical place.
const APPLICATION_NAME: &str = "LiveSplit One";

struct Builder<'a> {
    state: &'a State,
    lang: Lang,
    permitted: bool,
    generation: u64,
    commands: Vec<Command>,
}

impl Builder<'_> {
    fn action(&mut self, command: Command, shortcut: Option<Shortcut>) -> Item {
        let metadata = self
            .state
            .describe(command, self.lang)
            .expect("native menu commands are enumerated from the supplied snapshot");

        let selection = Selection {
            generation: self.generation,
            index: self.commands.len(),
        };

        self.commands.push(command);
        Item::Command {
            title: metadata.label.into(),
            command: selection,
            enabled: admits(command, self.permitted) && metadata.enabled,
            selected: metadata.selected,
            shortcut,
        }
    }

    fn known_file(&mut self, file: KnownFile) -> Item {
        let selection = Selection {
            generation: self.generation,
            index: self.commands.len(),
        };

        self.commands.push(file.command);
        Item::Command {
            title: file.label,
            command: selection,
            enabled: admits(file.command, self.permitted),
            selected: file.selected,
            shortcut: None,
        }
    }

    /// Open with known files: a submenu listing them, then the file dialog's
    /// item, which keeps Open's shortcut.
    fn open_submenu(&mut self, known: Vec<KnownRow>, from_file: Item) -> Item {
        let mut items = Vec::with_capacity(known.len() + 2);

        for game in known {
            items.push(match game {
                KnownRow::File(file) => self.known_file(file),
                KnownRow::Categories { game, files } => Item::Submenu(Group {
                    title: game,
                    role: Role::Commands,
                    items: files
                        .into_iter()
                        .map(|file| self.known_file(file))
                        .collect(),
                }),
            });
        }

        items.push(Item::Separator);
        items.push(from_file);
        Item::Submenu(Group {
            title: State::open_submenu_title(self.lang).into(),
            role: Role::Commands,
            items,
        })
    }

    fn label(&self, label: Label) -> String {
        resolve(label, self.lang).into()
    }

    fn named(&self, label: Label) -> String {
        resolve(label, self.lang).replace("{app}", APPLICATION_NAME)
    }

    fn system(&self, label: Label, action: SystemAction) -> Item {
        Item::System {
            title: self.named(label),
            action,
        }
    }

    fn application(&mut self) -> Group {
        let mut about = self.action(Command::About, None);
        let mut settings = self.action(Command::Settings, primary(','));

        if let Item::Command { title, .. } = &mut about {
            *title = self.named(Label::MenuAbout);
        }

        if let Item::Command { title, .. } = &mut settings {
            *title = self.label(Label::MenuSettings);
        }

        Group {
            title: APPLICATION_NAME.into(),
            role: Role::Commands,
            items: vec![
                about,
                settings,
                Item::Separator,
                Item::Services(self.label(Label::MenuServices)),
                self.system(Label::MenuHide, SystemAction::Hide),
                self.system(Label::MenuHideOthers, SystemAction::HideOthers),
                self.system(Label::MenuShowAll, SystemAction::ShowAll),
                Item::Separator,
                self.system(Label::MenuQuit, SystemAction::Quit),
            ],
        }
    }

    fn files(&mut self) -> Group {
        let mut items: Vec<_> = self
            .state
            .file_menus()
            .into_iter()
            .map(|file| {
                let mut items: Vec<_> = FileOperation::ORDER
                    .into_iter()
                    .map(|operation| {
                        let shortcut = match (file.target, operation) {
                            (FileTarget::Splits, FileOperation::Open) => primary('o'),
                            (FileTarget::Splits, FileOperation::Save) => primary('s'),
                            (FileTarget::Splits, FileOperation::SaveAs) => Some(Shortcut {
                                key: 's',
                                shifted: true,
                            }),
                            _ => None,
                        };

                        let action = self.action(file.command(operation), shortcut);
                        let known = if operation == FileOperation::Open {
                            self.state.known_rows(file.target)
                        } else {
                            Vec::new()
                        };

                        if known.is_empty() {
                            action
                        } else {
                            self.open_submenu(known, action)
                        }
                    })
                    .collect();
                if file.target == FileTarget::Splits {
                    // Follow Edit in the same group as the timer's context menu.
                    items.insert(1, self.action(Command::AutoSplitter, None));
                }
                let title = self.label(match file.target {
                    FileTarget::Splits => Label::Splits,
                    FileTarget::Layout => Label::Layout,
                });
                Item::Submenu(Group {
                    title,
                    role: Role::Commands,
                    items,
                })
            })
            .collect();

        // Window closing stays available while an editor owns the interaction.
        // AppKit targets the focused responder, rather than a timer command.
        items.push(Item::Separator);
        items.push(self.system(Label::MenuCloseWindow, SystemAction::Close));

        Group {
            title: self.label(Label::MenuFile),
            role: Role::Commands,
            items,
        }
    }

    // AppKit can deliver an item from a menu that was tracking before the
    // phase changed. Give both labels a permanent slot even though only one
    // is visible. Revalidation can then reject that exact action without
    // invalidating unrelated items or changing the menu's layout.
    fn alternating_action(&mut self, first: Command, second: Command, show_first: bool) -> Item {
        if show_first {
            let item = self.action(first, None);
            self.commands.push(second);
            item
        } else {
            self.commands.push(first);
            self.action(second, None)
        }
    }

    fn timer(&mut self) -> Group {
        let phase = self.state.current_phase;
        let mut items = vec![
            self.alternating_action(
                Command::StartTimer,
                Command::Split,
                phase == TimerPhase::NotRunning,
            ),
            self.action(Command::Reset, None),
            self.action(Command::UndoSplit, None),
            self.action(Command::SkipSplit, None),
            self.alternating_action(Command::Pause, Command::Resume, phase != TimerPhase::Paused),
            self.action(Command::UndoAllPauses, None),
        ];
        items.push(Item::Separator);

        for method in [TimingMethod::RealTime, TimingMethod::GameTime] {
            items.push(self.action(Command::SetTimingMethod(method), None));
        }

        let comparisons = (0..self.state.comparisons.len())
            .map(|index| self.action(Command::SetComparison(index), None))
            .collect();
        items.push(Item::Submenu(Group {
            title: self.label(Label::CompareAgainst),
            role: Role::Commands,
            items: comparisons,
        }));
        Group {
            title: self.label(Label::Timer),
            role: Role::Commands,
            items,
        }
    }

    fn editing(&self) -> Group {
        let item = |action| Item::Edit {
            title: self.label(match action {
                editing::Action::Undo => Label::Undo,
                editing::Action::Redo => Label::Redo,
                editing::Action::Cut => Label::Cut,
                editing::Action::Copy => Label::Copy,
                editing::Action::Paste => Label::Paste,
                editing::Action::Delete => Label::Delete,
                editing::Action::SelectAll => Label::SelectAll,
            }),
            action,
        };

        Group {
            title: self.label(Label::MenuEdit),
            role: Role::Commands,
            items: vec![
                item(editing::Action::Undo),
                item(editing::Action::Redo),
                Item::Separator,
                item(editing::Action::Cut),
                item(editing::Action::Copy),
                item(editing::Action::Paste),
                item(editing::Action::Delete),
                Item::Separator,
                item(editing::Action::SelectAll),
            ],
        }
    }

    fn windows(&self) -> Group {
        Group {
            title: self.label(Label::MenuWindow),
            role: Role::Window,
            items: vec![
                self.system(Label::Back, SystemAction::Navigate(Navigation::Back)),
                self.system(Label::Forward, SystemAction::Navigate(Navigation::Forward)),
                Item::Separator,
                self.system(Label::MenuMinimize, SystemAction::Minimize),
                self.system(Label::MenuZoom, SystemAction::Zoom),
                Item::Separator,
                self.system(Label::MenuBringAllToFront, SystemAction::BringAllToFront),
            ],
        }
    }
}

fn primary(key: char) -> Option<Shortcut> {
    Some(Shortcut {
        key,
        shifted: false,
    })
}

/// Build only after cache invalidation. Command order is stable until the
/// supplied comparison identities change and require a new generation.
pub fn build(
    state: &State,
    lang: Lang,
    permitted: bool,
    revision: u64,
    generation: u64,
) -> (Definition, Vec<Command>) {
    let mut builder = Builder {
        state,
        lang,
        permitted,
        generation,
        commands: Vec::new(),
    };

    let menus = vec![
        builder.application(),
        builder.files(),
        builder.editing(),
        builder.timer(),
        builder.windows(),
    ];
    (Definition { revision, menus }, builder.commands)
}
