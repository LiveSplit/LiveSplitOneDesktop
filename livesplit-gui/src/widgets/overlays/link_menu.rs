//! Context menus for external destinations and selectable documents. The menu
//! captures the resolved address and the caller's activation message together.
//! The owner handles navigation and document edits after the popup closes.

use crate::{
    PopupResult, PopupSourceId, PopupValue, RichClipboard, Window, diagnostics,
    graphics::{Point, Rect},
    interaction::bindings,
    widgets::{
        ContextMenuTrigger, Event, OverlayProducer, PopupMenuActionMap, PopupMenuEntry,
        PopupMenuHandle,
    },
};
use std::rc::Rc;

/// Localized menu entries shared by standalone links and Markdown.
#[derive(Clone, Copy)]
pub struct LinkMenuLabels {
    pub open: &'static str,
    pub copy_address: &'static str,
}

#[derive(Clone)]
pub(crate) struct Destination<T> {
    pub address: Rc<str>,
    pub activation: T,
}

pub(crate) struct DocumentActions {
    pub copy: (&'static str, bool),
    pub select_all: (&'static str, bool),
}

pub(crate) enum Choice<T> {
    Open(T),
    CopySelection,
    SelectAll,
}

/// Use the exact glyph fragment or standalone control under the pointer.
/// Keyboard invocation belongs to the focused link, even after pointer motion.
pub(crate) fn request<'a>(
    event: &Event<'a>,
    hit: impl FnOnce(Point) -> bool,
    focus: impl FnOnce() -> Option<Rect>,
) -> Option<(&'a Window, ContextMenuTrigger)> {
    match event {
        Event::MouseInput {
            window,
            state,
            button,
            position: Some(p),
            ..
        } if bindings::context_menu_mouse_requested(*state, *button) && hit(*p) => {
            Some((*window, ContextMenuTrigger::Pointer(*p)))
        }
        Event::ContextMenu { window } => {
            focus().map(|r| (*window, ContextMenuTrigger::Focus(r.center())))
        }
        _ => None,
    }
}

enum Item<T> {
    Deliver(Choice<T>),
    CopyAddress(Rc<str>),
}

struct Opening<T> {
    source: PopupSourceId,
    actions: PopupMenuActionMap<Item<T>>,
}

impl<T> Opening<T> {
    fn prepare(
        labels: LinkMenuLabels,
        target: Option<Destination<T>>,
        document: Option<DocumentActions>,
    ) -> (Self, PopupMenuHandle) {
        let mut entries = Vec::new();
        let mut actions = PopupMenuActionMap::new();
        if let Some(target) = target {
            entries.push(PopupMenuEntry::action(
                actions.insert(Item::Deliver(Choice::Open(target.activation))),
                labels.open,
            ));
            entries.push(PopupMenuEntry::action(
                actions.insert(Item::CopyAddress(target.address)),
                labels.copy_address,
            ));
        }
        if let Some(text) = document {
            if !entries.is_empty() {
                entries.push(PopupMenuEntry::separator());
            }
            for ((label, enabled), action) in [
                (text.copy, Choice::CopySelection),
                (text.select_all, Choice::SelectAll),
            ] {
                let id = actions.insert(Item::Deliver(action));
                entries.push(if enabled {
                    PopupMenuEntry::action(id, label)
                } else {
                    PopupMenuEntry::disabled_action(id, label)
                });
            }
        }
        (
            Self {
                source: PopupSourceId::new(),
                actions,
            },
            PopupMenuHandle::new(entries),
        )
    }
}

pub(crate) struct Menu<T> {
    labels: LinkMenuLabels,
    popups: OverlayProducer,
    clipboard: RichClipboard,
    opening: Option<Opening<T>>,
}

impl<T> Menu<T> {
    pub fn new(labels: LinkMenuLabels, popups: &OverlayProducer, clipboard: RichClipboard) -> Self {
        Self {
            labels,
            popups: popups.clone(),
            clipboard,
            opening: None,
        }
    }

    pub fn open(
        &mut self,
        window: &Window,
        trigger: ContextMenuTrigger,
        target: Option<Destination<T>>,
        document: Option<DocumentActions>,
    ) -> bool {
        // Logical pixels, matching the compact text-editing menus.
        const WIDTH: f64 = 188.0;
        let (opening, menu) = Opening::prepare(self.labels, target, document);
        if menu.open_overlay_context_menu(
            window,
            opening.source.clone(),
            trigger,
            WIDTH,
            &self.popups,
        ) {
            self.opening = Some(opening);
            true
        } else {
            false
        }
    }

    pub fn finish(&mut self, result: &PopupResult) -> Option<Choice<T>> {
        let current = self.opening.as_ref()?;
        let PopupValue::Menu(id) = result.for_source(&current.source)? else {
            return None;
        };
        // Consume only a matching opening. A delayed result from an earlier
        // link cannot overwrite or activate the new destination.
        match self.opening.take()?.actions.into_action(id)? {
            Item::Deliver(choice) => Some(choice),
            Item::CopyAddress(address) => {
                self.clipboard.write_plain(&address);
                None
            }
        }
    }
}

impl<T> Drop for Menu<T> {
    fn drop(&mut self) {
        if let Some(opening) = &self.opening
            && let Err(error) = self.popups.request_popup_close(&opening.source)
        {
            diagnostics::report(format_args!("Cannot close link or text menu: {error}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PopupCommandQueue, interaction::clipboard::RichText};
    use std::cell::RefCell;

    const LABELS: LinkMenuLabels = LinkMenuLabels {
        open: "open",
        copy_address: "address",
    };

    struct Sink(Rc<RefCell<String>>);

    impl RichText for Sink {
        fn write(&mut self, plain: &str, html: Option<&str>) -> bool {
            assert!(
                html.is_none(),
                "copying an address should publish plain text"
            );
            plain.clone_into(&mut self.0.borrow_mut());
            true
        }
    }

    fn destination(address: &str, activation: usize) -> Destination<usize> {
        Destination {
            address: address.into(),
            activation,
        }
    }

    #[test]
    fn link_and_document_actions_have_distinct_destinations_and_availability() {
        let text = || DocumentActions {
            copy: ("selection", false),
            select_all: ("all", true),
        };
        let link = || destination("https://example.org/", 7);
        let (_, both) = Opening::prepare(LABELS, Some(link()), Some(text()));
        assert!(
            both.entries()
                == [
                    PopupMenuEntry::action(0, LABELS.open),
                    PopupMenuEntry::action(1, LABELS.copy_address),
                    PopupMenuEntry::separator(),
                    PopupMenuEntry::disabled_action(2, "selection"),
                    PopupMenuEntry::action(3, "all")
                ]
        );
        let (_, plain) = Opening::<usize>::prepare(LABELS, None, Some(text()));
        assert!(
            plain.entries()
                == [
                    PopupMenuEntry::disabled_action(0, "selection"),
                    PopupMenuEntry::action(1, "all")
                ]
        );
        let (_, standalone) = Opening::prepare(LABELS, Some(link()), None);
        assert!(standalone.entries() == both.entries()[..2]);
    }

    #[test]
    fn stale_and_duplicate_results_cannot_open_or_copy_another_address() {
        let queue = PopupCommandQueue::new();
        let copied = Rc::new(RefCell::new(String::new()));
        let mut menu = Menu::new(
            LABELS,
            &queue.producer(),
            RichClipboard::with_writer(Sink(copied.clone())),
        );
        let (old, _) = Opening::prepare(
            LABELS,
            Some(destination("https://example.org/old", 1)),
            None,
        );
        let (new, _) = Opening::prepare(
            LABELS,
            Some(destination("https://example.org/new?a=1&b=2", 2)),
            None,
        );
        let source = new.source.clone();
        menu.opening = Some(new);
        assert!(
            menu.finish(&PopupResult::new(old.source, PopupValue::Menu(0)))
                .is_none()
        );
        assert!(
            menu.finish(&PopupResult::new(source.clone(), PopupValue::Menu(1)))
                .is_none()
        );
        assert_eq!(&*copied.borrow(), "https://example.org/new?a=1&b=2");
        assert!(
            menu.finish(&PopupResult::new(source, PopupValue::Menu(0)))
                .is_none()
        );
    }
}
