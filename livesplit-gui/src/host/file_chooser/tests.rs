//! Chooser descriptions, answer delivery and the modal state, without
//! showing a native chooser.

use crate::{
    BackgroundExecutor, WakeHandle, WindowLevel,
    host::file_chooser::{
        ChooserFailure, FailureReason, FileChoice, FileChooser, Filter, ModalGuard, ModalState,
        Mode, PendingFile,
    },
    runtime::background::BackgroundRuntime,
};
use std::{cell::Cell, cell::RefCell, path::Path, rc::Rc, sync::mpsc, time::Duration};

/// How long a test waits for a background task that is already complete.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(5);

#[track_caller]
fn guard(
    state: &ModalState,
    level: &Rc<Cell<WindowLevel>>,
) -> (ModalGuard, Rc<RefCell<Vec<WindowLevel>>>) {
    let applied = Rc::new(RefCell::new(Vec::new()));
    let record = applied.clone();
    let guard = ModalGuard::open(
        state.clone(),
        level.clone(),
        Box::new(move |level| record.borrow_mut().push(level)),
    );
    (guard, applied)
}

#[test]
fn filters_keep_their_order_and_extensions() {
    let chooser = FileChooser::save("Save Splits", "Format:")
        .filter("LiveSplit Splits", &["lss"])
        .filter("All Files", &["*"]);

    assert_eq!(chooser.mode, Mode::Save);
    assert_eq!(chooser.title, "Save Splits");
    assert_eq!(chooser.format_label.as_deref(), Some("Format:"));
    assert_eq!(
        chooser.filters,
        [
            Filter {
                name: "LiveSplit Splits".to_owned(),
                extensions: vec!["lss".to_owned()],
            },
            Filter {
                name: "All Files".to_owned(),
                extensions: vec!["*".to_owned()],
            },
        ]
    );
}

#[test]
fn an_initial_file_contributes_its_directory_and_name() {
    let chooser = FileChooser::open("Open").initial_path(Some(Path::new("missing/run.lss")));
    assert_eq!(chooser.directory.as_deref(), Some(Path::new("missing")));
    assert_eq!(chooser.file_name.as_deref(), Some("run.lss"));

    let bare = FileChooser::open("Open").initial_path(Some(Path::new("run.lss")));
    assert_eq!(bare.directory, None);
    assert_eq!(bare.file_name.as_deref(), Some("run.lss"));
}

#[test]
fn an_initial_directory_is_opened_itself_and_empty_paths_change_nothing() {
    // Any existing directory works; nothing is written to it.
    let directory = std::env::temp_dir();
    let chooser = FileChooser::open("Open").initial_path(Some(&directory));
    assert_eq!(chooser.directory.as_ref(), Some(&directory));
    assert_eq!(chooser.file_name, None);

    assert_eq!(
        FileChooser::open("Open").initial_path(Some(Path::new(""))),
        FileChooser::open("Open")
    );
    assert_eq!(
        FileChooser::open("Open").initial_path(None),
        FileChooser::open("Open")
    );
}

#[test]
fn a_native_modal_lowers_an_always_on_top_window_until_it_closes() {
    let state = ModalState::default();
    let level = Rc::new(Cell::new(WindowLevel::AlwaysOnTop));
    let (modal, applied) = guard(&state, &level);

    assert!(state.is_open());
    assert_eq!(*applied.borrow(), [WindowLevel::Normal]);

    drop(modal);
    assert!(!state.is_open());
    assert_eq!(
        *applied.borrow(),
        [WindowLevel::Normal, WindowLevel::AlwaysOnTop]
    );
}

#[test]
fn a_native_modal_leaves_a_normal_window_alone() {
    let state = ModalState::default();
    let level = Rc::new(Cell::new(WindowLevel::Normal));
    let (modal, applied) = guard(&state, &level);
    drop(modal);

    assert!(applied.borrow().is_empty());
    assert!(!state.is_open());
}

#[test]
fn a_native_modal_restores_the_level_recorded_while_it_was_open() {
    let state = ModalState::default();
    let level = Rc::new(Cell::new(WindowLevel::Normal));
    let (modal, applied) = guard(&state, &level);

    // The runner records a definition change without applying it.
    level.set(WindowLevel::AlwaysOnTop);
    drop(modal);
    assert_eq!(*applied.borrow(), [WindowLevel::AlwaysOnTop]);

    let (modal, applied) = guard(&state, &level);
    level.set(WindowLevel::Normal);
    drop(modal);
    // Lowered when it opened, and normal is what the window should be.
    assert_eq!(*applied.borrow(), [WindowLevel::Normal]);
}

#[test]
fn the_answer_is_taken_once_and_dropping_the_handle_ends_the_modal() {
    let runtime = BackgroundRuntime::new().unwrap();
    let (wake, wakes) = mpsc::channel();
    let executor: BackgroundExecutor = runtime.executor(WakeHandle::from_callback(move || {
        // The receiver outlives every wake the test waits for.
        let _ = wake.send(());
    }));
    let state = ModalState::default();
    let level = Rc::new(Cell::new(WindowLevel::Normal));
    let (modal, _) = guard(&state, &level);
    let pending = PendingFile::new(
        executor.spawn(async { FileChoice::Selected("run.lss".into()) }),
        modal,
    );

    wakes.recv_timeout(ANSWER_TIMEOUT).unwrap();
    assert!(state.is_open());
    assert_eq!(
        pending.into_answer().ok(),
        Some(FileChoice::Selected("run.lss".into()))
    );
    // The modal ended with the handle, before the answer can start another.
    assert!(!state.is_open());
}

#[test]
fn a_chooser_without_an_answer_stays_pending_and_modal() {
    let (executor, _runtime) = BackgroundExecutor::idle_for_tests().unwrap();
    let state = ModalState::default();
    let level = Rc::new(Cell::new(WindowLevel::Normal));
    let (modal, _) = guard(&state, &level);
    let pending = PendingFile::new(executor.spawn(std::future::pending()), modal);

    let Err(pending) = pending.into_answer() else {
        panic!("a chooser whose task never ran has no answer");
    };
    assert!(state.is_open());

    drop(pending);
    assert!(!state.is_open());
}

#[test]
fn a_backend_that_panicked_reports_a_failure() {
    let runtime = BackgroundRuntime::new().unwrap();
    let (wake, wakes) = mpsc::channel();
    let executor = runtime.executor(WakeHandle::from_callback(move || {
        // The receiver outlives every wake the test waits for.
        let _ = wake.send(());
    }));
    let state = ModalState::default();
    let level = Rc::new(Cell::new(WindowLevel::Normal));
    let (modal, _) = guard(&state, &level);
    let pending = PendingFile::new(executor.spawn(async { panic!("fixture.chooser") }), modal);

    wakes.recv_timeout(ANSWER_TIMEOUT).unwrap();
    assert!(matches!(
        pending.into_answer(),
        Ok(FileChoice::Failed(ChooserFailure {
            reason: FailureReason::Interrupted,
            ..
        }))
    ));
}
