//! Windowless timer presentation and external-command invalidation regressions.
//!
//! These fixtures use CPU canvases and injected wake callbacks, never native
//! windows or hotkey hooks. Timer commands retain their real production sinks;
//! the runtime's independent caret and presentation clocks remain GUI concerns.

use crate::{
    app::{LiveSplitOne, tests::support::bootstrap},
    integrations::auto_splitter_catalog::PreparationGate,
    timer::commands::MainWindowCommandSink,
    ui::windows::MAIN_WINDOW_KEY,
};
use livesplit_core::{
    Lang, Layout, Run, Segment, Timer,
    component::{carousel, group, title},
    event::CommandSink,
    hotkey::Error,
};
use livesplit_gui::{
    Application, FontContext, FrameRequest, PopupCommandQueue, WakeHandle, WindowPresentation,
    dpi::LogicalSize,
    graphics::{surfaces, text::FontMgr},
    theme::{CaretWidth, Motion},
    widgets::RenderState,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[track_caller]
fn application() -> (LiveSplitOne, MainWindowCommandSink) {
    let mut initial = bootstrap(Lang::English, None);
    let mut run = Run::new();
    run.push_segment(Segment::new("first"));
    run.push_segment(Segment::new("last"));
    initial.timer = Timer::new(run).unwrap();

    let mut app = LiveSplitOne::new(
        initial,
        PreparationGate::new(),
        PopupCommandQueue::new().producer(),
        |_, _| Err(Error::AlreadyRegistered),
    );

    let warning = app.windows.dialog_keys().next().unwrap();
    app.close_window(warning);
    let sink = app.windows.main().unwrap().auto_splitter_command_sink();
    (app, sink)
}

#[track_caller]
fn paint(app: &mut LiveSplitOne) -> FrameRequest {
    let fonts = FontContext::new(FontMgr::new());
    let mut surface = surfaces::raster_n32_premul((300, 500)).unwrap();
    app.content_mut(MAIN_WINDOW_KEY)
        .unwrap()
        .render(
            surface.canvas(),
            &fonts,
            300.0,
            500.0,
            RenderState::default(),
        )
        .unwrap();
    app.content(MAIN_WINDOW_KEY).unwrap().frame_request()
}

#[test]
fn only_sizes_the_timer_did_not_cause_modify_the_layout() {
    const SCALE: f64 = 2.0;
    // The window system rounds a requested size to whole physical pixels, so
    // its report may differ by half a logical pixel at `SCALE`. Within that
    // distance, synchronizing reports a changed size while a user resize does
    // not, which tells the two paths apart.
    let rounded = |size: LogicalSize<f64>| LogicalSize::new(size.width + 0.5, size.height - 0.5);
    let (mut app, _) = application();
    let main = app.windows.main_mut().unwrap();

    // A DPI handoff before the first placement leaves that placement passive.
    assert!(main.scale_factor_changed(LogicalSize::new(311.0, 523.0), SCALE));
    assert!(main.resized(LogicalSize::new(321.0, 527.0), SCALE));
    assert!(!app.shared_layout.is_modified());

    // The renderer's size recommendation.
    let main = app.windows.main_mut().unwrap();
    let requested = LogicalSize::new(300.0, 500.0);
    main.set_programmatic_window_size(requested);
    assert!(main.resized(rounded(requested), SCALE));
    assert!(!main.resized(rounded(requested), SCALE));
    assert!(!app.shared_layout.is_modified());

    let main = app.windows.main_mut().unwrap();
    main.resized(LogicalSize::new(340.0, 500.0), SCALE);
    assert!(app.shared_layout.is_modified());

    // A newly installed layout requests its own size.
    let main = app.windows.main_mut().unwrap();
    main.new_layout();
    let requested = app.shared_layout.window_size();
    let main = app.windows.main_mut().unwrap();
    assert!(main.resized(rounded(requested), SCALE));
    assert!(!main.resized(rounded(requested), SCALE));
}

#[test]
fn stopped_timer_sleeps_and_external_commands_restart_and_stop_animation() {
    let (mut app, sink) = application();
    assert_eq!(paint(&mut app), FrameRequest::default());
    app.take_global_redraw_request();
    let notifications = Arc::new(AtomicUsize::new(0));
    let observed = notifications.clone();
    app.on_wake_ready(WakeHandle::from_callback(move || {
        observed.fetch_add(1, Ordering::Relaxed);
    }));
    assert_eq!(notifications.load(Ordering::Relaxed), 0);

    drop(sink.start());
    assert_eq!(notifications.load(Ordering::Relaxed), 1);
    assert!(app.take_global_redraw_request());
    assert!(!app.take_global_redraw_request());
    assert!(paint(&mut app).animation);

    drop(sink.pause());
    assert!(app.take_global_redraw_request());
    assert_eq!(paint(&mut app), FrameRequest::default());

    // A paused layout still needs a new frame when external metadata changes,
    // without inheriting continuous frames from the successful command.
    drop(sink.set_custom_variable("fixture".into(), "updated".into()));
    assert!(app.take_global_redraw_request());
    assert_eq!(paint(&mut app), FrameRequest::default());
    assert!(!app.take_global_redraw_request());

    drop(sink.resume());
    assert!(app.take_global_redraw_request());
    assert!(paint(&mut app).animation);
    drop(sink.split());
    drop(sink.split());
    assert!(app.take_global_redraw_request());
    assert_eq!(paint(&mut app), FrameRequest::default());

    // Undoing the finish is another external transition out of an idle scene.
    drop(sink.undo_split());
    assert!(app.take_global_redraw_request());
    assert!(paint(&mut app).animation);

    drop(sink.reset(Some(false)));
    assert!(app.take_global_redraw_request());
    assert_eq!(paint(&mut app), FrameRequest::default());
}

#[test]
fn accessibility_preferences_keep_running_timer_updates_and_stopped_idle_behavior() {
    let (mut app, sink) = application();
    app.on_motion_changed(Motion::Reduced);
    app.on_caret_width_changed(CaretWidth::new(8).unwrap());
    assert_eq!(paint(&mut app), FrameRequest::default());
    drop(sink.start());
    assert!(paint(&mut app).animation);
    drop(sink.pause());
    assert_eq!(paint(&mut app), FrameRequest::default());
}

#[test]
fn a_running_timer_does_not_animate_a_static_layout() {
    let (mut app, sink) = application();
    let mut layout = Layout::new();
    layout.push(title::Component::new());
    app.shared_layout
        .replace(layout, app.shared_layout.window_size());
    assert_eq!(paint(&mut app), FrameRequest::default());
    assert!(!app.requires_background_activity());
    app.take_global_redraw_request();

    drop(sink.start());
    assert!(app.take_global_redraw_request());
    assert_eq!(paint(&mut app), FrameRequest::default());
    assert!(app.requires_background_activity());
    assert!(!app.take_global_redraw_request());

    drop(sink.pause());
    assert!(!app.requires_background_activity());
    drop(sink.resume());
    assert!(app.requires_background_activity());
    drop(sink.split());
    drop(sink.split());
    assert!(!app.requires_background_activity());
}

#[test]
fn layout_editor_selection_does_not_keep_a_stopped_timer_animating() {
    let (mut app, sink) = application();
    assert_eq!(paint(&mut app), FrameRequest::default());
    app.shared_layout.open_editor();

    // Editor selection adds an outline to core's top drawing layer. Its
    // stacking order does not make it time-dependent: selection and settings
    // changes request one repaint instead (see the test after this one).
    for selected in [0, 1] {
        app.shared_layout
            .try_with_editor_mut(|editor| editor.select(selected))
            .unwrap();
        assert_eq!(paint(&mut app), FrameRequest::default());
    }

    drop(sink.start());
    assert!(paint(&mut app).animation);
    drop(sink.pause());
    assert_eq!(paint(&mut app), FrameRequest::default());
    drop(sink.resume());
    assert!(paint(&mut app).animation);
    drop(sink.reset(Some(false)));
    assert!(app.take_global_redraw_request());
    assert_eq!(paint(&mut app), FrameRequest::default());

    app.shared_layout.close_editor_and_discard();
    assert_eq!(paint(&mut app), FrameRequest::default());
}

#[test]
fn layout_editor_changes_repaint_a_stopped_timer_once() {
    // A stopped timer repaints only on request. Edits reach the shared layout
    // from the editor window or its popups (a color picker held open while
    // dragging), and each must repaint the timer, without leaving a request
    // behind that keeps repainting it.
    let (mut app, _) = application();
    app.take_global_redraw_request();
    app.shared_layout.open_editor();
    assert!(app.take_global_redraw_request());
    assert!(!app.take_global_redraw_request());

    app.shared_layout
        .try_with_editor_mut(|editor| editor.select(1))
        .unwrap();
    app.shared_layout.mark_editor_selection_changed();
    assert!(app.take_global_redraw_request());

    app.shared_layout
        .try_with_editor_mut(|editor| editor.duplicate_component())
        .unwrap();
    app.shared_layout.mark_editor_modified();
    assert!(app.take_global_redraw_request());
    assert!(!app.take_global_redraw_request());
}

#[test]
fn stopped_nested_carousels_keep_rotating_without_animating_single_children() {
    let (mut app, _) = application();

    for children in [1, 2] {
        let mut carousel = carousel::Component::new();
        carousel
            .components
            .extend((0..children).map(|_| title::Component::new().into()));
        let mut group = group::Component::new();
        group.components.push(carousel.into());
        let mut layout = Layout::new();
        layout.push(group);
        app.shared_layout
            .replace(layout, app.shared_layout.window_size());

        // Static carousel children produce no frequent scene entities. Timed
        // rotation must independently survive nesting and a stopped timer.
        assert_eq!(paint(&mut app).animation, children > 1);
    }
}
