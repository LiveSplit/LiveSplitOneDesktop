//! Community discovery and managed installation, independent of widgets.
//! Callers supply shared preparation admission; blocking jobs retain it through
//! replacement, compilation and rollback even if the UI discards their results.
//! Catalog lookup/downloads stay outside that admission, and callers own adoption.
//! Failures retain domain kinds; UI consumers localize them when presenting results.

use livesplit_gui::diagnostics;
mod preparation;
#[cfg(test)]
pub mod test_support;
use crate::{
    storage::{cache, project_dirs},
    timer::{auto_splitter::prepared::PreparedAutoSplitter, commands::MainWindowCommandSink},
};
use livesplit_core::auto_splitting::list::{DEFAULT_LIST_URL, Downloader, List};
pub use preparation::PreparationGate;
use quick_xml::{Reader, events::Event};
use std::{
    collections::BTreeMap,
    error,
    fmt::{self, Display, Formatter},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{sync::OnceCell, task, time};

const CATALOG_FILENAME: &str = "auto-splitters.xml.gz";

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
    /// Wrap a failure from an external facility (XML, I/O, HTTP, the runtime
    /// or the task executor). Its text is the facility's own diagnostic and is
    /// kept verbatim; only the built-in kinds are application-owned text that
    /// the UI localizes. Converting where each failure occurs, rather than
    /// boxing every error and recovering the kind by downcasting later, keeps
    /// the kinds visible in the signatures.
    fn diagnostic(error: impl Display) -> Self {
        Self::Diagnostic(error.to_string())
    }
}

impl Display for CatalogError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        // Workers can log failures while preferences change or no UI exists,
        // so report built-in kinds by their identifiers here; application text
        // is resolved only at the presentation boundary.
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
    pub website: Option<Arc<str>>,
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
    fn parse(source: String) -> Result<Self, CatalogError> {
        List::new(&source)
            .get_for_game("")
            .map_err(|_| CatalogError::InvalidCatalog)?;
        let mut reader = Reader::from_str(&source);
        let mut names = BTreeMap::new();
        let mut games = Vec::new();

        loop {
            match reader.read_event().map_err(CatalogError::diagnostic)? {
                Event::Start(tag) if tag.name().as_ref() == "Game" => {
                    let text = reader
                        .read_text(tag.name())
                        .map_err(CatalogError::diagnostic)?;
                    let name = quick_xml::escape::unescape(&text)
                        .map_err(CatalogError::diagnostic)?
                        .into_owned();
                    games.push(name);
                }
                Event::End(tag) if tag.name().as_ref() == "AutoSplitter" => {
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

    fn for_game(&self, game: &str) -> Result<Option<CatalogEntry>, CatalogError> {
        let Some(name) = self.names.get(&game.to_lowercase()) else {
            return Ok(None);
        };

        let Some(splitter) = List::new(&self.source)
            .get_for_game(name)
            .map_err(CatalogError::diagnostic)?
        else {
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
                .filter(|url| is_web_url(url))
                .map(Arc::from),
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
                task::spawn_blocking(move || {
                    let fresh = match downloaded {
                        Ok(Ok(source)) => Catalog::parse(source),
                        Ok(Err(error)) => Err(CatalogError::diagnostic(error)),
                        Err(error) => Err(CatalogError::diagnostic(error)),
                    };

                    cache_catalog(cache::path(CATALOG_FILENAME).as_deref(), fresh).map(Arc::new)
                })
                .await
                .map_err(CatalogError::diagnostic)?
            })
            .await?
            .clone();
        task::spawn_blocking(move || catalog.for_game(&game))
            .await
            .map_err(CatalogError::diagnostic)?
    }
}

fn cache_catalog(
    path: Option<&Path>,
    fresh: Result<Catalog, CatalogError>,
) -> Result<Catalog, CatalogError> {
    let Some(path) = path else { return fresh };
    match fresh {
        Ok(catalog) => {
            // A read-only cache must not hide a valid online result.
            if let Err(error) =
                cache::write(path, |writer| writer.write_all(catalog.source.as_bytes()))
            {
                diagnostics::report(format_args!("Auto splitter catalog cache: {error}"));
            }

            Ok(catalog)
        }
        Err(error) => {
            diagnostics::report(format_args!(
                "Auto splitter catalog refresh failed; trying cached list: {error}"
            ));
            read_cached_catalog(path).map_err(|cache_error| {
                diagnostics::report(format_args!(
                    "Reading auto splitter catalog cache: {cache_error}"
                ));
                error
            })
        }
    }
}

fn read_cached_catalog(path: &Path) -> Result<Catalog, CatalogError> {
    let bytes = cache::read(path).map_err(CatalogError::diagnostic)?;
    Catalog::parse(String::from_utf8(bytes).map_err(CatalogError::diagnostic)?)
}

pub fn is_web_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

pub fn data_directory() -> Result<PathBuf, CatalogError> {
    project_dirs()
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

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), CatalogError> {
    let directory = path.parent().ok_or(CatalogError::NoDataDirectory)?;

    (|| -> io::Result<()> {
        fs::create_dir_all(directory)?;
        let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
        temporary.write_all(bytes)?;
        temporary.as_file().sync_all()?;
        temporary.persist(path).map_err(|error| error.error)?;
        Ok(())
    })()
    .map_err(CatalogError::diagnostic)
}

/// A usable candidate with any warning about falling back to an installed module.
pub struct Installation {
    pub module: PreparedAutoSplitter,
    pub warning: Option<CatalogError>,
}

impl From<PreparedAutoSplitter> for Installation {
    fn from(module: PreparedAutoSplitter) -> Self {
        Self {
            module,
            warning: None,
        }
    }
}

pub async fn download_and_prepare(
    entry: CatalogEntry,
    sink: MainWindowCommandSink,
    settings: livesplit_core::StoredAutoSplitterSettings,
    preparation: PreparationGate,
) -> Result<Installation, CatalogError> {
    let download = time::timeout(Duration::from_secs(120), async {
        Downloader::new()?.download_file(&entry.url).await
    })
    .await;

    let bytes = match download {
        Ok(result) => result.map_err(CatalogError::diagnostic),
        Err(error) => Err(CatalogError::diagnostic(error)),
    };

    preparation
        .run(move || {
            let path = managed_path(&data_directory()?, &entry.canonical_game);
            update_and_prepare(&path, bytes, sink)
                .inspect(|prepared| prepared.module.restore_settings(&settings))
        })
        .await
        .map_err(CatalogError::diagnostic)?
}

fn update_and_prepare(
    path: &Path,
    download: Result<Vec<u8>, CatalogError>,
    sink: MainWindowCommandSink,
) -> Result<Installation, CatalogError> {
    replace_and_prepare(path, fs::read(path), download, sink)
}

/// Install `download` at `path`, given the result of reading the module that
/// is installed there. Taking the read result as a parameter lets tests inject
/// read failures that are hard to provoke portably on a real file system.
fn replace_and_prepare(
    path: &Path,
    previous: io::Result<Vec<u8>>,
    download: Result<Vec<u8>, CatalogError>,
    sink: MainWindowCommandSink,
) -> Result<Installation, CatalogError> {
    // Only a missing file means there is nothing to roll back to. Any other
    // read failure (permissions, sharing violations, I/O errors) leaves a
    // module in place that could not be saved.
    let previous = match previous {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    };

    let update = (|| -> Result<PreparedAutoSplitter, CatalogError> {
        let bytes = download?;

        if !bytes.starts_with(b"\0asm\x01\0\0\0") {
            return Err(CatalogError::InvalidDownload);
        }

        // Replacing a module that could not be saved would make a failed
        // update delete or overwrite the last working module with no way back,
        // so stop before writing. This is checked only now, once a candidate is
        // about to be written: a failed download or an invalid file writes
        // nothing either way, and its own error is the more useful one.
        let previous = previous.as_ref().map_err(CatalogError::diagnostic)?;
        atomic_write(path, &bytes)?;

        match PreparedAutoSplitter::load(path.to_owned(), sink.clone()) {
            Ok(prepared) => Ok(prepared),
            Err(error) => {
                // Do not replace the last working module with a corrupt or
                // incompatible release. The compilation permit serializes all
                // installs, including jobs whose UI receiver was cancelled.
                if let Some(previous) = previous {
                    atomic_write(path, previous)?;
                } else {
                    fs::remove_file(path).map_err(CatalogError::diagnostic)?;
                }

                Err(CatalogError::diagnostic(error))
            }
        }
    })();

    match update {
        Ok(module) => Ok(module.into()),
        Err(error) => {
            if matches!(previous, Ok(Some(_))) {
                diagnostics::report(format_args!(
                    "Auto splitter update failed; using installed module: {error}"
                ));
                let module = PreparedAutoSplitter::load(path.to_owned(), sink)
                    .map_err(CatalogError::diagnostic)?;
                Ok(Installation {
                    module,
                    warning: Some(error),
                })
            } else {
                Err(error)
            }
        }
    }
}

/// Startup restores the run's selection. No path means disabled. Updates require
/// the stored path to match the current entry's canonical installation path.
/// A failed catalog refresh must not prevent an installed module from loading.
pub async fn prepare_configured(
    game: String,
    settings: livesplit_core::StoredAutoSplitterSettings,
    sink: MainWindowCommandSink,
    catalog: CatalogService,
    preparation: PreparationGate,
) -> Result<Option<Installation>, CatalogError> {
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
            // A different installed module is still an explicit local
            // selection. Never replace it with the module for another game.
            Ok(_) => {
                return prepare_local(path, sink, settings, preparation)
                    .await
                    .map(|module| Some(module.into()));
            }
            Err(error) => Err(error),
        };

        return match result {
            Ok(prepared) => Ok(Some(prepared)),
            Err(error) => {
                diagnostics::report(format_args!(
                    "Auto splitter discovery/update failed; trying stored module: {error}"
                ));
                let module = prepare_local(path, sink, settings, preparation).await?;
                Ok(Some(Installation {
                    module,
                    warning: Some(error),
                }))
            }
        };
    }

    prepare_local(path, sink, settings, preparation)
        .await
        .map(|module| Some(module.into()))
}

pub async fn prepare_local(
    path: PathBuf,
    sink: MainWindowCommandSink,
    settings: livesplit_core::StoredAutoSplitterSettings,
    preparation: PreparationGate,
) -> Result<PreparedAutoSplitter, CatalogError> {
    preparation
        .run(move || {
            PreparedAutoSplitter::load(path, sink)
                .inspect(|module| module.restore_settings(&settings))
        })
        .await
        .map_err(CatalogError::diagnostic)?
        .map_err(CatalogError::diagnostic)
}

#[cfg(test)]
mod tests {
    //! Catalog/cache/install fixtures use private storage and runtimes. Error
    //! kinds are checked where real parsing and installation produce them; the
    //! network smoke remains opt-in.

    use crate::integrations::auto_splitter_catalog::{
        test_support::{START_TIMER_WASM, sink},
        *,
    };
    use livesplit_core::{StoredAutoSplitterSettings, TimerPhase, auto_splitting};
    use std::{assert_matches, collections::BTreeSet, fs, io, thread, time::Instant};
    use tokio::runtime::Builder;

    #[test]
    fn diagnostics_name_built_in_kinds_and_keep_external_text_verbatim() {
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
            assert_eq!(error.to_string(), expected);
        }
    }

    #[test]
    fn parsing_and_installation_report_their_domain_kinds() {
        assert_matches!(
            Catalog::parse("<html/>".into()).err(),
            Some(CatalogError::InvalidCatalog)
        );

        let directory = tempfile::tempdir().unwrap();
        let path = managed_path(directory.path(), "Test");
        let (sink, _) = sink();

        assert_matches!(
            update_and_prepare(&path, Ok(b"<html>error</html>".to_vec()), sink.clone()).err(),
            Some(CatalogError::InvalidDownload)
        );

        // A failed download reaches the caller unchanged, including text that
        // looks like formatting syntax or carries trailing whitespace.
        let offline = "offline: {details}\r\n";

        assert_matches!(
            update_and_prepare(&path, Err(CatalogError::Diagnostic(offline.into())), sink.clone())
                .err(),
            Some(CatalogError::Diagnostic(message)) if message == offline
        );

        // The runtime's own rejection of a module is external text, not one of
        // the built-in kinds the UI would translate. Loading the same bytes
        // from an unmanaged path supplies the runtime's text to compare with.
        let invalid_module = b"\0asm\x01\0\0\0invalid".to_vec();
        let unmanaged = directory.path().join("unmanaged.wasm");
        fs::write(&unmanaged, &invalid_module).unwrap();

        let runtime_text = PreparedAutoSplitter::load(unmanaged, sink.clone())
            .err()
            .unwrap()
            .to_string();

        assert_matches!(
            update_and_prepare(&path, Ok(invalid_module), sink).err(),
            Some(CatalogError::Diagnostic(message)) if message == runtime_text
        );

        assert!(!path.exists());
    }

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
        let path = directory.path().join("cache").join(CATALOG_FILENAME);
        cache_catalog(Some(&path), Catalog::parse(CATALOG.into())).unwrap();

        for xml in [
            "",
            "<html/>",
            "<AutoSplitters>",
            "<AutoSplitters><AutoSplitter/></AutoSplitters>",
        ] {
            let invalid = Catalog::parse(xml.into());
            assert!(invalid.is_err(), "{xml}");
            let cached = cache_catalog(Some(&path), invalid).unwrap();
            assert!(cached.for_game("alias").unwrap().is_some());
            assert_eq!(cache::read(&path).unwrap(), CATALOG.as_bytes());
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
        drop(update_and_prepare(&path, Ok(START_TIMER_WASM.to_vec()), sink.clone()).unwrap());
        // Append a valid custom section to model a new release at the same URL.
        let mut updated = START_TIMER_WASM.to_vec();
        updated.extend_from_slice(b"\0\x02\x01x");
        let prepared = update_and_prepare(&path, Ok(updated.clone()), sink.clone()).unwrap();
        assert!(prepared.warning.is_none());
        assert_eq!(prepared.module.runtime().loaded_path(), Some(path.clone()));

        assert_eq!(
            prepared
                .module
                .runtime()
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
            assert_eq!(cached.module.runtime().loaded_path(), Some(path.clone()));
            assert_eq!(fs::read(&path).unwrap(), updated);
        }

        let absent = managed_path(directory.path(), "No previous installation");
        assert!(update_and_prepare(&absent, Ok(b"\0asm\x01\0\0\0invalid".to_vec()), sink).is_err());
        assert!(!absent.exists());
    }

    #[test]
    fn an_unreadable_installation_is_never_replaced_or_removed() {
        let directory = tempfile::tempdir().unwrap();
        let path = managed_path(directory.path(), "Test");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, START_TIMER_WASM).unwrap();
        let (sink, _) = sink();
        let mut updated = START_TIMER_WASM.to_vec();
        updated.extend_from_slice(b"\0\x02\x01x");
        let unreadable = || -> io::Result<Vec<u8>> { Err(io::ErrorKind::PermissionDenied.into()) };
        let denied = io::Error::from(io::ErrorKind::PermissionDenied).to_string();

        // An invalid module would otherwise be rolled back by removing the
        // file, and a valid one would replace the module it could not save.
        for download in [b"\0asm\x01\0\0\0invalid".to_vec(), updated] {
            assert_matches!(
                replace_and_prepare(&path, unreadable(), Ok(download), sink.clone()).err(),
                Some(CatalogError::Diagnostic(message)) if message == denied
            );

            assert_eq!(fs::read(&path).unwrap(), START_TIMER_WASM);
        }

        // Without a candidate to write, the download's own failure is reported.
        let offline = CatalogError::Diagnostic("offline".into());

        assert_matches!(
            replace_and_prepare(&path, unreadable(), Err(offline), sink.clone()).err(),
            Some(CatalogError::Diagnostic(message)) if message == "offline"
        );

        assert_matches!(
            replace_and_prepare(&path, unreadable(), Ok(b"<html/>".to_vec()), sink).err(),
            Some(CatalogError::InvalidDownload)
        );

        assert_eq!(fs::read(&path).unwrap(), START_TIMER_WASM);
    }

    #[test]
    fn preparing_a_local_module_keeps_it_inactive_until_adoption_and_never_rewrites_it() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("local.wasm");
        fs::write(&path, START_TIMER_WASM).unwrap();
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
        assert_eq!(prepared.runtime().loaded_path(), Some(path.clone()));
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
        assert_eq!(fs::read(path).unwrap(), START_TIMER_WASM);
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
        fs::write(&path, START_TIMER_WASM).unwrap();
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
                .module
                .runtime()
                .settings_map()
                .unwrap()
                .get("custom")
                .unwrap()
                .to_bool(),
            Some(false)
        );

        assert_eq!(prepared.module.runtime().loaded_path(), Some(path.clone()));

        assert!(
            catalog.0.get().is_none(),
            "local override must not consult the catalog"
        );

        assert_eq!(fs::read(path).unwrap(), START_TIMER_WASM);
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
