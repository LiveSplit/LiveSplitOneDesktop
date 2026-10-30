//! Optional editor metadata downloads and session caches, without UI or HTTP code.
//!
//! Core owns the API; this module owns consent, task cancellation and name lookup.
//! Service clones share completed data only on the UI thread. Windows own their
//! tasks, so closing one cancels unfinished requests without retaining a window.

pub mod images;
pub mod metadata;
pub mod rules;

use livesplit_core::{
    RunEditor,
    networking::speedrun_com::{self, Category, CategoryKind, Client, Game},
    run::editor::FuzzyList,
};
use livesplit_gui::{BackgroundExecutor, BackgroundTask, diagnostics};
use std::{cell::RefCell, collections::HashMap, future::Future, rc::Rc, sync::Arc};
use tokio::task::{self, JoinError};

// Match the web editor's bound. Only these candidates cross back to the UI;
// category lists are small and can retain every available choice.
const MAX_GAME_SUGGESTIONS: usize = 15;

// Evaluate the identity in the application crate so requests name this timer.
const USER_AGENT: &str = concat!(env!("CARGO_PKG_NAME"), "/", env!("CARGO_PKG_VERSION"));

#[derive(Default)]
struct Catalogue {
    games: HashMap<String, String>,
    names: FuzzyList,
    platforms: HashMap<String, String>,
    regions: HashMap<String, String>,
}

impl Catalogue {
    async fn download(client: &Client) -> Result<Self, speedrun_com::Error> {
        let games = client.collect(client.game_headers().await?).await?;
        let platforms = client.collect(client.platforms().await?).await?;
        let regions = client.collect(client.regions().await?).await?;
        let mut catalogue = Self::default();

        for game in games {
            catalogue.names.push(&game.names.international);
            catalogue.games.insert(game.names.international, game.id);
        }

        catalogue.platforms = platforms.into_iter().map(|p| (p.id, p.name)).collect();
        catalogue.regions = regions.into_iter().map(|r| (r.id, r.name)).collect();
        Ok(catalogue)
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
    games: HashMap<String, Arc<GameInfo>>,
}

/// Completed results shared by editors in one application session. No requests
/// run at construction, and no process-global state or persistence is involved.
#[derive(Clone, Default)]
pub struct Service(Rc<RefCell<Cache>>);

type MetadataTask<T> = BackgroundTask<Result<T, speedrun_com::Error>>;

/// A failed request stays failed until an explicit retry. Keeping the task in
/// this state prevents a redraw, language change or repeated configure call
/// from silently restarting downloads or erasing the reason controls are absent.
#[derive(Default)]
enum Request<T> {
    #[default]
    Idle,
    Loading(MetadataTask<T>),
    Loaded,
    Failed,
}

impl<T> Request<T> {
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

impl Status {
    pub const fn can_retry(self) -> bool {
        matches!(self, Self::CatalogueFailed | Self::GameFailed)
    }
}

/// A window-owned, cancellable integration. No background future borrows this
/// object, the shared cache, an editor, or a GUI control.
#[derive(Default)]
pub struct Integration {
    service: Service,
    executor: Option<BackgroundExecutor>,
    client: Option<Client>,
    enabled: bool,
    catalogue_task: Request<Catalogue>,
    game_task: Request<GameInfo>,
    observed_name: Option<String>,
    search_task: Option<BackgroundTask<Result<Vec<String>, JoinError>>>,
    suggestions: Vec<String>,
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
            self.suggestions.clear();
            self.requested_id = None;
            self.enabled = enabled;
        }

        if !enabled {
            return;
        }

        let Some(executor) = &self.executor else {
            return;
        };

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

        if matches!(self.catalogue_task, Request::Idle)
            && self.service.0.borrow().catalogue.is_none()
        {
            let Some(client) = &self.client else { return };
            let client = client.clone();
            self.catalogue_task =
                Request::Loading(executor.spawn(async move { Catalogue::download(&client).await }));
        }

        self.sync_game(name);
    }

    /// Returns the current result without cloning its collections.
    pub fn info(&self) -> Option<&GameInfo> {
        self.current.as_deref()
    }

    pub const fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn status(&self) -> Status {
        if !self.enabled {
            Status::Disabled
        } else if matches!(self.catalogue_task, Request::Failed) {
            Status::CatalogueFailed
        } else if self.service.0.borrow().catalogue.is_none() {
            Status::LoadingCatalogue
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

    /// Retry only failed metadata work, retaining completed session caches and
    /// the run's values. Changing language, tabs or focus never invokes this.
    pub fn retry(&mut self, name: &str) -> bool {
        if !self.status().can_retry() || self.executor.is_none() {
            return false;
        }

        if matches!(self.catalogue_task, Request::Failed) {
            self.catalogue_task = Request::Idle;
        }

        self.game_task = Request::Idle;
        self.observed_name = None;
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
        let client = client.clone();
        Some(executor.spawn(async move { client.image(&url).await }))
    }

    /// Last completed candidates remain available while a replacement is ranked.
    pub fn suggestions(&self) -> &[String] {
        &self.suggestions
    }

    fn search(&self, name: &str) -> Vec<String> {
        if !self.enabled || name.is_empty() {
            return Vec::new();
        }

        let cache = self.service.0.borrow();
        cache.catalogue.as_ref().map_or_else(Vec::new, |catalogue| {
            catalogue
                .names
                .search_similar(name, MAX_GAME_SUGGESTIONS)
                .into_iter()
                .map(str::to_owned)
                .collect()
        })
    }

    /// Prepare owned ranking work independently of the runtime that executes it.
    /// Dropping the old delivery handle prevents an obsolete query from winning.
    fn prepare_search(
        &mut self,
        name: &str,
    ) -> Option<impl Future<Output = Result<Vec<String>, JoinError>> + Send + use<>> {
        self.search_task = None;

        if name.is_empty() {
            self.suggestions.clear();
            return None;
        }

        // Retain completed candidates until the new result is delivered. Text
        // inputs still require a matching prefix, so repeated partial acceptance
        // can keep showing the remaining suffix without a blank loading frame.
        let catalogue = self.service.0.borrow().catalogue.clone()?;
        let query = name.to_owned();

        // Catalogue ranking is CPU work, not a UI operation or HTTP
        // request. Use the blocking pool so scanning a large catalogue
        // cannot delay HTTP futures on the two async workers. A running
        // scan owns only immutable data; cancellation drops delivery
        // even if that bounded scan has already started.
        Some(async move {
            task::spawn_blocking(move || {
                catalogue
                    .names
                    .search_similar(&query, MAX_GAME_SUGGESTIONS)
                    .into_iter()
                    .map(str::to_owned)
                    .collect()
            })
            .await
        })
    }

    /// Cancels obsolete game requests before observing a new name.
    pub fn sync_game(&mut self, name: &str) -> bool {
        if !self.enabled || self.observed_name.as_deref() == Some(name) {
            return false;
        }

        let search = self.prepare_search(name);
        self.search_task = if let Some(executor) = &self.executor {
            search.map(|search| executor.spawn(search))
        } else {
            self.suggestions = self.search(name);
            None
        };

        self.observed_name = Some(name.to_owned());
        self.game_task = Request::Idle;
        self.current = None;
        self.requested_id = None;
        let cache = self.service.0.borrow();
        let Some(catalogue) = &cache.catalogue else {
            return true;
        };
        let Some(id) = catalogue.games.get(name) else {
            return true;
        };
        self.requested_id = Some(id.clone());
        self.current = cache.games.get(id).cloned();

        if self.current.is_some() {
            return true;
        }

        let (Some(executor), Some(client)) = (&self.executor, &self.client) else {
            return true;
        };
        let client = client.clone();
        let id = id.clone();
        let catalogue = catalogue.clone();
        self.game_task = Request::Loading(executor.spawn(async move {
            let game = client.game(&id).await?;
            let categories = client
                .categories(&id)
                .await?
                .into_iter()
                .filter(|category| category.kind == CategoryKind::PerGame)
                .collect();
            let platforms = game
                .platforms
                .iter()
                .filter_map(|id| catalogue.platforms.get(id).cloned())
                .collect();
            let regions = game
                .regions
                .iter()
                .filter_map(|id| catalogue.regions.get(id).cloned())
                .collect();
            Ok(GameInfo {
                game,
                categories,
                platforms,
                regions,
            })
        }));
        true
    }

    /// Consumes event-driven completions once, reporting changed metadata or
    /// suggestions. A stale game cannot be adopted: name changes drop the old
    /// task and its delivery receiver.
    pub fn take_results(&mut self) -> bool {
        let mut changed = false;

        if let Some(result) = self.catalogue_task.take_result() {
            if let Ok(catalogue) = result {
                self.service.0.borrow_mut().catalogue = Some(Arc::new(catalogue));
                let name = self.observed_name.take().unwrap_or_default();
                self.sync_game(&name);
            }

            changed = true;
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
                Ok(Ok(suggestions)) => self.suggestions = suggestions,
                Ok(Err(error)) | Err(error) => {
                    diagnostics::report(format_args!("Speedrun.com catalogue search: {error}"))
                }
            }

            changed = true;
        }

        changed
    }
}

fn report_result<T>(result: Result<Result<T, speedrun_com::Error>, JoinError>) -> Result<T, ()> {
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
