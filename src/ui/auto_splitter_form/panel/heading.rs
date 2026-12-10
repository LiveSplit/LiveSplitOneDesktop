//! Builds a heading's menu from the disclosure state at invocation. The
//! module's stable key identifies bulk commands. The widget owns expansion,
//! and each window applies settings commands to its own draft.

use crate::{
    localization::{Label, LanguageHandle, resolve},
    ui::auto_splitter_form::panel::SettingsButtons,
};
use livesplit_gui::{
    graphics::icons::{
        CHEVRONS_DOWN_UP_ICON, CHEVRONS_UP_DOWN_ICON, TOGGLE_LEFT_ICON, TOGGLE_RIGHT_ICON,
    },
    widgets::{DisclosureAction, PopupMenuActionMap, PopupMenuEntry},
};

/// Set the Boolean descendants of this module-defined heading in one edit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SectionCommand {
    pub heading: String,
    pub enabled: bool,
}

impl SectionCommand {
    pub fn label(&self) -> Label {
        if self.enabled {
            Label::EnableAll
        } else {
            Label::DisableAll
        }
    }
}

pub fn entries<A: SettingsButtons>(
    key: &str,
    has_booleans: bool,
    expanded: bool,
    language: &LanguageHandle,
    actions: &mut PopupMenuActionMap<DisclosureAction<A>>,
) -> Vec<PopupMenuEntry> {
    let (label, icon) = if expanded {
        (Label::CollapseSection, &CHEVRONS_DOWN_UP_ICON)
    } else {
        (Label::ExpandSection, &CHEVRONS_UP_DOWN_ICON)
    };
    let id = actions.insert(DisclosureAction::SetExpanded(!expanded));
    let mut entries =
        vec![PopupMenuEntry::action(id, resolve(label, language.get())).with_icon(icon)];

    if has_booleans {
        entries.push(PopupMenuEntry::separator());
        for (enabled, icon) in [(true, &TOGGLE_RIGHT_ICON), (false, &TOGGLE_LEFT_ICON)] {
            let command = SectionCommand {
                heading: key.to_owned(),
                enabled,
            };
            let label = resolve(command.label(), language.get());
            let id = actions.insert(DisclosureAction::Message(A::set_section(command, language)));
            entries.push(PopupMenuEntry::action(id, label).with_icon(icon));
        }
    }

    entries
}

#[cfg(test)]
mod tests {
    use crate::{
        localization::{Label, LiveLanguage, SUPPORTED_LANGUAGES, resolve},
        ui::auto_splitter_form::{panel::heading::entries, tests::FormAction},
    };
    use livesplit_gui::{
        graphics::icons::{
            CHEVRONS_DOWN_UP_ICON, CHEVRONS_UP_DOWN_ICON, TOGGLE_LEFT_ICON, TOGGLE_RIGHT_ICON,
        },
        widgets::{DisclosureAction, PopupMenuActionMap, PopupMenuEntry},
    };

    #[test]
    fn menu_names_icons_and_commands_follow_the_invoked_heading() {
        for &lang in SUPPORTED_LANGUAGES {
            let language = LiveLanguage::new(lang).reader();
            for expanded in [false, true] {
                let (label, icon) = if expanded {
                    (Label::CollapseSection, &CHEVRONS_DOWN_UP_ICON)
                } else {
                    (Label::ExpandSection, &CHEVRONS_UP_DOWN_ICON)
                };
                let mut actions = PopupMenuActionMap::<DisclosureAction<FormAction>>::new();
                let disclosure = PopupMenuEntry::action(0, resolve(label, lang)).with_icon(icon);
                assert!(
                    entries("empty", false, expanded, &language, &mut actions).as_slice()
                        == std::slice::from_ref(&disclosure)
                );
                assert!(
                    matches!(actions.get(0), Some(DisclosureAction::SetExpanded(value)) if *value != expanded)
                );

                let mut actions = PopupMenuActionMap::<DisclosureAction<FormAction>>::new();
                assert!(
                    entries("route", true, expanded, &language, &mut actions)
                        == [
                            disclosure,
                            PopupMenuEntry::separator(),
                            PopupMenuEntry::action(1, resolve(Label::EnableAll, lang))
                                .with_icon(&TOGGLE_RIGHT_ICON),
                            PopupMenuEntry::action(2, resolve(Label::DisableAll, lang))
                                .with_icon(&TOGGLE_LEFT_ICON),
                        ]
                );
                for (id, enabled) in [(1, true), (2, false)] {
                    let Some(DisclosureAction::Message(FormAction::Section(command, _))) =
                        actions.get(id)
                    else {
                        panic!("expected a bulk edit")
                    };
                    assert_eq!(command.heading, "route");
                    assert_eq!(command.enabled, enabled);
                }
            }
        }
    }
}
