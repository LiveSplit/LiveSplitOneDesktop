//! Rules-tab visibility, localized status and explicit retry/link actions.
//! Metadata jobs and document/image state stay in their respective services;
//! this boundary projects them into the rules and the Game and Category fields.

use crate::{
    integrations::speedrun_com::{CatalogueProgress, Status},
    localization::{Label, link_menu_labels, resolve},
    ui::{
        commands::{MessageDialogKind, SplitsEditorWindowCommand},
        windows::editors::splits::{
            SplitsEditorWindow,
            metadata::MetadataFieldStatus,
            shell::{
                action::{SplitsEditorAction, SplitsEditorCommand, SplitsEditorTab},
                layout::build_scrollable_splits_editor_tab,
            },
            speedrun_com::Command,
        },
    },
};
use livesplit_core::Lang;
use livesplit_gui::{
    accesskit::Live,
    markdown::Document,
    widgets::{
        Card, Column, Flexible, Insets, Link, Markdown, MarkdownLabels, Padding, Row, Slot,
        SlotHandle, TextBlock, Update, VerticalAlign,
    },
};
use std::sync::Arc;

// Logical pixels separating the rule images' status from the rules.
const RULES_STATUS_GAP: f32 = 12.0;

enum RulesContent {
    Document(Arc<Document>),
    Empty(Status),
}

/// Retain the identity of the mounted rules and their image-loading status.
/// Search completions change suggestions/status independently of these views.
pub struct Presentation {
    rules: Option<RulesContent>,
    /// Above the mounted rules: whether their images are loading or failed.
    /// Retained so images finishing update it without remounting the rules.
    rules_status: SlotHandle<SplitsEditorAction>,
}

impl Default for Presentation {
    fn default() -> Self {
        Self {
            rules: None,
            rules_status: SlotHandle::new(Column::new()),
        }
    }
}

impl Presentation {
    fn rules_changed(&self, document: &Arc<Document>, status: Status) -> bool {
        match &self.rules {
            Some(RulesContent::Document(current)) => !Arc::ptr_eq(current, document),
            Some(RulesContent::Empty(current)) => !document.blocks.is_empty() || *current != status,
            None => true,
        }
    }
}

/// The statuses of the game name and category fields while speedrun.com's
/// metadata loads. Catalogue progress and the chosen game's details can be
/// visible simultaneously if the name was found on an early page.
fn field_statuses(
    catalogue: Option<CatalogueProgress>,
    status: Status,
    lang: Lang,
) -> (Option<MetadataFieldStatus>, Option<MetadataFieldStatus>) {
    let busy = |label| MetadataFieldStatus::Busy {
        description: resolve(label, lang).into(),
    };
    let failed = || MetadataFieldStatus::Failed {
        description: resolve(Label::SpeedrunComLoadErrorRetry, lang).into(),
        retry: resolve(Label::RetrySpeedrunCom, lang).into(),
    };

    let game = catalogue.map(|progress| match progress {
        CatalogueProgress::Loading => busy(Label::LoadingSpeedrunCatalogue),
        CatalogueProgress::Failed => failed(),
    });
    let category = match status {
        Status::LoadingGame => Some(busy(Label::LoadingSpeedrunGame)),
        Status::GameFailed => Some(failed()),
        _ => None,
    };
    (game, category)
}

impl SplitsEditorWindow {
    /// Update only service-owned children. Keeping the tab's viewport mounted
    /// preserves scroll, selection and unrelated drafts when search jobs finish.
    pub fn refresh_speedrun_content(&mut self) {
        self.sync_speedrun_presentation();

        if self.shell.active_tab == SplitsEditorTab::Rules
            && self
                .speedrun_presentation
                .rules_changed(&self.speedrun_rules.document, self.speedrun_com.status())
        {
            let content = self.rules_content();
            self.shell.editor_panel.set_child(content);
        }
    }

    pub fn sync_speedrun_tabs(&mut self) {
        let labels = SplitsEditorTab::visible(self.speedrun_com.enabled())
            .iter()
            .map(|tab| self.resolve(tab.label()))
            .collect::<Vec<_>>();

        if !self.speedrun_com.enabled() && self.shell.active_tab == SplitsEditorTab::Rules {
            self.shell.active_tab =
                SplitsEditorTab::from_timing_method(self.editor.selected_timing_method());
        }

        // The download state never changes tab identity. Only consent or a
        // language change alters this list, preserving active-tab keyboard focus.
        if self
            .shell
            .timing_tabs
            .items()
            .iter()
            .map(String::as_str)
            .ne(labels.iter().copied())
        {
            self.shell.timing_tabs.set_items(labels);
            // Rules can disappear while it is on either branch. Tab indices
            // also shift, so reconcile using tab identities.
            let visible = SplitsEditorTab::visible(self.speedrun_com.enabled());
            self.shell.history.reconcile(self.shell.active_tab, |tab| {
                visible.contains(tab).then_some(*tab)
            });
        }
    }

    pub fn sync_speedrun_presentation(&mut self) {
        self.sync_speedrun_tabs();

        self.speedrun_rules.sync(
            self.speedrun_com.info(),
            self.editor.run().category_name(),
            self.editor.run().metadata(),
            self.language.get(),
            &self.speedrun_com,
            self.shell.active_tab == SplitsEditorTab::Rules,
        );

        let status = self.speedrun_com.status();
        let (game_status, category_status) = field_statuses(
            self.speedrun_com.catalogue_progress(),
            status,
            self.language.get(),
        );

        for (field, status) in [
            (&self.metadata.game_name, game_status),
            (&self.metadata.category_name, category_status),
        ] {
            field.with_field_mut(|field| {
                if field.data.status != status {
                    field.data.status = status;
                }
            });
        }

        // Rule images report above the rules they belong to.
        let (label, retry) = match status {
            Status::Ready if self.speedrun_rules.resources.failed_images() => {
                (Some(Label::RuleImagesError), true)
            }
            Status::Ready if self.speedrun_rules.resources.loading_images() => {
                (Some(Label::LoadingRuleImages), false)
            }
            _ => (None, false),
        };

        let mut content = Column::new();

        if let Some(label) = label {
            let appearance = self.appearance.get();
            let mut row = Row::new()
                .spacing(8.0)
                .vertical_align(VerticalAlign::Center)
                .push(
                    Flexible::new(
                        TextBlock::new(self.resolve(label), appearance.body_text_style())
                            .with_live_region(Live::Polite),
                    )
                    .grow(1.0)
                    .shrink(1.0)
                    .min_width(0.0),
                );

            if retry {
                row = row.push(Link::with_style(
                    SplitsEditorCommand::SpeedrunCom(Command::Retry).with_language(&self.language),
                    appearance.link_style(),
                ));
            }

            content = content.push(Padding::new(
                Insets {
                    bottom: RULES_STATUS_GAP,
                    ..Insets::default()
                },
                row,
            ));
        }

        self.speedrun_presentation.rules_status.set_child(content);
    }

    /// Retry failed speedrun.com work: the metadata and the rules' images.
    pub fn retry_speedrun_com(&mut self) {
        self.speedrun_com.retry(self.editor.run().game_name());
        self.speedrun_rules.resources.retry_images();
        self.refresh_speedrun_com();
        self.refresh_speedrun_content();
    }

    pub fn rules_content(&mut self) -> Card<SplitsEditorAction> {
        let appearance = self.appearance.get();
        let mut content = Column::new();

        if !self.speedrun_rules.document.blocks.is_empty() {
            self.speedrun_presentation.rules =
                Some(RulesContent::Document(self.speedrun_rules.document.clone()));
            let language = self.language.clone();
            content = content.push(Slot::new(self.speedrun_presentation.rules_status.clone()));
            content = content.push(Markdown::new(
                self.speedrun_rules.document.clone(),
                self.speedrun_rules.resources.image_handle.clone(),
                appearance.markdown_style(),
                &self.controls.popups,
                MarkdownLabels {
                    link: link_menu_labels(self.language.get()),
                    document: resolve(Label::Rules, self.language.get()),
                    copy: resolve(Label::Copy, self.language.get()),
                    select_all: resolve(Label::SelectAll, self.language.get()),
                },
                self.controls.rich_clipboard.clone(),
                move |url, label| {
                    SplitsEditorCommand::SpeedrunCom(Command::OpenLink {
                        url: url.into(),
                        label: label.into(),
                    })
                    .with_language(&language)
                },
            ));
        } else {
            self.speedrun_presentation.rules =
                Some(RulesContent::Empty(self.speedrun_com.status()));

            let label = match self.speedrun_com.status() {
                Status::Disabled | Status::ChooseGame => Label::ChooseSpeedrunGame,
                Status::UnknownGame => Label::SpeedrunGameNotFound,
                Status::LoadingCatalogue => Label::LoadingSpeedrunCatalogue,
                Status::LoadingGame => Label::LoadingSpeedrunGame,
                Status::CatalogueFailed | Status::GameFailed => Label::SpeedrunComLoadError,
                Status::Ready => Label::NoSpeedrunRules,
            };

            content = content.push(TextBlock::new(
                resolve(label, self.language.get()),
                appearance.body_text_style(),
            ));
        }

        build_scrollable_splits_editor_tab(content, appearance)
    }

    pub fn rules_link_error(&self) -> Update<SplitsEditorWindowCommand> {
        Update::redraw_with(SplitsEditorWindowCommand::OpenMessageDialog {
            title: self.resolve(Label::Rules).into(),
            description: self.resolve(Label::OpenRulesLinkError).into(),
            kind: MessageDialogKind::Error,
        })
    }

    pub fn handle_speedrun_command(
        &mut self,
        command: Command,
    ) -> Update<SplitsEditorWindowCommand> {
        match command {
            Command::Retry => {
                self.retry_speedrun_com();
                Update::redraw()
            }
            Command::OpenLink { url, .. } => {
                if self.speedrun_rules.open_link(url) {
                    Update::none()
                } else {
                    self.rules_link_error()
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        localization::SUPPORTED_LANGUAGES,
        ui::windows::editors::splits::speedrun_com::presentation::*,
    };

    #[test]
    fn each_field_shows_the_work_its_suggestions_come_from() {
        for &lang in SUPPORTED_LANGUAGES {
            let busy = |label| {
                Some(MetadataFieldStatus::Busy {
                    description: resolve(label, lang).into(),
                })
            };
            let failed = Some(MetadataFieldStatus::Failed {
                description: resolve(Label::SpeedrunComLoadErrorRetry, lang).into(),
                retry: resolve(Label::RetrySpeedrunCom, lang).into(),
            });

            for (catalogue, status, expected) in [
                (
                    Some(CatalogueProgress::Loading),
                    Status::LoadingCatalogue,
                    (busy(Label::LoadingSpeedrunCatalogue), None),
                ),
                (
                    Some(CatalogueProgress::Failed),
                    Status::CatalogueFailed,
                    (failed.clone(), None),
                ),
                (
                    Some(CatalogueProgress::Loading),
                    Status::LoadingGame,
                    (
                        busy(Label::LoadingSpeedrunCatalogue),
                        busy(Label::LoadingSpeedrunGame),
                    ),
                ),
                (
                    None,
                    Status::LoadingGame,
                    (None, busy(Label::LoadingSpeedrunGame)),
                ),
                (None, Status::GameFailed, (None, failed.clone())),
                (None, Status::Disabled, (None, None)),
                (None, Status::ChooseGame, (None, None)),
                (None, Status::UnknownGame, (None, None)),
                (None, Status::Ready, (None, None)),
            ] {
                assert!(field_statuses(catalogue, status, lang) == expected);
            }
        }
    }
}
