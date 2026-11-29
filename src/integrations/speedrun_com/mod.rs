//! Optional editor metadata downloads and local name lookup, without UI or HTTP code.
//!
//! Core owns the API; this module owns consent, task cancellation and name lookup.
//! Windows share completed data but own their tasks, so closing one cancels
//! unfinished requests. The public game-name catalogue also survives restarts.

mod catalogue;
pub mod metadata;
pub mod rules;

use crate::integrations::speedrun_com::catalogue::{Catalogue, Ranking, Work};
use futures_util::future;
use livesplit_core::{
    RunEditor,
    networking::speedrun_com::{self, Category, CategoryKind, Client, Game},
};
use livesplit_gui::{BackgroundExecutor, BackgroundTask, diagnostics};
use std::{
    cell::RefCell, collections::HashMap, fmt::Display, future::Future, io, rc::Rc, sync::Arc,
    time::SystemTime,
};
use tokio::{
    sync::OnceCell,
    task::{self, JoinError},
};

// Match the web editor's bound. Only these candidates cross back to the UI;
// category lists are small and can retain every available choice.
const MAX_GAME_SUGGESTIONS: usize = 15;

// Evaluate the identity in the application crate so requests name this timer.
const USER_AGENT: &str = concat!(env!("CARGO_PKG_NAME"), "/", env!("CARGO_PKG_VERSION"));

// Only an exact game's details need these dictionaries. Fetch them on demand
// so their latency or failure never holds up game-name suggestions.
struct Dictionaries {
    platforms: HashMap<String, String>,
    regions: HashMap<String, String>,
}

impl Dictionaries {
    async fn download(client: &Client) -> Result<Self, speedrun_com::Error> {
        let (platforms, regions) = future::try_join(
            async { client.collect(client.platforms().await?).await },
            async { client.collect(client.regions().await?).await },
        )
        .await?;
        Ok(Self {
            platforms: platforms.into_iter().map(|p| (p.id, p.name)).collect(),
            regions: regions.into_iter().map(|r| (r.id, r.name)).collect(),
        })
    }
}

/// Metadata cached by game ID, including only full-game editor categories.
pub struct GameInfo {
    pub game: Game,
    pub categories: Vec<Category>,
    pub platforms: Vec<String>,
    pub regions: Vec<String>,
}

impl GameInfo {
    async fn download(
        client: &Client,
        id: &str,
        dictionaries: &OnceCell<Dictionaries>,
    ) -> Result<Self, speedrun_com::Error> {
        // Independent requests share the client's connections. The dictionaries
        // are needed by every game, so retain the first successful result for
        // the session. Cancellation or a failure lets the next request retry.
        let (game, categories, dictionaries) = future::try_join3(
            client.game(id),
            client.categories(id),
            dictionaries.get_or_try_init(|| Dictionaries::download(client)),
        )
        .await?;
        let categories = categories
            .into_iter()
            .filter(|category| category.kind == CategoryKind::PerGame)
            .collect();
        let platforms = game
            .platforms
            .iter()
            .filter_map(|id| dictionaries.platforms.get(id).cloned())
            .collect();
        let regions = game
            .regions
            .iter()
            .filter_map(|id| dictionaries.regions.get(id).cloned())
            .collect();
        Ok(Self {
            game,
            categories,
            platforms,
            regions,
        })
    }

    pub fn category(&self, name: &str) -> Option<&Category> {
        self.categories
            .iter()
            .find(|category| category.name == name)
    }
}

/// Invalidate only site metadata when the editor changes its game/category.
/// Custom variables are user/module content and survive these site lookups.
fn prepare_metadata_change(
    editor: &mut RunEditor,
    game: &str,
    category: &str,
    info: Option<&GameInfo>,
) {
    if editor.run().game_name() != game {
        let names = editor
            .run()
            .metadata()
            .speedrun_com_variables()
            .map(|(name, _)| name.to_owned())
            .collect::<Vec<_>>();

        for name in names {
            editor.remove_speedrun_com_variable(&name);
        }

        editor.set_region_name("");
        editor.set_platform_name("");
        editor.set_emulator_usage(false);
        editor.set_run_id("");
    } else if editor.run().category_name() != category
        && let Some(info) = info
        && let Some(previous) = info.category(editor.run().category_name())
    {
        for variable in &info.game.variables.data {
            if variable.category.as_deref() == Some(&previous.id)
                && variable.applies_to(Some(previous))
            {
                editor.remove_speedrun_com_variable(&variable.name);
            }
        }
    }
}

#[derive(Default)]
struct Cache {
    catalogue: Option<Arc<Catalogue>>,
    dictionaries: Arc<OnceCell<Dictionaries>>,
    games: HashMap<String, Arc<GameInfo>>,
}

/// Editors share the most recent searchable catalogue and completed game
/// details. Construction performs no disk or network I/O.
#[derive(Clone, Default)]
pub struct Service(Rc<RefCell<Cache>>);

type MetadataTask<T> = BackgroundTask<Result<T, speedrun_com::Error>>;

/// A failed request stays failed until an explicit retry. Keeping the task in
/// this state prevents a redraw, language change or repeated configure call
/// from silently restarting downloads or erasing the reason controls are absent.
#[derive(Default)]
enum Request<T, E = speedrun_com::Error> {
    #[default]
    Idle,
    Loading(BackgroundTask<Result<T, E>>),
    Loaded,
    Failed,
}

impl<T, E: Display> Request<T, E> {
    fn take_result(&mut self) -> Option<Result<T, ()>> {
        let Self::Loading(task) = self else {
            return None;
        };
        let result = report_result(task.take_result()?);
        *self = if result.is_ok() {
            Self::Loaded
        } else {
            Self::Failed
        };
        Some(result)
    }
}

/// User-facing progress is derived from request ownership and completed data.
/// Text and retry controls belong to the caller, not the download service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Disabled,
    LoadingCatalogue,
    LoadingGame,
    CatalogueFailed,
    GameFailed,
    ChooseGame,
    UnknownGame,
    Ready,
}

/// Work still needed before the editor has a complete game list to search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogueProgress {
    Loading,
    Failed,
}

/// A window-owned, cancellable integration. No background future borrows this
/// object, the shared cache, an editor, or a GUI control.
#[derive(Default)]
pub struct Integration {
    service: Service,
    executor: Option<BackgroundExecutor>,
    client: Option<Client>,
    enabled: bool,
    catalogue_task: Request<catalogue::Update, io::Error>,
    game_task: Request<GameInfo>,
    observed_name: Option<String>,
    search_task: Option<BackgroundTask<Result<Ranking, JoinError>>>,
    rerank_on_completion: bool,
    ranking: Ranking,
    requested_id: Option<String>,
    current: Option<Arc<GameInfo>>,
}

impl Integration {
    pub fn with_service(service: Service) -> Self {
        Self {
            service,
            ..Self::default()
        }
    }

    pub fn enable_background(&mut self, executor: BackgroundExecutor, enabled: bool, name: &str) {
        self.executor = Some(executor);
        self.configure(enabled, name);
    }

    pub fn configure(&mut self, enabled: bool, name: &str) {
        if enabled != self.enabled {
            // Dropping the tasks cancels HTTP requests before the preference
            // change can hide their controls or allow stale data to be adopted.
            self.catalogue_task = Request::Idle;
            self.game_task = Request::Idle;
            self.current = None;
            self.observed_name = None;
            self.search_task = None;
            self.rerank_on_completion = false;
            self.ranking = Ranking::default();
            self.requested_id = None;
            self.enabled = enabled;
        }

        if !enabled {
            return;
        }

        if self.executor.is_none() {
            return;
        }

        if self.client.is_none() && !matches!(self.catalogue_task, Request::Failed) {
            match Client::new(USER_AGENT) {
                Ok(client) => self.client = Some(client),
                Err(error) => {
                    diagnostics::report(format_args!("Speedrun.com client: {error}"));
                    self.catalogue_task = Request::Failed;
                    return;
                }
            }
        }

        if matches!(self.catalogue_task, Request::Idle) {
            let next = Work::needed(
                self.service.0.borrow().catalogue.as_deref(),
                SystemTime::now(),
            );
            if let Some(work) = next {
                self.start_catalogue_work(work);
            }
        }

        self.sync_game(name);
    }

    fn start_catalogue_work(&mut self, work: Work) {
        if let (Some(executor), Some(client)) = (&self.executor, self.client.clone()) {
            self.catalogue_task =
                Request::Loading(executor.spawn(async move { work.run(&client).await }));
        }
    }

    /// Returns the current result without cloning its collections.
    pub fn info(&self) -> Option<&GameInfo> {
        self.current.as_deref()
    }

    pub const fn enabled(&self) -> bool {
        self.enabled
    }

    /// A partial list can already contain the selected game. Its details may
    /// be ready while other game names are still arriving. A complete cached
    /// list, even during a refresh, already covers the whole catalogue.
    pub fn catalogue_progress(&self) -> Option<CatalogueProgress> {
        if !self.enabled
            || self
                .service
                .0
                .borrow()
                .catalogue
                .as_ref()
                .is_some_and(|list| !list.is_partial())
        {
            return None;
        }

        Some(if matches!(self.catalogue_task, Request::Failed) {
            CatalogueProgress::Failed
        } else {
            CatalogueProgress::Loading
        })
    }

    pub fn status(&self) -> Status {
        if !self.enabled {
            Status::Disabled
        } else if self.requested_id.is_none()
            && let Some(progress) = self.catalogue_progress()
        {
            match progress {
                CatalogueProgress::Loading => Status::LoadingCatalogue,
                CatalogueProgress::Failed => Status::CatalogueFailed,
            }
        } else if matches!(self.game_task, Request::Failed) {
            Status::GameFailed
        } else if matches!(self.game_task, Request::Loading(_)) {
            Status::LoadingGame
        } else if self.current.is_some() {
            Status::Ready
        } else if self.observed_name.as_deref().is_none_or(str::is_empty) {
            Status::ChooseGame
        } else {
            Status::UnknownGame
        }
    }

    /// Catalogue pages can fail even when the selected game's details are ready.
    fn can_retry(&self) -> bool {
        self.enabled
            && (matches!(self.game_task, Request::Failed)
                || self.catalogue_progress() == Some(CatalogueProgress::Failed))
    }

    /// Retry only failed metadata work, retaining completed session caches and
    /// the run's values. Changing language, tabs or focus never invokes this.
    pub fn retry(&mut self, name: &str) -> bool {
        if self.executor.is_none() || !self.can_retry() {
            return false;
        }

        if matches!(self.catalogue_task, Request::Failed) {
            self.catalogue_task = Request::Idle;
        }

        if matches!(self.game_task, Request::Failed) {
            self.game_task = Request::Idle;
            self.requested_id = None;
            self.observed_name = None;
        }
        self.configure(true, name);
        true
    }

    /// Image downloads share Core's bounded transport and the window's consent.
    /// The caller owns the returned job, its cache and decoding on completion.
    pub fn image(&self, url: String) -> Option<MetadataTask<Vec<u8>>> {
        if !self.enabled {
            return None;
        }

        let (Some(client), Some(executor)) = (&self.client, &self.executor) else {
            return None;
        };
        Some(crate::integrations::web_images::download(
            client, executor, url,
        ))
    }

    /// Last completed candidates remain available while a replacement is ranked.
    pub fn suggestions(&self) -> &[String] {
        &self.ranking.titles
    }

    fn search(&self, name: &str) -> Ranking {
        if !self.enabled || name.is_empty() {
            return Ranking::default();
        }

        let cache = self.service.0.borrow();
        cache
            .catalogue
            .as_ref()
            .map_or_else(Ranking::default, |catalogue| {
                catalogue.rank(name, MAX_GAME_SUGGESTIONS, &self.ranking)
            })
    }

    /// Prepare owned ranking work independently of the runtime that executes it.
    /// Dropping the old delivery handle prevents an obsolete query from winning.
    fn prepare_search(
        &mut self,
        name: &str,
    ) -> Option<impl Future<Output = Result<Ranking, JoinError>> + Send + use<>> {
        self.search_task = None;

        if name.is_empty() {
            self.ranking = Ranking::default();
            return None;
        }

        // Retain completed candidates until the new result is delivered. Text
        // inputs still require a matching prefix, so repeated partial acceptance
        // can keep showing the remaining suffix without a blank loading frame.
        let catalogue = self.service.0.borrow().catalogue.clone()?;
        let query = name.to_owned();
        let previous = self.ranking.previous_for(name);

        // Catalogue ranking is CPU work, not a UI operation or HTTP
        // request. Use the blocking pool so scanning a large catalogue
        // cannot delay HTTP futures on the two async workers. A running
        // scan owns only immutable data; cancellation drops delivery
        // even if that bounded scan has already started.
        Some(async move {
            task::spawn_blocking(move || catalogue.rank(&query, MAX_GAME_SUGGESTIONS, &previous))
                .await
        })
    }

    /// Cancels obsolete game requests before observing a new name.
    pub fn sync_game(&mut self, name: &str) -> bool {
        if !self.enabled || self.observed_name.as_deref() == Some(name) {
            return false;
        }

        self.start_search(name);
        self.observed_name = Some(name.to_owned());
        self.sync_details(name);
        true
    }

    fn start_search(&mut self, name: &str) {
        self.rerank_on_completion = false;
        let search = self.prepare_search(name);
        self.search_task = if let Some(executor) = &self.executor {
            search.map(|search| executor.spawn(search))
        } else {
            self.ranking = self.search(name);
            None
        };
    }

    fn sync_details(&mut self, name: &str) {
        let cache = self.service.0.borrow();
        let id = cache
            .catalogue
            .as_ref()
            .and_then(|catalogue| catalogue.game_id(name));
        // Refreshing the name index reranks the current draft. Leave its
        // independent metadata request alone if it still names the same game.
        if id == self.requested_id.as_ref() {
            return;
        }

        self.game_task = Request::Idle;
        self.current = None;
        self.requested_id = id.cloned();
        let Some(id) = id else { return };
        self.current = cache.games.get(id).cloned();

        if self.current.is_some() {
            return;
        }

        let (Some(executor), Some(client)) = (&self.executor, &self.client) else {
            return;
        };
        let client = client.clone();
        let id = id.clone();
        let dictionaries = cache.dictionaries.clone();
        self.game_task = Request::Loading(
            executor.spawn(async move { GameInfo::download(&client, &id, &dictionaries).await }),
        );
    }

    /// Consumes event-driven completions once, reporting changed metadata or
    /// suggestions. A stale game cannot be adopted: name changes drop the old
    /// task and its delivery receiver.
    pub fn take_results(&mut self) -> bool {
        let mut changed = false;

        if let Some(result) = self.catalogue_task.take_result() {
            if let Ok(update) = result {
                if let Some(catalogue) = update.catalogue {
                    self.service.0.borrow_mut().catalogue = Some(Arc::new(catalogue));
                    if let Some(name) = self.observed_name.take() {
                        // A burst of pages must not continually cancel a slow
                        // search. Deliver it, then rank the newest snapshot.
                        if self.search_task.is_some() {
                            self.rerank_on_completion = true;
                        } else {
                            self.start_search(&name);
                        }
                        self.sync_details(&name);
                        self.observed_name = Some(name);
                    }
                    changed = true;
                }
                if let Some(work) = update.next {
                    self.start_catalogue_work(work);
                }
            } else {
                changed = true;
            }
        }

        if let Some(result) = self.game_task.take_result() {
            if let Ok(info) = result {
                let info = Arc::new(info);

                if let Some(id) = &self.requested_id {
                    self.service
                        .0
                        .borrow_mut()
                        .games
                        .insert(id.clone(), info.clone());
                }

                self.current = Some(info);
            }

            changed = true;
        }

        if let Some(result) = self
            .search_task
            .as_mut()
            .and_then(BackgroundTask::take_result)
        {
            self.search_task = None;

            match result {
                Ok(Ok(ranking)) => self.ranking = ranking,
                Ok(Err(error)) | Err(error) => {
                    diagnostics::report(format_args!("Speedrun.com catalogue search: {error}"))
                }
            }

            if self.rerank_on_completion
                && let Some(name) = self.observed_name.take()
            {
                self.start_search(&name);
                self.observed_name = Some(name);
            }
            changed = true;
        }

        changed
    }
}

fn report_result<T, E: Display>(result: Result<Result<T, E>, JoinError>) -> Result<T, ()> {
    match result {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => {
            diagnostics::report(format_args!("Speedrun.com request: {error}"));
            Err(())
        }
        Err(error) => {
            diagnostics::report(format_args!("Speedrun.com task: {error}"));
            Err(())
        }
    }
}

#[cfg(test)]
pub mod tests;
