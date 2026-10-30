//! Community discovery and managed installation, independent of widgets.
//! Callers supply shared preparation admission; blocking jobs retain it through
//! replacement, compilation and rollback even if the UI discards their results.
//! Catalog lookup/downloads stay outside that admission, and callers own adoption.
//! Failures retain domain kinds; UI consumers localize them when presenting results.

use livesplit_gui::diagnostics;
mod preparation;
use crate::timer_command_sink::{MainWindowCommandBlocker, MainWindowCommandSink};
use livesplit_core::auto_splitting::{
    Runtime,
    list::{DEFAULT_LIST_URL, Downloader, List},
};
pub use preparation::PreparationGate;
use quick_xml::{Reader, events::Event};
use std::{
    collections::BTreeMap,
    error,
    fmt::{self, Display, Formatter},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{sync::OnceCell, task, time};

type Error = Box<dyn error::Error + Send + Sync>;

/// Structured service failures; Display is a locale-independent diagnostic.
#[derive(Debug)]
pub enum CatalogError {
    InvalidDownload,
    NoDataDirectory,
    InvalidCatalog,
    Unavailable,
    Diagnostic(String),
}
impl CatalogError {
    fn from_box(error: Error) -> Self {
        match error.downcast::<Self>() {
            Ok(error) => *error,
            Err(error) => Self::Diagnostic(error.to_string()),
        }
    }
}
impl Display for CatalogError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        // Workers can log failures while preferences change or no UI exists.
        // Keep built-in kinds intact through boxing and report their identifiers
        // here; application text is resolved only at the presentation boundary.
        match self {
            Self::Diagnostic(message) => f.write_str(message),
            kind => fmt::Debug::fmt(kind, f),
        }
    }
}
impl error::Error for CatalogError {}

#[derive(Clone, Debug)]
pub struct CatalogEntry {
    // The first game in the XML entry identifies the module for all its aliases.
    pub canonical_game: String,
    pub description: String,
    pub website: Option<String>,
    pub url: String,
}

struct Catalog {
    source: String,
    // Resolve every case-insensitive alias to the first game in its entry.
    // Core still owns runtime/URL selection; this index supplies stable module
    // identity even when the user picks an alias or a catalog URL changes.
    names: BTreeMap<String, String>,
}
impl Catalog {
    fn parse(source: String) -> Result<Self, Error> {
        List::new(&source)
            .get_for_game("")
            .map_err(|_| CatalogError::InvalidCatalog)?;
        let mut reader = Reader::from_str(&source);
        let mut names = BTreeMap::new();
        let mut games = Vec::new();

        loop {
            match reader.read_event()? {
                Event::Start(tag) if tag.name().as_ref() == b"Game" => {
                    let text = reader.read_text(tag.name())?;
                    let name = quick_xml::escape::unescape(&text.decode()?)?.into_owned();
                    games.push(name);
                }
                Event::End(tag) if tag.name().as_ref() == b"AutoSplitter" => {
                    if let Some(canonical) = games.first().cloned() {
                        for name in games.drain(..) {
                            // Match Core's first-entry-wins lookup for duplicates.
                            names
                                .entry(name.to_lowercase())
                                .or_insert_with(|| canonical.clone());
                        }
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }

        Ok(Self { source, names })
    }

    fn for_game(&self, game: &str) -> Result<Option<CatalogEntry>, Error> {
        let Some(name) = self.names.get(&game.to_lowercase()) else {
            return Ok(None);
        };

        let Some(splitter) = List::new(&self.source).get_for_game(name)? else {
            return Ok(None);
        };

        if !splitter.is_using_auto_splitting_runtime() {
            return Ok(None);
        }

        let [url] = splitter.urls() else {
            return Ok(None);
        };

        if !url.starts_with("https://") {
            return Ok(None);
        }

        let url = url.to_string();
        Ok(Some(CatalogEntry {
            canonical_game: name.clone(),
            description: splitter.description.into_owned(),
            website: splitter
                .website
                .map(|url| url.into_owned())
                .filter(|url| is_web_url(url)),
            url,
        }))
    }
}

/// One catalog download per application session, shared by startup and editors.
/// OnceCell serializes concurrent requests without a UI lock. Failed fetches can
/// be retried; offline sessions use the last successfully parsed on-disk list.
#[derive(Clone, Default)]
pub struct CatalogService(Arc<OnceCell<Arc<Catalog>>>);
impl CatalogService {
    pub async fn lookup(&self, game: String) -> Result<Option<CatalogEntry>, CatalogError> {
        let catalog = self
            .0
            .get_or_try_init(|| async {
                let downloaded = time::timeout(Duration::from_secs(30), async {
                    Downloader::new()?.download_list(DEFAULT_LIST_URL).await
                })
                .await;
                task::spawn_blocking(move || -> Result<Arc<Catalog>, Error> {
                    let path = data_directory()?.join("catalog.xml");

                    let fresh = match downloaded {
                        Ok(Ok(source)) => Catalog::parse(source),
                        Ok(Err(error)) => Err(error.into()),
                        Err(error) => Err(error.into()),
                    };

                    cache_catalog(&path, fresh).map(Arc::new)
                })
                .await
                .map_err(|error| CatalogError::Diagnostic(error.to_string()))?
                .map_err(CatalogError::from_box)
            })
            .await?
            .clone();
        task::spawn_blocking(move || catalog.for_game(&game))
            .await
            .map_err(|error| CatalogError::Diagnostic(error.to_string()))?
            .map_err(CatalogError::from_box)
    }
}

fn cache_catalog(path: &Path, fresh: Result<Catalog, Error>) -> Result<Catalog, Error> {
    match fresh {
        Ok(catalog) => {
            // A read-only cache must not hide a valid online result.
            if let Err(error) = atomic_write(path, catalog.source.as_bytes()) {
                diagnostics::report(format_args!("Auto splitter catalog cache: {error}"));
            }

            Ok(catalog)
        }
        Err(error) => {
            diagnostics::report(format_args!(
                "Auto splitter catalog refresh failed; trying cached list: {error}"
            ));
            fs::read_to_string(path)
                .ok()
                .and_then(|source| Catalog::parse(source).ok())
                .ok_or(error)
        }
    }
}

pub fn is_web_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

pub fn data_directory() -> Result<PathBuf, CatalogError> {
    directories::ProjectDirs::from("org", "LiveSplit", "LiveSplit One")
        .map(|dirs| dirs.data_local_dir().join("auto-splitters"))
        .ok_or(CatalogError::NoDataDirectory)
}

/// A cheap preliminary check keeps ordinary local files independent of the
/// network. Being in this directory is not sufficient to enable updates: the
/// stored path must also match the current catalog entry's canonical path.
pub fn is_in_managed_directory(path: &Path) -> bool {
    data_directory()
        .ok()
        .is_some_and(|directory| path.parent() == Some(directory.join("managed").as_path()))
}

pub fn is_managed_installation(path: &Path, entry: &CatalogEntry) -> bool {
    data_directory()
        .ok()
        .is_some_and(|directory| path == managed_path(&directory, &entry.canonical_game))
}

pub fn managed_path(directory: &Path, canonical_game: &str) -> PathBuf {
    // Use the entry's first game, never the selected alias or download URL.
    // Percent-encoding (including '%' itself) preserves distinct names without
    // allowing separators/traversal. A prefix avoids Windows device names.
    let mut name = String::from("game-");

    for c in canonical_game.to_lowercase().chars() {
        if c.is_control() || "\\/:*?\"<>|%. ".contains(c) {
            for byte in c.to_string().as_bytes() {
                use std::fmt::Write as _;
                write!(name, "%{byte:02X}").unwrap();
            }
        } else {
            name.push(c);
        }
    }

    name.push_str(".wasm");
    directory.join("managed").join(name)
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let directory = path.parent().ok_or(CatalogError::NoDataDirectory)?;
    fs::create_dir_all(directory)?;
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    temporary.write_all(bytes)?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}

/// Candidate runtimes cannot issue timer commands before the UI adopts them.
/// Cancelling a job discards this value; non-interruptible compilation can then
/// finish harmlessly on the blocking worker.
pub struct PreparedAutoSplitter {
    runtime: Arc<Runtime<MainWindowCommandSink>>,
    activation: MainWindowCommandBlocker,
    pub warning: Option<CatalogError>,
}
impl PreparedAutoSplitter {
    fn with_settings(self, settings: &livesplit_core::StoredAutoSplitterSettings) -> Self {
        // The selected run/settings snapshot is captured when the job starts.
        // A module update can change its cache path, so Core's path-based restore
        // alone is insufficient. Publish the explicit map before command
        // admission is enabled; no candidate can drive the timer while loading.
        self.runtime
            .set_settings_map(settings.settings_map().clone());
        self
    }

    pub fn activate(self) -> Arc<Runtime<MainWindowCommandSink>> {
        self.activation.set_blocked(false);
        self.runtime
    }
}

pub async fn download_and_prepare(
    entry: CatalogEntry,
    sink: MainWindowCommandSink,
    settings: livesplit_core::StoredAutoSplitterSettings,
    preparation: PreparationGate,
) -> Result<PreparedAutoSplitter, CatalogError> {
    let download = time::timeout(Duration::from_secs(120), async {
        Downloader::new()?.download_file(&entry.url).await
    })
    .await;

    let bytes = match download {
        Ok(result) => result.map_err(|error| CatalogError::Diagnostic(error.to_string())),
        Err(error) => Err(CatalogError::Diagnostic(error.to_string())),
    };

    preparation
        .run(move || {
            let path = managed_path(&data_directory()?, &entry.canonical_game);
            update_and_prepare(&path, bytes, sink).map(|prepared| prepared.with_settings(&settings))
        })
        .await
        .map_err(CatalogError::from_box)?
}

fn update_and_prepare(
    path: &Path,
    download: Result<Vec<u8>, CatalogError>,
    sink: MainWindowCommandSink,
) -> Result<PreparedAutoSplitter, CatalogError> {
    let previous = fs::read(path).ok();
    let update = (|| -> Result<PreparedAutoSplitter, Error> {
        let bytes = download?;

        if !bytes.starts_with(b"\0asm\x01\0\0\0") {
            return Err(CatalogError::InvalidDownload.into());
        }

        atomic_write(path, &bytes)?;

        match prepare(path.to_owned(), sink.clone()) {
            Ok(prepared) => Ok(prepared),
            Err(error) => {
                // Do not replace the last working module with a corrupt or
                // incompatible release. The compilation permit serializes all
                // installs, including jobs whose UI receiver was cancelled.
                if let Some(previous) = &previous {
                    atomic_write(path, previous)?;
                } else {
                    fs::remove_file(path)?;
                }

                Err(error)
            }
        }
    })();

    match update {
        Ok(prepared) => Ok(prepared),
        Err(error) => {
            let error = CatalogError::from_box(error);

            if previous.is_some() {
                diagnostics::report(format_args!(
                    "Auto splitter update failed; using installed module: {error}"
                ));
                let mut prepared =
                    prepare(path.to_owned(), sink).map_err(CatalogError::from_box)?;
                prepared.warning = Some(error);
                Ok(prepared)
            } else {
                Err(error)
            }
        }
    }
}

/// Startup restores the run's selection. No path means disabled; the cache
/// path must match the current entry's canonical managed path before updating.
/// A failed catalog refresh must not prevent an installed module from loading.
pub async fn prepare_configured(
    game: String,
    settings: livesplit_core::StoredAutoSplitterSettings,
    sink: MainWindowCommandSink,
    catalog: CatalogService,
    preparation: PreparationGate,
) -> Result<Option<PreparedAutoSplitter>, CatalogError> {
    let Some(path) = settings
        .script_path()
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
    else {
        return Ok(None);
    };

    if is_in_managed_directory(&path) {
        let result = match catalog.lookup(game).await {
            Ok(Some(entry)) if is_managed_installation(&path, &entry) => {
                download_and_prepare(entry, sink.clone(), settings.clone(), preparation.clone())
                    .await
            }
            // A different module in the cache is still an explicit local
            // selection. Never replace it with the module for another game.
            Ok(_) => {
                return prepare_local(path, sink, settings, preparation)
                    .await
                    .map(Some);
            }
            Err(error) => Err(error),
        };

        return match result {
            Ok(prepared) => Ok(Some(prepared)),
            Err(error) => {
                diagnostics::report(format_args!(
                    "Auto splitter discovery/update failed; trying stored module: {error}"
                ));
                let mut prepared = prepare_local(path, sink, settings, preparation).await?;
                prepared.warning = Some(error);
                Ok(Some(prepared))
            }
        };
    }

    prepare_local(path, sink, settings, preparation)
        .await
        .map(Some)
}

pub async fn prepare_local(
    path: PathBuf,
    sink: MainWindowCommandSink,
    settings: livesplit_core::StoredAutoSplitterSettings,
    preparation: PreparationGate,
) -> Result<PreparedAutoSplitter, CatalogError> {
    preparation
        .run(move || prepare(path, sink).map(|prepared| prepared.with_settings(&settings)))
        .await
        .map_err(CatalogError::from_box)?
        .map_err(CatalogError::from_box)
}

fn prepare(path: PathBuf, sink: MainWindowCommandSink) -> Result<PreparedAutoSplitter, Error> {
    let (sink, activation) = sink.deferred();
    let runtime = Arc::new(Runtime::new());
    runtime.load_from_path(sink, path)?;
    Ok(PreparedAutoSplitter {
        runtime,
        activation,
        warning: None,
    })
}

#[cfg(test)]
mod tests {
    //! Catalog/cache/install fixtures use private storage and runtimes. Error
    //! round trips need no service or UI; the network smoke remains opt-in.

    #[test]
    fn boxed_service_errors_preserve_kinds_and_verbatim_diagnostics() {
        for (error, expected) in [
            (CatalogError::InvalidDownload, "InvalidDownload"),
            (CatalogError::NoDataDirectory, "NoDataDirectory"),
            (CatalogError::InvalidCatalog, "InvalidCatalog"),
            (CatalogError::Unavailable, "Unavailable"),
            (
                CatalogError::Diagnostic("  module: 診断\n".to_owned()),
                "  module: 診断\n",
            ),
        ] {
            let kind = mem::discriminant(&error);
            let boxed: Error = Box::new(error);
            let recovered = CatalogError::from_box(boxed);
            assert_eq!(mem::discriminant(&recovered), kind);
            assert_eq!(recovered.to_string(), expected);
        }

        let cause = io::Error::other("external diagnostic: {details}\r\n");
        let error = CatalogError::from_box(Box::new(cause));

        match error {
            CatalogError::Diagnostic(message) => {
                assert_eq!(message, "external diagnostic: {details}\r\n");
            }
            _ => panic!("external errors retain their diagnostic content"),
        }
    }

    use crate::{auto_splitter_catalog::*, timer_command_sink::PendingMainWindowCommandQueue};
    use livesplit_core::{
        Run, Segment, StoredAutoSplitterSettings, Timer, TimerPhase, auto_splitting,
    };
    use std::{collections::BTreeSet, fs, io, mem, thread, time::Instant};
    use tokio::runtime::Builder;

    const CATALOG: &str = r#"<AutoSplitters>
        <AutoSplitter>
            <Games><Game>Z &amp; Z</Game><Game>Alias</Game></Games>
            <URLs><URL>https://example.com/old.asl</URL></URLs>
            <Description>ASL description</Description><ScriptType>Script</ScriptType>
            <Website>https://example.com/old</Website>
            <AutoSplittingRuntime><URL>https://example.com/new.wasm</URL>
                <Description>Runtime description</Description>
                <Website>https://example.com/runtime</Website></AutoSplittingRuntime>
        </AutoSplitter>
        <AutoSplitter><Games><Game>ASL only</Game></Games>
            <URLs><URL>https://example.com/script.asl</URL></URLs>
            <Description>Unsupported</Description><ScriptType>Script</ScriptType>
        </AutoSplitter>
        <AutoSplitter><Games><Game>Native runtime</Game></Games>
            <URLs><URL>https://example.com/standalone.wasm</URL></URLs>
            <Description>Standalone</Description><ScriptType>AutoSplittingRuntime</ScriptType>
            <Website>file:///untrusted.exe</Website>
        </AutoSplitter>
    </AutoSplitters>"#;

    // (module (import "env" "timer_start" (func))
    //   (memory (export "memory") 1) (func (export "update") call 0))
    // Real Wasm exercises compilation and command admission without network or
    // process attachment, using only a private timer and temporary directory.
    const WASM: &[u8] = b"\0asm\x01\0\0\0\x01\x04\x01\x60\0\0\x02\x13\x01\x03env\x0btimer_start\0\0\x03\x02\x01\0\x05\x03\x01\0\x01\x07\x13\x02\x06memory\x02\0\x06update\0\x01\x0a\x06\x01\x04\0\x10\0\x0b";

    fn sink() -> (MainWindowCommandSink, livesplit_core::SharedTimer) {
        let mut run = Run::new();
        run.push_segment(Segment::new("Test"));
        let timer = Timer::new(run).unwrap().into_shared();
        (
            MainWindowCommandSink::new(
                timer.clone(),
                PendingMainWindowCommandQueue::default(),
                MainWindowCommandBlocker::default(),
            ),
            timer,
        )
    }

    #[test]
    fn game_lookup_is_case_insensitive_and_uses_cores_runtime_override() {
        let catalog = Catalog::parse(CATALOG.into()).unwrap();

        for name in ["z & z", "ALIAS"] {
            let entry = catalog.for_game(name).unwrap().unwrap();
            assert_eq!(entry.url, "https://example.com/new.wasm");
            assert_eq!(entry.description, "Runtime description");

            assert_eq!(
                entry.website.as_deref(),
                Some("https://example.com/runtime")
            );
        }

        assert!(catalog.for_game("ASL only").unwrap().is_none());
        assert!(catalog.for_game("Unknown").unwrap().is_none());

        assert!(
            catalog
                .for_game("native runtime")
                .unwrap()
                .unwrap()
                .website
                .is_none()
        );
    }

    #[test]
    fn failed_catalog_refresh_keeps_a_valid_offline_list() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("catalog.xml");
        cache_catalog(&path, Catalog::parse(CATALOG.into())).unwrap();

        for xml in [
            "",
            "<html/>",
            "<AutoSplitters>",
            "<AutoSplitters><AutoSplitter/></AutoSplitters>",
        ] {
            let invalid = Catalog::parse(xml.into());
            assert!(invalid.is_err(), "{xml}");
            let cached = cache_catalog(&path, invalid).unwrap();
            assert!(cached.for_game("alias").unwrap().is_some());
            assert_eq!(fs::read_to_string(&path).unwrap(), CATALOG);
        }
    }

    #[test]
    fn aliases_and_changed_download_urls_share_the_first_games_installation() {
        let directory = Path::new("modules");
        let catalog = Catalog::parse(CATALOG.into()).unwrap();
        let original = catalog.for_game("Z & Z").unwrap().unwrap();
        let alias = catalog.for_game("ALIAS").unwrap().unwrap();
        assert_eq!(alias.canonical_game, "Z & Z");
        let path = managed_path(directory, &original.canonical_game);
        assert_eq!(path, managed_path(directory, &alias.canonical_game));
        let next = Catalog::parse(CATALOG.replace(
            "https://example.com/new.wasm",
            "https://another.example/release.wasm",
        ))
        .unwrap();
        let updated = next.for_game("alias").unwrap().unwrap();
        assert_ne!(updated.url, original.url);
        assert_eq!(path, managed_path(directory, &updated.canonical_game));
        assert_eq!(path.parent(), Some(directory.join("managed").as_path()));
        let games = ["../game", "..\\game", "A:B", "AB", "A%3AB", "CON", "Con."];
        let paths: BTreeSet<_> = games
            .iter()
            .map(|game| managed_path(directory, game))
            .collect();
        assert_eq!(paths.len(), games.len());

        for encoded in paths {
            assert_eq!(encoded.parent(), path.parent());
        }
    }

    #[test]
    fn only_the_exact_canonical_path_is_managed() {
        let catalog = Catalog::parse(CATALOG.into()).unwrap();
        let entry = catalog.for_game("Alias").unwrap().unwrap();
        let directory = data_directory().unwrap();
        let managed = managed_path(&directory, &entry.canonical_game);
        assert!(is_managed_installation(&managed, &entry));
        let other = managed_path(&directory, "Different Game");
        assert!(is_in_managed_directory(&other));
        assert!(!is_managed_installation(&other, &entry));
        let local = Path::new("local").join(managed.file_name().unwrap());
        assert!(!is_managed_installation(&local, &entry));
        assert!(!is_in_managed_directory(&local));
    }

    #[test]
    fn updates_replace_the_stable_path_preserve_settings_and_recover_from_failures() {
        let directory = tempfile::tempdir().unwrap();
        let path = managed_path(directory.path(), "Test");
        let (sink, timer) = sink();
        let mut stored = StoredAutoSplitterSettings::new();
        stored.set_script_path(Some(path.to_string_lossy().into_owned()));
        let mut settings = auto_splitting::settings::Map::new();

        settings.insert(
            "custom".into(),
            auto_splitting::settings::Value::Bool(false),
        );

        stored.set_settings_map(settings);
        timer
            .write()
            .unwrap()
            .set_stored_auto_splitter_settings(&stored);
        drop(update_and_prepare(&path, Ok(WASM.to_vec()), sink.clone()).unwrap());
        // Append a valid custom section to model a new release at the same URL.
        let mut updated = WASM.to_vec();
        updated.extend_from_slice(b"\0\x02\x01x");
        let prepared = update_and_prepare(&path, Ok(updated.clone()), sink.clone()).unwrap();
        assert!(prepared.warning.is_none());
        assert_eq!(prepared.runtime.loaded_path(), Some(path.clone()));

        assert_eq!(
            prepared
                .runtime
                .settings_map()
                .unwrap()
                .get("custom")
                .unwrap()
                .to_bool(),
            Some(false)
        );

        drop(prepared);
        assert_eq!(fs::read(&path).unwrap(), updated);

        for failure in [
            Err(CatalogError::Diagnostic("offline".into())),
            Ok(b"<html>error</html>".to_vec()),
            // Valid header, invalid module: this must exercise rollback after
            // replacement, rather than just the pre-download format check.
            Ok(b"\0asm\x01\0\0\0invalid".to_vec()),
        ] {
            let cached = update_and_prepare(&path, failure, sink.clone()).unwrap();
            assert!(cached.warning.is_some());
            assert_eq!(cached.runtime.loaded_path(), Some(path.clone()));
            assert_eq!(fs::read(&path).unwrap(), updated);
        }

        let absent = managed_path(directory.path(), "No previous installation");
        assert!(update_and_prepare(&absent, Ok(b"\0asm\x01\0\0\0invalid".to_vec()), sink).is_err());
        assert!(!absent.exists());
    }

    #[test]
    fn preparing_a_local_module_keeps_it_inactive_until_adoption_and_never_rewrites_it() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("local.wasm");
        fs::write(&path, WASM).unwrap();
        let (sink, timer) = sink();
        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        let prepared = runtime
            .block_on(prepare_local(
                path.clone(),
                sink,
                StoredAutoSplitterSettings::new(),
                PreparationGate::new(),
            ))
            .unwrap();
        assert_eq!(prepared.runtime.loaded_path(), Some(path.clone()));
        thread::sleep(Duration::from_millis(50));

        assert_eq!(
            timer.read().unwrap().current_phase(),
            TimerPhase::NotRunning
        );

        let active = prepared.activate();
        let deadline = Instant::now() + Duration::from_secs(5);

        while timer.read().unwrap().current_phase() == TimerPhase::NotRunning {
            assert!(
                Instant::now() < deadline,
                "adopted module did not start the timer"
            );

            thread::sleep(Duration::from_millis(5));
        }

        active.unload().unwrap();
        assert_eq!(fs::read(path).unwrap(), WASM);
    }

    #[test]
    fn configured_activation_uses_only_the_run_path_and_supplied_settings() {
        let (sink, timer) = sink();
        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        let catalog = CatalogService::default();
        let mut settings = StoredAutoSplitterSettings::new();

        settings.settings_map_mut().insert(
            "custom".into(),
            auto_splitting::settings::Value::Bool(false),
        );

        let disabled = runtime
            .block_on(prepare_configured(
                "Test".into(),
                settings.clone(),
                sink.clone(),
                catalog.clone(),
                PreparationGate::new(),
            ))
            .unwrap();
        assert!(disabled.is_none());

        assert!(
            catalog.0.get().is_none(),
            "disabled module must not wait on the network"
        );

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("local.wasm");
        fs::write(&path, WASM).unwrap();
        settings.set_script_path(Some(path.to_string_lossy().into_owned()));
        let mut different = settings.clone();
        different
            .settings_map_mut()
            .insert("custom".into(), auto_splitting::settings::Value::Bool(true));
        timer
            .write()
            .unwrap()
            .set_stored_auto_splitter_settings(&different);
        let prepared = runtime
            .block_on(prepare_configured(
                "Test".into(),
                settings,
                sink,
                catalog.clone(),
                PreparationGate::new(),
            ))
            .unwrap()
            .unwrap();

        assert_eq!(
            prepared
                .runtime
                .settings_map()
                .unwrap()
                .get("custom")
                .unwrap()
                .to_bool(),
            Some(false)
        );

        assert_eq!(prepared.runtime.loaded_path(), Some(path.clone()));

        assert!(
            catalog.0.get().is_none(),
            "local override must not consult the catalog"
        );

        assert_eq!(fs::read(path).unwrap(), WASM);
    }

    #[test]
    #[ignore = "Downloads the community catalog and one module; requires network access"]
    fn community_catalog_download_smoke() {
        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            // Do not write the user's catalog or managed modules in this test.
            let downloader = Downloader::new().unwrap();
            let source = downloader.download_list(DEFAULT_LIST_URL).await.unwrap();
            let catalog = Catalog::parse(source).unwrap();
            let entry = catalog.for_game("4d golf").unwrap().unwrap();
            let bytes = downloader.download_file(&entry.url).await.unwrap();
            assert!(bytes.starts_with(b"\0asm\x01\0\0\0"));
            eprintln!("Discovered 4D Golf and downloaded {} bytes", bytes.len());
        });
    }
}
