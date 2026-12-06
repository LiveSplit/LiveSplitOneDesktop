//! Native input routing through a hidden owner. Only popup requests are
//! inspected. Link messages and clipboard writes terminate inside the fixture.

use crate::{
    ClickSettings, FontContext, PopupCommandQueue, PopupResult, PopupValue, RichClipboard, Window,
    appearance::theme::{Appearance, LiveAppearance},
    graphics::{Point, Rect, text::FontMgr},
    host::window::anchor::PopupAnchor,
    interaction::{
        clipboard::RichText,
        events::{ElementState, MouseButton},
    },
    popup::PopupCommand,
    run_with_hidden_window,
    text::markdown::Document,
    widgets::{
        ButtonData, Event, Link, LinkMenuLabels, Markdown, MarkdownImageHandle, MarkdownLabels,
        Widget,
    },
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

const LABELS: LinkMenuLabels = LinkMenuLabels {
    open: "open",
    copy_address: "address",
};

#[derive(Clone)]
struct Profile;

impl ButtonData for Profile {
    fn label(&self) -> &str {
        "profile"
    }
}

struct Sink(Rc<RefCell<String>>);

impl RichText for Sink {
    fn write(&mut self, plain: &str, _html: Option<&str>) -> bool {
        plain.clone_into(&mut self.0.borrow_mut());
        true
    }
}

#[track_caller]
fn right_click<T>(widget: &mut impl Widget<T>, window: &Window, point: Point) {
    for state in [ElementState::Pressed, ElementState::Released] {
        let update = widget.handle_event(Event::MouseInput {
            state,
            button: MouseButton::Right,
            position: Some(point),
            window,
            click_settings: ClickSettings::SINGLE,
        });
        assert!(
            update.message.is_none(),
            "invoking the menu must not open the link"
        );
    }
}

#[track_caller]
fn choose(
    queue: &PopupCommandQueue,
    fonts: &FontContext,
    point: Point,
    item: usize,
) -> PopupResult {
    let Ok([PopupCommand::Open { popup }]) = <[_; 1]>::try_from(queue.drain()) else {
        panic!("expected exactly one context menu");
    };
    let popup = popup.into_popup(fonts, &LiveAppearance::new(Appearance::Dark).reader(), true);
    assert_eq!(
        popup.spec(Default::default(), None).anchor,
        PopupAnchor::Point(point)
    );
    PopupResult::new(popup.source_id().clone(), PopupValue::Menu(item))
}

#[test]
#[ignore = "uses a hidden Windows owner for context-menu requests"]
fn link_context_menu_routes_actual_fragments_focus_and_captured_addresses() {
    run_with_hidden_window(|window| {
        let queue = PopupCommandQueue::new();
        let fonts = FontContext::new(FontMgr::new());
        let copied = Rc::new(RefCell::new(String::new()));
        let clipboard = RichClipboard::with_writer(Sink(copied.clone()));
        let mut widget = Markdown::with_overlays(
            Arc::new(Document::parse(concat!(
                "prefix [a link long enough to wrap around](https://example.org/first) ",
                "gap [second](https://example.org/other)",
            ))),
            MarkdownImageHandle::default(),
            Appearance::Dark.markdown_style(),
            &queue.producer(),
            MarkdownLabels {
                document: "doc",
                link: LABELS,
                copy: "copy",
                select_all: "all",
            },
            clipboard.clone(),
            |url, _| url.to_owned(),
        );
        let bounds = Rect::from_xywh(10.0, 20.0, 150.0, 200.0);
        widget.layout(&fonts, bounds).unwrap();
        let (first, gap, second) = {
            let layout = widget.selection.layouts[0].borrow();
            let links = &layout.shape.as_ref().unwrap().links;
            assert!(links[0].len() > 1, "fixture must wrap the first link");
            let top = links[0][0].with_offset(layout.origin);
            let other = links[1][0].with_offset(layout.origin).center();
            let gap = Point::new(layout.origin.x + 1.0, top.center_y());
            (links[0][1].with_offset(layout.origin).center(), gap, other)
        };
        right_click(&mut widget, window, first);
        let open = choose(&queue, &fonts, first, 0);
        assert_eq!(
            widget
                .handle_event(Event::PopupResult(&open))
                .message
                .as_deref(),
            Some("https://example.org/first")
        );

        assert!(widget.focus_first());
        let focus = widget.focused_rect().unwrap().center();
        widget.handle_event(Event::PointerPosition { position: second });
        widget.handle_event(Event::ContextMenu { window });
        let copy = choose(&queue, &fonts, focus, 1);
        widget.handle_event(Event::WindowFocused(false));
        assert!(
            widget
                .handle_event(Event::PopupResult(&copy))
                .message
                .is_none()
        );
        assert_eq!(&*copied.borrow(), "https://example.org/first");

        widget.handle_event(Event::WindowFocused(true));
        widget.selection.select_all();
        right_click(&mut widget, window, gap);
        let selection = choose(&queue, &fonts, gap, 0);
        assert!(
            widget
                .handle_event(Event::PopupResult(&selection))
                .message
                .is_none()
        );
        assert!(copied.borrow().starts_with("prefix a link"));

        right_click(&mut widget, window, second);
        let copy = choose(&queue, &fonts, second, 1);
        widget.handle_event(Event::PopupResult(&copy));
        assert_eq!(&*copied.borrow(), "https://example.org/other");
        assert!(!widget.selection.view.selection.get().is_empty());

        let mut profile = Link::with_style(Profile, Appearance::Dark.link_style())
            .with_destination(
                "https://example.org/profile",
                LABELS,
                &queue.producer(),
                clipboard,
            );
        profile.layout(&fonts, bounds).unwrap();
        profile.focus_first();
        let point = profile.focused_rect().unwrap().center();
        let empty = Point::new(bounds.right - 1.0, point.y);
        right_click(&mut profile, window, empty);
        assert!(
            queue.drain().is_empty(),
            "empty row space cannot open a link menu"
        );
        for (position, activates) in [(point, true), (empty, false)] {
            for state in [ElementState::Pressed, ElementState::Released] {
                let update = profile.handle_event(Event::MouseInput {
                    state,
                    button: MouseButton::Left,
                    position: Some(position),
                    window,
                    click_settings: ClickSettings::SINGLE,
                });
                assert_eq!(
                    update.message.is_some(),
                    activates && state == ElementState::Released
                );
            }
        }
        right_click(&mut profile, window, point);
        let copy = choose(&queue, &fonts, point, 1);
        assert!(
            profile
                .handle_event(Event::PopupResult(&copy))
                .message
                .is_none()
        );
        assert_eq!(&*copied.borrow(), "https://example.org/profile");
        assert!(profile.focus_first());
        profile.handle_event(Event::ContextMenu { window });
        let open = choose(&queue, &fonts, point, 0);
        assert!(
            profile
                .handle_event(Event::PopupResult(&open))
                .message
                .is_some()
        );
    })
    .unwrap();
}
