//! Retained rule documents and decoded image snapshots for one editor window.
//! The shared document image service owns request lifetimes and bounded decoding.
//! This boundary chooses which rule document and images the editor can show.
//! No layout or drawing callback starts work. All retained state is UI-thread only.

use crate::{
    integrations::speedrun_com::{GameInfo, Integration, rules},
    ui::{
        links as browser,
        remote_images::{DOCUMENT_LIMIT, PageImages, Progress},
    },
};
use livesplit_core::{Lang, run::RunMetadata};
use livesplit_gui::{BackgroundExecutor, diagnostics, markdown::Document};
use std::{
    mem::{self, Discriminant},
    sync::Arc,
};

#[derive(PartialEq, Eq)]
struct Key {
    game: String,
    category: String,
    variables: Vec<(String, String)>,
    language: Discriminant<Lang>,
}

#[derive(Default)]
pub struct View {
    key: Option<Key>,
    pub document: Arc<Document>,
    pub resources: PageImages,
    executor: Option<BackgroundExecutor>,
    link: Option<browser::LaunchTask>,
}

pub struct Completion {
    pub changed: bool,
    pub link_failed: bool,
}

impl View {
    pub fn enable_background(&mut self, executor: BackgroundExecutor) {
        self.resources.enable_background(executor.clone());
        self.executor = Some(executor);
    }

    pub fn sync(
        &mut self,
        info: Option<&GameInfo>,
        category: &str,
        metadata: &RunMetadata,
        language: Lang,
        integration: &Integration,
        visible: bool,
    ) {
        let key = info.map(|info| Key {
            game: info.game.header.id.clone(),
            category: category.into(),
            variables: metadata
                .speedrun_com_variables()
                .map(|(name, value)| (name.into(), value.into()))
                .collect(),
            language: mem::discriminant(&language),
        });

        if key != self.key {
            self.document = Arc::new(info.map_or_else(Document::default, |info| {
                rules::document(info, category, metadata, language)
            }));
            self.key = key;
        }

        if !integration.enabled() {
            self.resources.clear();
            self.link = None;

            return;
        }

        if visible || self.resources.loading_images() || self.resources.failed_images() {
            self.resources
                .sync(DOCUMENT_LIMIT, self.document.images(), |url| {
                    integration.image(url)
                });
        }
    }

    pub fn open_link(&mut self, url: String) -> bool {
        let Some(executor) = &self.executor else {
            return false;
        };

        self.link = Some(browser::launch(executor, url));

        true
    }

    pub fn take_results(&mut self) -> Completion {
        let mut changed = self.resources.take_results() != Progress::Idle;
        let mut link_failed = false;

        if let Some(result) = self.link.as_mut().and_then(browser::take_result) {
            self.link = None;
            changed = true;

            if let Err(error) = result {
                diagnostics::report(format_args!("Rules link: {error}"));
                link_failed = true;
            }
        }

        Completion {
            changed,
            link_failed,
        }
    }
}
