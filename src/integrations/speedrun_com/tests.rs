//! Instance-owned, network-free catalogue and editor-metadata regressions.

use super::*;
use livesplit_core::{Run, Segment};

#[track_caller]
pub fn info() -> GameInfo {
    let game = serde_json::from_value(serde_json::json!({
        "id": "game",
        "names": { "international": "Game", "japanese": null },
        "abbreviation": "game",
        "weblink": "https://www.speedrun.com/game",
        "assets": { "cover-medium": null, "icon": null },
        "ruleset": { "emulators-allowed": true },
        "platforms": ["console"], "regions": ["region"],
        "variables": { "data": [
            {
                "id": "global", "name": "Global", "category": null,
                "scope": { "type": "full-game" },
                "values": { "values": { "easy": { "label": "Easy" }, "hard": { "label": "Hard" } }, "default": null },
                "mandatory": true, "is-subcategory": false
            },
            {
                "id": "category-variable", "name": "Category Variable", "category": "any",
                "scope": { "type": "global" },
                "values": { "values": { "first": { "label": "First" } }, "default": null },
                "mandatory": false, "is-subcategory": true
            },
            {
                "id": "level", "name": "Level Variable", "category": null,
                "scope": { "type": "all-levels" },
                "values": { "values": {}, "default": null },
                "mandatory": false, "is-subcategory": false
            }
        ] }
    })).unwrap();
    let categories = serde_json::from_value(serde_json::json!([
        { "id": "any", "name": "Any%", "type": "per-game", "rules": "Category rules" },
        { "id": "all", "name": "100%", "type": "per-game", "rules": null }
    ]))
    .unwrap();
    GameInfo {
        game,
        categories,
        platforms: vec!["Console".into()],
        regions: vec!["Region".into()],
    }
}

#[track_caller]
fn editor() -> RunEditor {
    let mut run = Run::new();
    run.set_game_name("Game");
    run.set_category_name("Any%");
    run.push_segment(Segment::new("Segment"));
    let mut editor = RunEditor::new(run).unwrap();
    editor.add_custom_variable("Authored");
    editor.set_custom_variable("Authored", "exact value");
    editor.set_speedrun_com_variable("Global", "Hard");
    editor.set_speedrun_com_variable("Category Variable", "First");
    editor.set_platform_name("Console");
    editor.set_region_name("Region");
    editor.set_emulator_usage(true);
    editor
}

#[test]
fn changing_category_clears_only_previous_category_variables() {
    let mut editor = editor();
    prepare_metadata_change(&mut editor, "Game", "100%", Some(&info()));
    let metadata = editor.run().metadata();

    assert!(
        metadata
            .speedrun_com_variables
            .get("Category Variable")
            .is_none()
    );

    assert_eq!(
        metadata.speedrun_com_variables.get("Global").unwrap(),
        "Hard"
    );

    assert_eq!(
        metadata.custom_variable("Authored").unwrap().value,
        "exact value"
    );

    assert_eq!(metadata.platform_name(), "Console");
}

#[test]
fn changing_game_clears_site_fields_and_preserves_authored_variables() {
    let mut editor = editor();
    prepare_metadata_change(&mut editor, "Other", "Any%", Some(&info()));
    let metadata = editor.run().metadata();
    assert_eq!(metadata.speedrun_com_variables().count(), 0);

    assert_eq!(
        metadata.custom_variable("Authored").unwrap().value,
        "exact value"
    );

    assert!(metadata.platform_name().is_empty() && metadata.region_name().is_empty());
    assert!(!metadata.uses_emulator());
}

#[test]
fn name_drafts_restore_site_fields_without_restoring_custom_edits() {
    let mut editor = editor();
    let expected = editor.run().metadata().clone();
    let mut drafts = metadata::Drafts::default();
    let info = info();

    for (game, category) in [
        ("Gam", "Any%"),
        ("Game", "Any%"),
        ("Game", "Any"),
        ("Game", "Any%"),
    ] {
        drafts.prepare(&mut editor, game, category, Some(&info));
        editor.set_game_name(game);
        editor.set_category_name(category);
        editor.set_custom_variable("Authored", "updated independently");
    }

    let actual = editor.run().metadata();

    assert_eq!(
        actual.speedrun_com_variables,
        expected.speedrun_com_variables
    );

    assert_eq!(actual.platform_name(), expected.platform_name());
    assert_eq!(actual.region_name(), expected.region_name());
    assert_eq!(actual.uses_emulator(), expected.uses_emulator());

    assert_eq!(
        actual.custom_variable("Authored").unwrap().value,
        "updated independently"
    );

    // Clearing a restored draft is an edit too. Returning again must preserve
    // those empty values, rather than resurrect the earlier populated snapshot.
    prepare_metadata_change(&mut editor, "Other", "Any%", Some(&info));

    for game in ["Other", "Game"] {
        drafts.prepare(&mut editor, game, "Any%", Some(&info));
        editor.set_game_name(game);
    }

    assert_eq!(editor.run().metadata().speedrun_com_variables().count(), 0);
    assert!(editor.run().metadata().platform_name().is_empty());
    assert!(editor.run().metadata().region_name().is_empty());
    assert!(!editor.run().metadata().uses_emulator());
}

#[test]
fn returning_to_a_category_preserves_new_global_metadata_choices() {
    let mut editor = editor();
    let mut drafts = metadata::Drafts::default();
    let info = info();
    drafts.prepare(&mut editor, "Game", "100%", Some(&info));
    editor.set_category_name("100%");
    editor.set_region_name("Updated region");
    editor.set_speedrun_com_variable("Global", "Easy");
    drafts.prepare(&mut editor, "Game", "Any%", Some(&info));
    editor.set_category_name("Any%");

    let metadata = editor.run().metadata();
    assert_eq!(metadata.region_name(), "Updated region");

    assert_eq!(
        metadata.speedrun_com_variables.get("Global").unwrap(),
        "Easy"
    );

    assert_eq!(
        metadata
            .speedrun_com_variables
            .get("Category Variable")
            .unwrap(),
        "First"
    );
}

#[test]
fn cached_data_is_shared_without_requests_and_disabled_search_is_empty() {
    let catalogue = Catalogue::for_tests(
        ["Game", "Other Game", "ゲーム"]
            .into_iter()
            .map(|name| (name.into(), name.into()))
            .collect(),
    );

    let info = Arc::new(info());
    let service = Service::default();
    {
        let mut cache = service.0.borrow_mut();
        cache.catalogue = Some(Arc::new(catalogue));
        cache.games.insert("Game".into(), info.clone());
    }
    let mut integration = Integration::with_service(service.clone());
    assert!(integration.search("Game").titles.is_empty());
    integration.configure(false, "Game");
    assert!(integration.client.is_none() && matches!(integration.catalogue_task, Request::Idle));
    integration.enabled = true;
    assert!(integration.sync_game("Game"));
    assert!(Arc::ptr_eq(integration.current.as_ref().unwrap(), &info));
    assert!(integration.search("").titles.is_empty());
    assert_eq!(
        &integration.search("gme").titles[..2],
        ["Game", "Other Game"]
    );
    assert_eq!(integration.search("ゲーム").titles[0], "ゲーム");
    assert!(!integration.sync_game("Game"));
    integration.configure(false, "Game");
    assert!(integration.info().is_none());
    assert!(integration.search("Game").titles.is_empty());

    assert!(
        integration
            .image("https://example.org/image.png".into())
            .is_none()
    );

    assert!(service.0.borrow().catalogue.is_some());
}

#[test]
fn catalogue_ranking_keeps_exact_and_nearby_titles_with_a_bounded_result() {
    let service = Service::default();
    let titles = [
        "The Legend of Zelda",
        "The Legend of Zelda: Ocarina of Time",
        "The Legend of Zelda: Ocarina of Time 3D",
        "The Legend of Zelda: Majora's Mask",
        "The Legend of Zelda: The Wind Waker",
    ]
    .into_iter()
    .map(str::to_owned)
    .chain((0..100).map(|number| {
        format!("The Legend of Zelda: Unfamiliar Fan Adventure with a Long Subtitle {number}")
    }));
    let catalogue = Catalogue::for_tests(titles.map(|name| (name, String::new())).collect());

    service.0.borrow_mut().catalogue = Some(Arc::new(catalogue));
    let mut integration = Integration::with_service(service);
    integration.enabled = true;
    let prefix = integration.search("The Legend of Zelda").titles;
    assert_eq!(prefix.len(), MAX_GAME_SUGGESTIONS);
    assert_eq!(prefix[0], "The Legend of Zelda");
    let title = integration
        .search("The Legend of Zelda: Ocarina of Time")
        .titles;
    assert_eq!(title[0], "The Legend of Zelda: Ocarina of Time");

    assert!(
        title
            .iter()
            .any(|title| title.contains("Majora") || title.contains("Wind Waker"))
    );

    assert!(integration.client.is_none());

    assert!(
        matches!(integration.catalogue_task, Request::Idle)
            && matches!(integration.game_task, Request::Idle)
    );
}

#[test]
fn replacement_search_keeps_completed_suggestions_until_delivery() {
    const TITLE: &str = "The Legend of Zelda: Ocarina of Time";
    let service = Service::default();
    let catalogue = Catalogue::for_tests(vec![
        (TITLE.into(), "zelda".into()),
        ("Portal 2".into(), "portal".into()),
    ]);
    service.0.borrow_mut().catalogue = Some(Arc::new(catalogue));

    let mut integration = Integration::with_service(service);
    integration.enabled = true;
    integration.sync_game("The");

    let completed = integration.suggestions().to_vec();
    assert_eq!(completed[0], TITLE);

    // Stop before polling each owned future: the UI must retain its candidates
    // throughout repeated edits, even if ranking has not had time to run yet.
    for query in ["The ", "The L", "The Le", "The Leg"] {
        let pending = integration.prepare_search(query).unwrap();
        assert_eq!(integration.suggestions(), completed);
        drop(pending);
    }

    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let replacement = integration.prepare_search("Portal").unwrap();
    assert_eq!(integration.suggestions(), completed);

    let ranked = runtime.block_on(replacement).unwrap();
    assert_eq!(ranked.titles[0], "Portal 2");
    assert_eq!(integration.suggestions(), completed);

    assert!(integration.prepare_search("").is_none());
    assert!(integration.suggestions().is_empty());

    assert!(integration.sync_game(""));
    assert!(integration.sync_game("The"));
    assert!(!integration.suggestions().is_empty());
    integration.configure(false, "The");
    assert!(integration.suggestions().is_empty());
}

pub fn cached_service(info: GameInfo) -> Service {
    let service = Service::default();
    let catalogue = Catalogue::for_tests(vec![(
        info.game.header.names.international.clone(),
        info.game.header.id.clone(),
    )]);

    {
        let mut cache = service.0.borrow_mut();
        cache
            .games
            .insert(info.game.header.id.clone(), Arc::new(info));
        cache.catalogue = Some(Arc::new(catalogue));
    }

    service
}

pub fn failed_integration() -> Integration {
    Integration {
        enabled: true,
        catalogue_task: Request::Failed,
        ..Integration::default()
    }
}

pub fn failed_partial_integration() -> Integration {
    let integration = failed_integration();
    integration.service.0.borrow_mut().catalogue = Some(Arc::new(Catalogue::partial_for_tests(
        vec![("First page game".into(), "first".into())],
    )));
    integration
}

/// Which downloads an integration has started and not finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Downloads {
    /// The game list.
    pub catalogue: bool,
    /// The chosen game's details.
    pub game: bool,
}

/// The downloads `integration` has started and not finished. Its status alone
/// does not tell: it reports the game list as loading whenever the list is
/// absent and has not failed, even when no download was started.
pub fn downloads(integration: &Integration) -> Downloads {
    Downloads {
        catalogue: matches!(integration.catalogue_task, Request::Loading(_)),
        game: matches!(integration.game_task, Request::Loading(_)),
    }
}

/// `integration` with `executor`, so a retry starts its work. With an
/// executor from `BackgroundExecutor::idle_for_tests` the work never runs,
/// and the started download stays loading.
pub fn with_executor(mut integration: Integration, executor: BackgroundExecutor) -> Integration {
    integration.executor = Some(executor);
    integration
}

/// Enabled, with the game list loaded but the chosen game's details failed,
/// so they are not cached either.
#[track_caller]
pub fn failed_game_integration() -> Integration {
    let service = cached_service(info());
    service.0.borrow_mut().games.clear();

    Integration {
        enabled: true,
        service,
        game_task: Request::Failed,
        ..Integration::default()
    }
}

#[test]
fn metadata_status_distinguishes_missing_data_and_latches_catalogue_failures() {
    let mut integration = failed_integration();
    assert_eq!(integration.status(), Status::CatalogueFailed);

    integration.sync_game("another draft");
    integration.configure(true, "another draft");
    assert_eq!(integration.status(), Status::CatalogueFailed);
    assert!(integration.can_retry());

    // A missing executor must not turn Retry into a false success or clear the
    // error. The live application injects its executor before exposing actions.
    assert!(!integration.retry("another draft"));
    assert_eq!(integration.status(), Status::CatalogueFailed);

    integration.configure(false, "another draft");
    assert_eq!(integration.status(), Status::Disabled);
    assert!(!integration.can_retry());

    let mut integration = Integration::with_service(cached_service(info()));
    integration.enabled = true;
    integration.sync_game("");
    assert_eq!(integration.status(), Status::ChooseGame);

    integration.sync_game("custom game");
    assert_eq!(integration.status(), Status::UnknownGame);

    integration.sync_game("Game");
    assert_eq!(integration.status(), Status::Ready);
    assert!(!integration.can_retry());

    integration.current = None;
    integration.game_task = Request::Failed;
    assert_eq!(integration.status(), Status::GameFailed);

    integration.sync_game("custom game");
    assert_eq!(integration.status(), Status::UnknownGame);
}

#[test]
fn finding_the_selected_game_does_not_finish_the_catalogue_spinner() {
    let info = info();
    let page = Catalogue::partial_for_tests(vec![(
        info.game.header.names.international.clone(),
        info.game.header.id.clone(),
    )]);
    let service = cached_service(info);
    let complete = service.0.borrow_mut().catalogue.replace(Arc::new(page));
    let mut integration = Integration::with_service(service);
    let (executor, _runtime) = BackgroundExecutor::idle_for_tests().unwrap();
    integration.enable_background(executor, true, "Game");
    assert!(downloads(&integration).catalogue);
    assert_eq!(integration.status(), Status::Ready);
    assert_eq!(
        integration.catalogue_progress(),
        Some(CatalogueProgress::Loading)
    );

    // Game details and the catalogue have independent lifetimes. A later
    // page can fail and be retried without reloading the selected game.
    integration.catalogue_task = Request::Failed;
    assert_eq!(integration.status(), Status::Ready);
    assert_eq!(
        integration.catalogue_progress(),
        Some(CatalogueProgress::Failed)
    );
    assert!(integration.retry("Game"));
    assert!(downloads(&integration).catalogue);
    assert!(!downloads(&integration).game);

    // A complete list can serve every query even while a refresh is running.
    integration.service.0.borrow_mut().catalogue = complete;
    assert!(downloads(&integration).catalogue);
    assert_eq!(integration.catalogue_progress(), None);
}
