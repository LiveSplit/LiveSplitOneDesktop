//! Owns offline game-name lookup and the sequence of cancellable catalogue
//! requests. Each published index is immutable. A refresh keeps the previous
//! complete index visible until the replacement is complete.

mod storage;
#[cfg(test)]
mod tests;

use crate::{
    integrations::speedrun_com::catalogue::storage::{Journal, Snapshot},
    storage::cache,
};
use livesplit_core::{networking::speedrun_com::Client, run::editor::FuzzyList};
use livesplit_gui::diagnostics;
use std::{
    collections::{HashMap, HashSet, hash_map::Entry},
    future::Future,
    io,
    path::PathBuf,
    sync::{Arc, Weak},
    time::{Duration, SystemTime},
};
use tokio::task;

// Use yesterday's catalogue immediately and refresh it in the background.
const MAX_AGE: Duration = Duration::from_hours(24);
type Games = Vec<(String, String)>;

#[derive(Default)]
struct Index {
    games: HashMap<String, String>,
    names: FuzzyList,
}

impl Index {
    fn from_games(games: impl IntoIterator<Item = (String, String)>) -> Self {
        let mut index = Self::default();
        let games = games.into_iter();
        index.games.reserve(games.size_hint().0);

        for (name, id) in games {
            match index.games.entry(name) {
                Entry::Vacant(entry) => {
                    index.names.push(entry.key());
                    entry.insert(id);
                }
                Entry::Occupied(mut entry) => {
                    entry.insert(id);
                }
            }
        }
        index
    }
}

/// A searchable snapshot. During an initial download its index grows by
/// immutable pages, so a previous search can finish against its original view.
#[derive(Clone)]
pub struct Catalogue {
    // Cloning a partial snapshot copies one Arc per page. Previously started
    // searches retain their pages without copying names or blocking the UI.
    parts: Vec<Arc<Index>>,
    fetched_at: Option<SystemTime>,
}

/// The bounded result for one draft. While pages arrive for that same draft,
/// only the previous winners can compete with the newly received titles.
#[derive(Clone, Default)]
pub struct Ranking {
    pub titles: Vec<String>,
    prefix: Option<RankedPrefix>,
}

#[derive(Clone)]
struct RankedPrefix {
    query: String,
    limit: usize,
    pages: usize,
    last: Weak<Index>,
}

impl Ranking {
    pub fn previous_for(&self, query: &str) -> Self {
        if self
            .prefix
            .as_ref()
            .is_some_and(|prefix| prefix.query == query)
        {
            self.clone()
        } else {
            Self::default()
        }
    }
}

impl Catalogue {
    fn complete(snapshot: Snapshot) -> Self {
        Self {
            parts: vec![Arc::new(Index::from_games(snapshot.games))],
            fetched_at: Some(snapshot.fetched_at),
        }
    }

    pub fn is_partial(&self) -> bool {
        self.fetched_at.is_none()
    }

    pub fn game_id(&self, name: &str) -> Option<&String> {
        self.parts
            .iter()
            .rev()
            .find_map(|part| part.games.get(name))
    }

    pub fn rank(&self, query: &str, limit: usize, previous: &Ranking) -> Ranking {
        let prefix = previous.prefix.as_ref().filter(|prefix| {
            prefix.query == query
                && prefix.limit == limit
                && self
                    .parts
                    .get(prefix.pages - 1)
                    .is_some_and(|index| prefix.last.ptr_eq(&Arc::downgrade(index)))
        });
        let mut finalists = FuzzyList::new();
        let names = if let [index] = self.parts.as_slice() {
            &index.names
        } else {
            // A global top-N title must be in the top N of at least one page.
            // The weak identity also prevents reusing scores after a restart
            // or a refresh that replaces, rather than extends, the index.
            let mut seen = HashSet::new();
            let start = if let Some(prefix) = prefix {
                for title in &previous.titles {
                    seen.insert(title.as_str());
                    finalists.push(title);
                }
                prefix.pages
            } else {
                0
            };
            for index in &self.parts[start..] {
                for name in index.names.search_similar(query, limit) {
                    if seen.insert(name) {
                        finalists.push(name);
                    }
                }
            }
            &finalists
        };
        Ranking {
            titles: names
                .search_similar(query, limit)
                .into_iter()
                .map(str::to_owned)
                .collect(),
            prefix: self
                .parts
                .last()
                .filter(|_| self.is_partial())
                .map(|last| RankedPrefix {
                    query: query.into(),
                    limit,
                    pages: self.parts.len(),
                    last: Arc::downgrade(last),
                }),
        }
    }

    #[cfg(test)]
    pub fn for_tests(games: Games) -> Self {
        Self::complete(Snapshot {
            fetched_at: SystemTime::now(),
            games,
        })
    }
}

/// One completion can publish searchable data, schedule more work, or do both.
pub struct Update {
    /// None while preparing an empty download or refreshing behind a complete list.
    pub catalogue: Option<Catalogue>,
    pub next: Option<Work>,
}

/// One unit of background work. The editor schedules the continuation only
/// after receiving this step's result, so closing it cancels the next request.
pub enum Work {
    Restore,
    Begin { base: Option<SystemTime> },
    Page(Box<Download>),
}

/// A single catalogue generation, owned by the currently scheduled page.
pub struct Download {
    base: Option<SystemTime>,
    started_at: SystemTime,
    offset: u64,
    games: Games,
    partial: Catalogue,
    journal: Option<Journal>,
}

impl Download {
    fn new(base: Option<SystemTime>) -> Self {
        Self {
            base,
            started_at: SystemTime::now(),
            offset: 0,
            games: Vec::new(),
            partial: Catalogue {
                parts: Vec::new(),
                fetched_at: None,
            },
            journal: None,
        }
    }

    fn restore(&mut self, path: Option<PathBuf>) {
        let Some(path) = path else { return };
        match Journal::open(&path, self.base, self.started_at, |games, offset| {
            self.append(games, offset)
        }) {
            Ok(Some((journal, started_at))) => {
                self.journal = Some(journal);
                self.started_at = started_at;
            }
            Ok(None) => {}
            Err(error) => diagnostics::report(format_args!(
                "Opening partial Speedrun.com game list: {error}"
            )),
        }
    }

    fn append(&mut self, games: Games, next: u64) {
        // When a complete catalogue is already visible, nobody searches this
        // partial one. Build a single index at the end of the refresh instead.
        if self.base.is_none() && !games.is_empty() {
            self.partial
                .parts
                .push(Arc::new(Index::from_games(games.iter().cloned())));
        }
        self.games.extend(games);
        self.offset = next;
    }

    fn progress(self) -> Update {
        let catalogue = (!self.partial.parts.is_empty()).then(|| self.partial.clone());
        Update {
            catalogue,
            next: Some(Work::Page(Box::new(self))),
        }
    }

    fn accept(mut self, games: Games, next: Option<u64>) -> Update {
        if let Some(next) = next {
            if let Some(journal) = &mut self.journal
                && let Err(error) = journal.append(self.offset, next, &games)
            {
                diagnostics::report(format_args!(
                    "Saving partial Speedrun.com game list: {error}"
                ));
                self.journal = None;
            }
            self.append(games, next);
            return self.progress();
        }

        self.games.extend(games);
        // Age the finished list from its first page. If a download spanned
        // days, keep it searchable but recheck it on reopening the editor.
        let snapshot = Snapshot {
            games: self.games,
            fetched_at: self.started_at,
        };
        if let Some(journal) = self.journal
            && let Err(error) = journal.publish(&snapshot)
        {
            diagnostics::report(format_args!("Saving Speedrun.com game list: {error}"));
        }
        Update {
            catalogue: Some(Catalogue::complete(snapshot)),
            next: None,
        }
    }
}

impl Work {
    pub fn needed(current: Option<&Catalogue>, now: SystemTime) -> Option<Self> {
        match current {
            None => Some(Self::Restore),
            Some(current) => match current.fetched_at {
                Some(time) if now.duration_since(time).is_ok_and(|age| age < MAX_AGE) => None,
                base => Some(Self::Begin { base }),
            },
        }
    }

    pub async fn run(self, client: &Client) -> io::Result<Update> {
        let path = || cache::path("speedrun-com-games.json.gz");
        self.run_with(path, |offset| async move {
            let page = client
                .game_headers_from(offset)
                .await
                .map_err(io::Error::other)?;
            Ok((
                page.items
                    .into_iter()
                    .map(|game| (game.names.international, game.id))
                    .collect(),
                page.next_offset,
            ))
        })
        .await
    }

    async fn run_with<F>(
        self,
        path: impl FnOnce() -> Option<PathBuf> + Send + 'static,
        fetch: impl FnOnce(u64) -> F,
    ) -> io::Result<Update>
    where
        F: Future<Output = io::Result<(Games, Option<u64>)>>,
    {
        match self {
            Self::Restore => Ok(task::spawn_blocking(move || {
                let catalogue = path()
                    .as_deref()
                    .and_then(Snapshot::read)
                    .map(Catalogue::complete);
                let next = match &catalogue {
                    None => Some(Self::Begin { base: None }),
                    Some(full) => Self::needed(Some(full), SystemTime::now()),
                };
                Update { catalogue, next }
            })
            .await?),
            Self::Begin { base } => Ok(task::spawn_blocking(move || {
                let mut download = Download::new(base);
                download.restore(path());
                download.progress()
            })
            .await?),
            Self::Page(download) => {
                let (games, next) = fetch(download.offset).await?;
                Ok(task::spawn_blocking(move || download.accept(games, next)).await?)
            }
        }
    }
}
