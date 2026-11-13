//! Status marks in the suggestion slot: a busy spinner and a retry button.
//!
//! Raster fixtures with a caller chrome whose status the test switches; no
//! window, native editor or popup is involved.

use crate::{
    AccessibilityBuilder, FontContext, PopupCommandQueue,
    graphics::{Point, Rect, surfaces, text::FontMgr},
    input::{CursorIcon, ElementState, Key, KeyEvent, KeyLocation, NamedKey, PhysicalKey},
    text_input::{
        TextInput as TextInputModel, TextInputSpinButtons, TextInputStatus, TextInputStyle,
    },
    theme::{Appearance, FONT_SIZE_TEXT_BOX},
    widgets::{
        Event, RenderState, Update, Widget,
        text_input::{
            TextInput, TextInputActionLabels, TextInputChrome, TextInputHandle,
            trailing_button::TrailingButtonKind,
        },
    },
};
use accesskit::{Action, ActionRequest, Live, NodeId, Role, TreeId};
use std::cell::Cell;

// Logical pixels: a field wide enough for its text and its slot.
const WIDTH: f32 = 320.0;
const HEIGHT: f32 = 40.0;
const BUSY: &str = "fixture.loading";
const FAILED: &str = "fixture.failed";
const RETRY: &str = "fixture.retry";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Work {
    Idle,
    Busy,
    Failed,
}

/// What kind of field the chrome makes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Plain,
    Multiline,
    /// With spin buttons, as numeric fields have.
    Numeric,
    Secret,
}

struct Chrome {
    work: Work,
    retries: usize,
    spin: bool,
    /// How often the field asked for spin buttons.
    spin_queries: Cell<usize>,
}

impl TextInputChrome for Chrome {
    fn label(&self) -> &str {
        ""
    }

    fn placeholder(&self) -> &str {
        ""
    }

    fn style(&self, _: &TextInputModel) -> TextInputStyle {
        Appearance::Dark.text_input_style(FONT_SIZE_TEXT_BOX)
    }

    fn spin_buttons(&self, _: &TextInputModel) -> Option<TextInputSpinButtons> {
        self.spin_queries.set(self.spin_queries.get() + 1);
        self.spin.then_some(TextInputSpinButtons {
            increment_enabled: true,
            decrement_enabled: true,
        })
    }

    fn status(&self, _: &TextInputModel) -> Option<TextInputStatus<'_>> {
        match self.work {
            Work::Idle => None,
            Work::Busy => Some(TextInputStatus::Busy { description: BUSY }),
            Work::Failed => Some(TextInputStatus::Failed {
                description: FAILED,
                retry: RETRY,
            }),
        }
    }

    fn retry_status(&mut self, _: &mut TextInputModel) -> bool {
        self.retries += 1;
        false
    }
}

#[track_caller]
fn field(work: Work) -> (TextInput<Chrome>, TextInputHandle<Chrome>) {
    shaped_field(work, Shape::Plain)
}

#[track_caller]
fn shaped_field(work: Work, shape: Shape) -> (TextInput<Chrome>, TextInputHandle<Chrome>) {
    let chrome = Chrome {
        work,
        retries: 0,
        spin: shape == Shape::Numeric,
        spin_queries: Cell::new(0),
    };
    let model = TextInputHandle::new(chrome, "fixture".into(), shape == Shape::Multiline);

    if shape == Shape::Secret {
        model.with_field_mut(|field| field.input.set_secret(true));
    }

    let widget = TextInput::new(model.clone(), &PopupCommandQueue::new().producer())
        .with_action_tooltips(
            TextInputActionLabels {
                increment: "fixture.increment",
                decrement: "fixture.decrement",
                suggestions: "fixture.suggestions",
            },
            Appearance::Dark.tooltip_style(),
        );
    (widget, model)
}

#[track_caller]
fn render(widget: &mut TextInput<Chrome>, pointer: Point) {
    let mut surface = surfaces::raster_n32_premul((WIDTH as i32, HEIGHT as i32))
        .expect("the small field surface allocates");
    Widget::<()>::render(
        widget,
        surface.canvas(),
        &FontContext::new(FontMgr::new()),
        WIDTH,
        HEIGHT,
        RenderState {
            selection_active: true,
            caret_visible: false,
            pointer_position: Some(pointer),
        },
    )
    .expect("the field renders on CPU");
}

#[track_caller]
fn accessibility(widget: &TextInput<Chrome>) -> accesskit::TreeUpdate {
    let mut builder = AccessibilityBuilder::new("fixture", Rect::from_wh(WIDTH, HEIGHT));
    let mut nodes = Vec::new();
    Widget::<()>::append_accessibility(widget, &mut builder, &mut Vec::new(), &mut nodes);
    builder.finish(nodes).into_parts().0
}

fn announces_progress(widget: &TextInput<Chrome>) -> bool {
    accessibility(widget)
        .nodes
        .iter()
        .any(|(_, node)| node.role() == Role::ProgressIndicator)
}

fn animates(widget: &TextInput<Chrome>) -> bool {
    Widget::<()>::frame_request(widget).animation
}

#[track_caller]
fn help(widget: &TextInput<Chrome>) -> &str {
    widget
        .inline_actions
        .as_ref()
        .expect("the fixture configures inline help")
        .help_text()
}

fn set_work(model: &TextInputHandle<Chrome>, work: Work) {
    model.with_field_mut(|field| field.data.work = work);
}

#[test]
fn busy_work_spins_in_the_suggestion_slot_while_it_lasts() {
    let (mut widget, model) = field(Work::Busy);
    render(&mut widget, Point::new(0.0, 0.0));

    let layout = &widget.layouts[0];
    let slot = layout.status_rect().expect("busy work takes the slot");
    assert_eq!(layout.suggestion_button_rect(), None);
    assert!(layout.text_bounds().right <= slot.left);
    assert!(widget.trailing_button.is_none(), "busy work has no button");

    // The spinner animates, and it is announced as progress.
    assert!(Widget::<()>::frame_request(&widget).animation);
    let tree = accessibility(&widget);
    assert!(tree.nodes.iter().any(|(_, node)| {
        node.role() == Role::ProgressIndicator
            && node.label() == Some(BUSY)
            && node.live() == Some(Live::Polite)
    }));

    // Over the spinner is neither text nor a control, and its help says
    // what is being done.
    render(&mut widget, slot.center());
    assert_eq!(Widget::<()>::cursor_icon(&widget), CursorIcon::Default);
    let _: Update<()> = Widget::handle_event(
        &mut widget,
        Event::PointerPosition {
            position: slot.center(),
        },
    );
    assert_eq!(help(&widget), BUSY);

    // Finished work stops the animation and frees the slot.
    set_work(&model, Work::Idle);
    render(&mut widget, Point::new(0.0, 0.0));
    assert!(!Widget::<()>::frame_request(&widget).animation);
    assert_eq!(widget.layouts[0].status_rect(), None);
}

#[test]
fn failed_work_retries_from_a_button_after_the_text() {
    let (mut widget, model) = field(Work::Failed);
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(WIDTH, HEIGHT);
    Widget::<()>::layout(&mut widget, &fonts, bounds).expect("the field lays out");
    render(&mut widget, Point::new(0.0, 0.0));

    let slot = widget.layouts[0]
        .status_rect()
        .expect("failed work takes the slot");
    let button = widget
        .trailing_button
        .as_ref()
        .expect("failed work retries");
    assert!(matches!(button.kind, TrailingButtonKind::Retry));
    assert_eq!(button.rect, slot);
    assert!(!Widget::<()>::frame_request(&widget).animation);

    // Its help explains the failure.
    let _: Update<()> = Widget::handle_event(
        &mut widget,
        Event::PointerPosition {
            position: slot.center(),
        },
    );
    assert_eq!(help(&widget), FAILED);
    assert_eq!(Widget::<()>::cursor_icon(&widget), CursorIcon::Pointer);

    // The failure is announced, and the sign is a named button with the
    // failure as its description.
    let tree = accessibility(&widget);
    assert!(tree.nodes.iter().any(|(_, node)| {
        node.role() == Role::Status
            && node.label() == Some(FAILED)
            && node.live() == Some(Live::Polite)
    }));
    assert!(tree.nodes.iter().any(|(_, node)| {
        node.role() == Role::Button
            && node.label() == Some(RETRY)
            && node.description() == Some(FAILED)
    }));

    // It is the Tab stop after the text, and Enter retries.
    assert!(Widget::<()>::focus_first(&mut widget));
    assert!(Widget::<()>::advance_focus_within(&mut widget, false));
    assert!(widget.trailing_button.as_ref().unwrap().button.has_focus());
    assert!(Widget::<()>::editing(&widget).is_none());

    let enter = KeyEvent {
        physical_key: PhysicalKey::Unidentified,
        logical_key: Key::Named(NamedKey::Enter),
        text: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
        key_without_modifiers: Key::Named(NamedKey::Enter),
        text_with_all_modifiers: None,
    };
    Widget::<()>::handle_event(&mut widget, Event::KeyboardInput(&enter));
    model.with_field_mut(|field| assert_eq!(field.data.retries, 1));

    // Assistive technology clicks it too.
    let click = ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: NodeId(0),
        data: None,
    };
    Widget::<()>::handle_accessibility_action(&mut widget, &[0], &click);
    model.with_field_mut(|field| assert_eq!(field.data.retries, 2));

    // Restarted work removes the button it had focus on; focus returns to
    // the text instead of leaving the window without a focused control.
    set_work(&model, Work::Busy);
    Widget::<()>::layout(&mut widget, &fonts, bounds).expect("the field lays out");
    assert!(widget.trailing_button.is_none());
    assert!(Widget::<()>::has_focus(&widget));
    assert!(Widget::<()>::editing(&widget).is_some());
}

#[test]
fn only_plain_single_line_fields_show_their_status() {
    let origin = Point::new(0.0, 0.0);

    // Multiline fields have no slot: nothing is drawn, announced or turned.
    let (mut widget, _) = shaped_field(Work::Busy, Shape::Multiline);
    render(&mut widget, origin);
    assert_eq!(widget.layouts[0].status_rect(), None);
    assert!(!announces_progress(&widget));
    assert!(!animates(&widget));

    // The spin buttons would sit under a spinner and still take its clicks.
    let (mut widget, _) = shaped_field(Work::Busy, Shape::Numeric);
    render(&mut widget, origin);
    assert_eq!(widget.layouts[0].status_rect(), None);
    assert!(!announces_progress(&widget));
    assert!(!animates(&widget));

    // A secret field's trailing edge belongs to its visibility button, so
    // failed work neither draws over it nor replaces it with a retry button.
    let (mut widget, _) = shaped_field(Work::Failed, Shape::Secret);
    let fonts = FontContext::new(FontMgr::new());
    Widget::<()>::layout(&mut widget, &fonts, Rect::from_wh(WIDTH, HEIGHT))
        .expect("the field lays out");
    render(&mut widget, origin);
    assert_eq!(widget.layouts[0].status_rect(), None);
    assert!(
        !widget
            .trailing_button
            .as_ref()
            .is_some_and(|button| matches!(button.kind, TrailingButtonKind::Retry))
    );
}

#[test]
fn spinners_out_of_view_or_finished_unseen_stop_animating() {
    let (mut widget, model) = field(Work::Busy);
    render(&mut widget, Point::new(0.0, 0.0));
    assert!(animates(&widget));

    // Scrolled out of view, where containers stop painting it.
    let visible = Rect::from_wh(WIDTH, HEIGHT);
    let elsewhere = Rect::new(0.0, 10.0 * HEIGHT, WIDTH, 11.0 * HEIGHT);
    Widget::<()>::set_viewport(&mut widget, elsewhere);
    assert!(!animates(&widget));

    // Back in view, it turns again.
    Widget::<()>::set_viewport(&mut widget, visible);
    assert!(animates(&widget));

    // Work that ends while the field is out of view and unpainted stops it
    // as well.
    Widget::<()>::set_viewport(&mut widget, elsewhere);
    set_work(&model, Work::Idle);
    Widget::<()>::set_viewport(&mut widget, visible);
    assert!(!animates(&widget));
}

#[test]
fn a_field_moved_without_painting_keeps_no_pointer_targets_where_it_was() {
    let (mut widget, _) = field(Work::Idle);
    let fonts = FontContext::new(FontMgr::new());
    let text = Point::new(10.0, HEIGHT / 2.0);
    let point_at = |widget: &mut TextInput<Chrome>| {
        let _: Update<()> = Widget::handle_event(widget, Event::PointerPosition { position: text });
        Widget::<()>::cursor_icon(widget)
    };

    render(&mut widget, text);
    assert_eq!(point_at(&mut widget), CursorIcon::Text);

    // Scrolled far away: laid out at its new place, but not painted, as
    // containers skip fields out of view.
    let moved = Rect::new(0.0, 10.0 * HEIGHT, WIDTH, 11.0 * HEIGHT);
    Widget::<()>::layout(&mut widget, &fonts, moved).expect("the field lays out");
    assert_eq!(point_at(&mut widget), CursorIcon::Default);
}

#[test]
fn work_failing_while_busy_changes_one_announced_live_region() {
    let (mut widget, model) = field(Work::Busy);
    render(&mut widget, Point::new(0.0, 0.0));
    let live = |widget: &TextInput<Chrome>| {
        accessibility(widget)
            .nodes
            .into_iter()
            .find(|(_, node)| node.live() == Some(Live::Polite))
            .map(|(id, node)| (id, node.role(), node.label().map(str::to_owned)))
    };

    let (busy_id, role, label) = live(&widget).expect("busy work is announced");
    assert_eq!(role, Role::ProgressIndicator);
    assert_eq!(label.as_deref(), Some(BUSY));

    // The same node changes, so assistive technology announces the failure
    // as an update rather than a node it was never told about.
    set_work(&model, Work::Failed);
    render(&mut widget, Point::new(0.0, 0.0));
    let (failed_id, role, label) = live(&widget).expect("failed work is announced");
    assert_eq!(failed_id, busy_id);
    assert_eq!(role, Role::Status);
    assert_eq!(label.as_deref(), Some(FAILED));
}

// Keyboard editing here is the portable engine's; macOS edits in the native
// text view instead.
#[cfg(not(native_text))]
#[test]
fn a_focused_field_moved_without_painting_still_takes_home_and_end() {
    let (mut widget, model) = field(Work::Idle);
    let fonts = FontContext::new(FontMgr::new());
    render(&mut widget, Point::new(0.0, 0.0));
    assert!(Widget::<()>::focus_first(&mut widget));

    // Scrolled out of view: laid out at its new place, but not painted.
    let moved = Rect::new(0.0, 10.0 * HEIGHT, WIDTH, 11.0 * HEIGHT);
    Widget::<()>::layout(&mut widget, &fonts, moved).expect("the field lays out");

    let press = |widget: &mut TextInput<Chrome>, key| {
        let event = KeyEvent {
            physical_key: PhysicalKey::Unidentified,
            logical_key: Key::Named(key),
            text: None,
            location: KeyLocation::Standard,
            state: ElementState::Pressed,
            repeat: false,
            key_without_modifiers: Key::Named(key),
            text_with_all_modifiers: None,
        };
        let _: Update<()> = Widget::handle_event(widget, Event::KeyboardInput(&event));
    };
    let caret = || model.with_field_mut(|field| field.input.selection_range());

    press(&mut widget, NamedKey::End);
    let end = "fixture".len();
    assert_eq!(caret(), end..end);
    press(&mut widget, NamedKey::Home);
    assert_eq!(caret(), 0..0);
}

#[test]
fn laying_out_without_a_status_does_not_ask_for_spin_buttons() {
    // Numeric chromes parse the text for their spin buttons, and layout runs
    // on every frame, also for rows scrolled out of view.
    let (mut widget, model) = shaped_field(Work::Idle, Shape::Numeric);
    let fonts = FontContext::new(FontMgr::new());
    Widget::<()>::layout(&mut widget, &fonts, Rect::from_wh(WIDTH, HEIGHT))
        .expect("the field lays out");

    model.with_field_mut(|field| assert_eq!(field.data.spin_queries.get(), 0));
}
