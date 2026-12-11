//! Turns one semantic tree update into UIA events after the snapshot is visible.
//! In particular the committed Value and provisional TextEdit are distinct.
//! Chromium suppresses CompositionFinalized because Narrator would speak the
//! normal commit twice (ax_platform_node_win.cc, crbug.com/493951242).
use super::{array::Array, context::Context, patterns, report};
use accesskit::{Live, Rect, Role};
use accesskit_consumer::{
    FilterResult, FullNodeId, NodeRef, TreeChangeHandler, TreeState, common_filter,
};
use std::{collections::HashSet, sync::Arc};
use windows::{
    Win32::{System::Variant::VARIANT, UI::Accessibility::*},
    core::BSTR,
};

enum Event {
    Simple(FullNodeId, UIA_EVENT_ID),
    Property(FullNodeId, UIA_PROPERTY_ID, VARIANT, VARIANT),
    Composition(FullNodeId, String),
    Retired(IRawElementProviderSimple, UIA_EVENT_ID),
}

pub(crate) struct Changes<'a> {
    context: &'a Arc<Context>,
    listening: bool,
    events: Vec<Event>,
    text: HashSet<FullNodeId>,
    pub(crate) geometry_changed: bool,
}

impl<'a> Changes<'a> {
    #[cfg(test)]
    pub(crate) fn property_changes(
        &self,
        id: FullNodeId,
        property: UIA_PROPERTY_ID,
    ) -> impl Iterator<Item = (&VARIANT, &VARIANT)> {
        self.events.iter().filter_map(move |event| match event {
            Event::Property(target, key, old, new) if *target == id && *key == property => {
                Some((old, new))
            }
            _ => None,
        })
    }

    #[cfg(test)]
    #[track_caller]
    pub(crate) fn assert_offscreen_changes(&self, id: FullNodeId, expected: &[(bool, bool)]) {
        let actual: Vec<_> = self
            .property_changes(id, UIA_IsOffscreenPropertyId)
            .map(|(old, new)| (bool::try_from(old).unwrap(), bool::try_from(new).unwrap()))
            .collect();
        assert_eq!(actual, expected);
    }

    pub(crate) fn new(context: &'a Arc<Context>, listening: bool) -> Self {
        Self {
            context,
            listening,
            events: Vec::new(),
            text: HashSet::new(),
            geometry_changed: false,
        }
    }

    pub(crate) fn marked(&mut self, field: FullNodeId, text: &str) {
        self.events.push(Event::Composition(field, text.to_owned()));
    }

    pub(crate) fn offscreen(&mut self, tree: &TreeState, id: FullNodeId, value: bool) {
        if self.listening
            && tree
                .node_by_id(id)
                .is_some_and(|node| common_filter(&node) == FilterResult::Include)
        {
            self.events.push(Event::Property(
                id,
                UIA_IsOffscreenPropertyId,
                (!value).into(),
                value.into(),
            ));
        }
    }

    /// The OS indicator re-queries GetSelection on a selection event. Paint
    /// can supply the first box after the logical edit was already announced,
    /// or move the same insertion offset when a field scrolls or wraps.
    pub(crate) fn caret_bounds_changed(
        &mut self,
        before: Option<(FullNodeId, Option<Rect>)>,
        tree: &TreeState,
        deferred: Option<FullNodeId>,
        composing: bool,
    ) -> Option<FullNodeId> {
        let after = focused_caret(tree)?;
        let (field, bounds) = after;
        let queued = self.events.iter().position(|event| {
            matches!(
                event,
                Event::Simple(id, kind)
                    if *id == field && *kind == UIA_Text_TextSelectionChangedEventId
            )
        });
        let previous_bounds = before.filter(|(id, _)| *id == field).map(|(_, rect)| rect);
        if let Some(index) = queued {
            // IME clients receive the selection together with the composition
            // event from this snapshot, even before its paragraph is painted.
            // An already clipped field may receive no further paint. Deliver
            // its logical moves immediately even though there is no box.
            if bounds.is_none()
                && previous_bounds.flatten().is_some()
                && deferred != Some(field)
                && !composing
            {
                // An accessibility edit can publish before its requested paint.
                // Announce the new position with its box on the next snapshot.
                // If it remains clipped, still deliver the logical selection.
                self.events.remove(index);
                return Some(field);
            }
        } else if deferred == Some(field)
            // Focus entry already prompts a query. Only an existing focused
            // field needs an extra notification when its geometry changes.
            || previous_bounds.is_some_and(|previous| previous != bounds)
        {
            self.events
                .push(Event::Simple(field, UIA_Text_TextSelectionChangedEventId));
        }
        None
    }

    fn text_run(&mut self, node: &NodeRef) {
        if node.role() == Role::TextRun
            && let Some(owner) = node.filtered_parent(&common_filter)
            && owner.supports_text_ranges()
        {
            // Geometry, transparent clipping and line wrapping can change the
            // run list even when the editor value is identical. Editable fields
            // use their committed Value and their explicit composition snapshot.
            if !owner.is_text_input() {
                self.text_changed(owner.id());
            }
        }
    }

    fn properties(&mut self, old: &NodeRef, new: &NodeRef) {
        patterns::changed_properties(old, new, |id, from, to| {
            // A region and the heading that names it can both change in
            // one publication. AccessKit reports them in arbitrary order.
            // Check for duplicates only on actual region property changes.
            if new.role() == Role::Region && self.events.iter().any(|event| {
                matches!(event, Event::Property(target, key, ..) if *target == new.id() && *key == id)
            }) {
                return;
            }
            self.events.push(Event::Property(new.id(), id, from, to));
        });
    }

    fn appeared(&mut self, node: &NodeRef) {
        if patterns::selected(node) == Some(true) {
            self.selection(node, true);
        }
        if node.is_dialog() {
            self.simple(node, UIA_Window_WindowOpenedEventId);
        }
        if node.live() != Live::Off && patterns::name(node).is_some() {
            self.simple(node, UIA_LiveRegionChangedEventId);
        }
    }

    fn selection(&mut self, node: &NodeRef, selected: bool) {
        let multi = node
            .selection_container(&common_filter)
            .is_some_and(|group| group.is_multiselectable());
        if selected {
            self.simple(
                node,
                if multi {
                    UIA_SelectionItem_ElementAddedToSelectionEventId
                } else {
                    UIA_SelectionItem_ElementSelectedEventId
                },
            );
        } else if multi {
            self.simple(node, UIA_SelectionItem_ElementRemovedFromSelectionEventId);
        }
    }

    pub(crate) fn focus(&mut self, field: FullNodeId) {
        // A newly focused control must be identifiable before its edit or
        // selection notifications are interpreted by a screen reader.
        self.events
            .insert(0, Event::Simple(field, UIA_AutomationFocusChangedEventId));
    }

    fn text_changed(&mut self, node: FullNodeId) {
        if self.text.insert(node) {
            self.events
                .push(Event::Simple(node, UIA_Text_TextChangedEventId));
        }
    }

    fn simple(&mut self, node: &NodeRef, event: UIA_EVENT_ID) {
        self.events.push(Event::Simple(node.id(), event));
    }

    pub(crate) fn listening() -> bool {
        // SAFETY: UIA takes no parameters and acquires no application lock.
        unsafe { UiaClientsAreListening() }.as_bool()
    }

    pub(crate) fn raise(self) {
        enum Notification {
            Simple(UIA_EVENT_ID),
            Property(UIA_PROPERTY_ID, VARIANT, VARIANT),
            Composition(String),
        }
        // Bind every still-live recipient before the first callback. If it
        // disappears meanwhile, UIA sees the old, disconnected element.
        let notifications: Vec<_> = self
            .events
            .into_iter()
            .filter_map(|event| {
                let (id, notification) = match event {
                    Event::Simple(id, event) => (id, Notification::Simple(event)),
                    Event::Property(id, property, old, new) => {
                        (id, Notification::Property(property, old, new))
                    }
                    Event::Composition(id, text) => (id, Notification::Composition(text)),
                    Event::Retired(element, event) => {
                        return Some((element, Notification::Simple(event)));
                    }
                };
                Some((self.context.current_provider(id)?, notification))
            })
            .collect();
        for (element, notification) in notifications {
            // SAFETY: Each SDK call borrows an owned provider and event data
            // for its duration. Neither the tree nor its identity cache is locked.
            report(match notification {
                Notification::Simple(event) => unsafe { UiaRaiseAutomationEvent(&element, event) },
                Notification::Property(id, old, new) => unsafe {
                    UiaRaiseAutomationPropertyChangedEvent(&element, id, &old, &new)
                },
                Notification::Composition(text) => Array::string(&BSTR::from(text.as_str()))
                    .and_then(|array| unsafe {
                        UiaRaiseTextEditTextChangedEvent(
                            &element,
                            TextEditChangeType_Composition,
                            array.as_ptr(),
                        )
                    }),
            });
        }
    }
}

impl TreeChangeHandler for Changes<'_> {
    fn node_added(&mut self, node: &NodeRef) {
        self.geometry_changed = true;
        if !self.listening {
            return;
        }
        self.text_run(node);
        if common_filter(node) != FilterResult::Include {
            return;
        }
        self.appeared(node);
    }

    fn node_updated(&mut self, old: &NodeRef, new: &NodeRef) {
        self.geometry_changed = self.geometry_changed
            || old.raw_bounds() != new.raw_bounds()
            || old.data().transform() != new.data().transform()
            || old.data().children() != new.data().children();
        if old.role() != new.role() || old.author_id() != new.author_id() {
            // A stable path can acquire a different semantic control without
            // a removal callback. Clients retaining its old patterns must
            // reacquire them, including when a field becomes private.
            self.context.remove(new.id());
            // AccessKit reports focus moves by node ID. If this path retains
            // focus, its new COM identity still needs a focus notification;
            // otherwise the client keeps querying the disconnected provider.
            if self.listening && old.is_focused() && new.is_focused() {
                self.focus(new.id());
            }
        }
        if !self.listening {
            return;
        }
        let visible = common_filter(new) == FilterResult::Include;
        if old.raw_value() != new.raw_value() {
            self.text_run(new);
            if visible && new.is_text_input() {
                self.text_changed(new.id());
            }
        }
        let was_visible = common_filter(old) == FilterResult::Include;
        if !visible {
            if was_visible {
                if old.is_dialog() {
                    self.simple(old, UIA_Window_WindowClosedEventId);
                }
                if patterns::selected(old) == Some(true)
                    && let Some(group) = old.selection_container(&common_filter)
                {
                    self.simple(&group, UIA_Selection_InvalidatedEventId);
                }
            }
            return;
        }
        if new.supports_text_ranges() && selection_changed(old, new) {
            self.simple(new, UIA_Text_TextSelectionChangedEventId);
        }
        self.properties(old, new);
        // AccessKit reports the changed heading alone when the region's
        // labelled-by relation stays identical. Its resolved name and even
        // its eligibility as a landmark can still change.
        if new.role() == Role::Heading
            && old.data().label() != new.data().label()
            && let (Some(before), Some(after)) = (old.parent(), new.parent())
            && before.id() == after.id()
            && after.role() == Role::Region
            && after.data().labelled_by() == [new.locate().0]
            && common_filter(&after) == FilterResult::Include
        {
            self.properties(&before, &after);
        }
        // An existing hidden node becoming visible has the same observable
        // lifetime as a newly inserted dialog, selected option or live region.
        if !was_visible {
            self.appeared(new);
            return;
        }
        if new.live() != Live::Off
            && let Some(name) = patterns::name(new)
            && (old.live() != new.live() || patterns::name(old).as_ref() != Some(&name))
        {
            self.simple(new, UIA_LiveRegionChangedEventId);
        }
        if patterns::selected(old) != patterns::selected(new)
            && let Some(on) = patterns::selected(new)
        {
            self.selection(new, on);
        }
    }

    fn focus_moved(&mut self, _old: Option<&NodeRef>, new: Option<&NodeRef>) {
        if !self.listening {
            return;
        }
        if let Some(node) = new {
            self.focus(node.id());
        }
    }

    fn node_removed(&mut self, node: &NodeRef) {
        self.geometry_changed = true;
        if self.listening {
            self.text_run(node);
            if common_filter(node) == FilterResult::Include {
                if node.is_dialog() {
                    self.events.push(Event::Retired(
                        self.context.element(node.id()).into_interface(),
                        UIA_Window_WindowClosedEventId,
                    ));
                }
                if patterns::selected(node) == Some(true)
                    && let Some(group) = node.selection_container(&common_filter)
                {
                    self.simple(&group, UIA_Selection_InvalidatedEventId);
                }
            }
        }
        self.context.remove(node.id());
    }
}

// Inspect only the active insertion point. This performs one run geometry
// query per snapshot while a UIA client listens, independent of document size.
pub(crate) fn focused_caret(tree: &TreeState) -> Option<(FullNodeId, Option<Rect>)> {
    let node = tree.focus().filter(NodeRef::is_text_input)?;
    let selection = node.raw_text_selection()?;
    if selection.anchor != selection.focus {
        return None;
    }
    let range = node.text_selection_focus()?.to_degenerate_range();
    let bounds = range
        .bounding_boxes()
        .into_iter()
        .find(|r| r.height() > 0.0);
    Some((node.id(), bounds))
}

fn selection_changed(old: &NodeRef, new: &NodeRef) -> bool {
    if !new.is_text_input() {
        return old.raw_text_selection() != new.raw_text_selection();
    }
    // Run boundaries can move on wrapping, clipping or a bidi direction
    // change. Compare logical endpoints, preserving the active end even for
    // backward selections. Equal run-local offsets can also move globally.
    let endpoints = |node: &NodeRef| {
        Some((
            node.text_selection_anchor()?.to_global_utf16_index(),
            node.text_selection_focus()?.to_global_utf16_index(),
        ))
    };
    endpoints(old) != endpoints(new)
}

#[cfg(test)]
mod tests {
    use crate::{
        graphics::Rect,
        platform::windowing::win32::accessibility::{
            context::Context,
            events::Event,
            tests::{painted_publication, publication},
        },
        text::editor::{
            TextInput,
            accessibility::{EditorDocument, FieldDocument},
            test_layout,
        },
    };
    use std::sync::Arc;
    use windows::Win32::{
        Foundation::HWND,
        UI::Accessibility::{
            UIA_AutomationFocusChangedEventId as FOCUS, UIA_Text_TextChangedEventId as TEXT,
            UIA_Text_TextSelectionChangedEventId as SELECTION,
        },
    };

    #[test]
    fn revealing_an_existing_dialog_announces_open_and_live_content_once() {
        use crate::{AccessibilityBuilder, graphics::Rect};
        use accesskit::{Live, Node, Role};
        use windows::Win32::UI::Accessibility::{
            UIA_LiveRegionChangedEventId, UIA_Window_WindowClosedEventId,
            UIA_Window_WindowOpenedEventId,
        };
        let dialog = |hidden| {
            let mut builder = AccessibilityBuilder::new("fixture", Rect::new_empty());
            let mut node = Node::new(Role::Dialog);
            node.set_label("fixture");
            node.set_live(Live::Polite);
            if hidden {
                node.set_hidden();
            }
            let id = builder.push_node(&[0], node, Vec::new());
            builder.finish(vec![id]).into_parts().0
        };
        let ctx = Context::new(HWND::default(), Arc::new(|_| {}), dialog(true), true, false);
        let opened = ctx.update(dialog(false), None, true);
        let count = |events: &[Event], id| {
            events
                .iter()
                .filter(|e| matches!(e, Event::Simple(_, event) if *event == id))
                .count()
        };
        assert_eq!(count(&opened.events, UIA_Window_WindowOpenedEventId), 1);
        assert_eq!(count(&opened.events, UIA_LiveRegionChangedEventId), 1);
        assert!(ctx.update(dialog(false), None, true).events.is_empty());
        assert_eq!(
            count(
                &ctx.update(dialog(true), None, true).events,
                UIA_Window_WindowClosedEventId
            ),
            1
        );
    }

    #[test]
    fn only_focus_is_announced_when_the_placeholder_receives_its_first_tree() {
        use crate::{AccessibilityBuilder, graphics::Rect};
        use accesskit::{Live, Node, Role};
        let empty = AccessibilityBuilder::new("fixture", Rect::new_empty())
            .finish(Vec::new())
            .into_parts()
            .0;
        let ctx = Context::new(HWND::default(), Arc::new(|_| {}), empty, true, true);
        let mut builder = AccessibilityBuilder::new("fixture", Rect::new_empty());
        let mut live = Node::new(Role::Status);
        live.set_live(Live::Polite);
        live.set_label("status");
        let live = builder.push_node(&[0, 0], live, Vec::new());
        let mut choice = Node::new(Role::ListBoxOption);
        choice.set_selected(true);
        let choice = builder.push_node(&[0, 1, 0], choice, Vec::new());
        let list = builder.push_node(&[0, 1], Node::new(Role::ListBox), vec![choice]);
        let dialog = builder.push_node(&[0], Node::new(Role::Dialog), vec![live, list]);
        builder.set_focus(choice);
        let changes = ctx.update(builder.finish(vec![dialog]).into_parts().0, None, true);
        let focused = ctx.state.read().unwrap().tree.state().focus_id().unwrap();
        assert!(matches!(changes.events.as_slice(), [Event::Simple(id, FOCUS)] if *id == focused));
    }

    #[test]
    fn a_replaced_focused_element_announces_its_new_identity_once() {
        let doc = EditorDocument::default();
        let mut input = TextInput::new("fixture".into(), false);
        let (tree, _, _) = publication(&doc, &input, true);
        let ctx = Context::new(HWND::default(), Arc::new(|_| {}), tree, true, false);
        input.set_secret(true);
        let (tree, mark, _) = publication(&doc, &input, true);
        let focused = ctx.state.read().unwrap().tree.state().focus_id().unwrap();
        let changes = ctx.update(tree, mark, true);
        assert!(matches!(changes.events.first(), Some(Event::Simple(id, FOCUS)) if *id == focused));
        assert_eq!(
            changes
                .events
                .iter()
                .filter(|e| matches!(e, Event::Simple(_, FOCUS)))
                .count(),
            1
        );
    }

    #[test]
    fn cursor_indicator_requeries_after_paint_and_clipping_only_while_focused() {
        let mut input = TextInput::new(String::new(), false);
        let mut doc = EditorDocument::default();
        let layout = test_layout(&mut input);
        let (tree, _, _) = publication(&doc, &input, true);
        let ctx = Context::new(HWND::default(), Arc::new(|_| {}), tree, true, false);
        doc.painted(&input.document_owner, input.revision());
        let update = |viewport, focused: bool| {
            let (mut tree, mark, _) = painted_publication(&input, &doc, &layout, viewport);
            if !focused {
                tree.focus = tree.tree.as_ref().unwrap().root;
            }
            ctx.update(tree, mark, true)
                .events
                .iter()
                .filter(|e| matches!(e, Event::Simple(_, SELECTION)))
                .count()
        };
        assert_eq!(update(None, true), 1);
        assert_eq!(update(None, true), 0);
        assert_eq!(update(Some(Rect::new_empty()), true), 1);
        assert_eq!(update(None, true), 1);
        assert_eq!(update(Some(Rect::new_empty()), false), 0);
        assert_eq!(update(None, false), 0);
    }

    #[test]
    fn entering_a_field_announces_focus_without_reannouncing_its_selection() {
        use crate::{AccessibilityBuilder, accessibility::rect_to_accesskit};
        use accesskit::{Node, Role, TextPosition, TextSelection};

        let publish = |focus: usize| {
            let bounds = Rect::from_wh(100.0, 30.0);
            let mut builder = AccessibilityBuilder::new("", bounds);
            let button = builder.push_node(&[0], Node::new(Role::Button), Vec::new());
            let mut roots = vec![button];
            for index in 1..=2 {
                let mut run = Node::new(Role::TextRun);
                run.set_value("a");
                run.set_character_lengths([1]);
                run.set_character_positions([0.0]);
                run.set_character_widths([10.0]);
                run.set_text_direction(accesskit::TextDirection::LeftToRight);
                run.set_bounds(rect_to_accesskit(bounds));
                let run = builder.push_node(&[index, 0], run, Vec::new());
                let caret = TextPosition {
                    node: run,
                    character_index: 0,
                };
                let mut field = Node::new(Role::TextInput);
                field.set_text_selection(TextSelection {
                    anchor: caret,
                    focus: caret,
                });
                roots.push(builder.push_node(&[index], field, vec![run]));
            }
            builder.set_focus(roots[focus]);
            builder.finish(roots).into_parts().0
        };
        let ctx = Context::new(HWND::default(), Arc::new(|_| {}), publish(0), true, false);
        for focus in [1, 2] {
            let events = ctx.update(publish(focus), None, true).events;
            assert_eq!(
                events
                    .iter()
                    .filter(|e| matches!(e, Event::Simple(_, FOCUS)))
                    .count(),
                1
            );
            assert!(
                !events
                    .iter()
                    .any(|e| matches!(e, Event::Simple(_, SELECTION)))
            );
        }
    }

    #[test]
    fn an_already_clipped_field_announces_a_logical_caret_move_immediately() {
        let mut input = TextInput::new("abc".into(), false);
        let mut doc = EditorDocument::default();
        let layout = test_layout(&mut input);
        doc.painted(&input.document_owner, input.revision());
        let clipped = Some(Rect::new_empty());
        let (tree, _, _) = painted_publication(&input, &doc, &layout, clipped);
        let ctx = Context::new(HWND::default(), Arc::new(|_| {}), tree, true, false);
        input.set_caret(0, false);
        let layout = test_layout(&mut input);
        doc.painted(&input.document_owner, input.revision());
        let (tree, mark, _) = painted_publication(&input, &doc, &layout, clipped);
        let events = ctx.update(tree, mark, true).events;
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, Event::Simple(_, SELECTION)))
                .count(),
            1
        );
    }

    #[test]
    fn one_edit_announces_the_caret_once_with_its_new_geometry() {
        let mut input = TextInput::new("abc".into(), false);
        let mut doc = EditorDocument::default();
        let layout = test_layout(&mut input);
        doc.painted(&input.document_owner, input.revision());
        let (tree, _, _) = painted_publication(&input, &doc, &layout, None);
        let ctx = Context::new(HWND::default(), Arc::new(|_| {}), tree, true, false);
        let update = |input: &TextInput, doc: &EditorDocument, layout| {
            let (tree, mark, _) = painted_publication(input, doc, layout, None);
            ctx.update(tree, mark, true)
                .events
                .iter()
                .filter(|e| matches!(e, Event::Simple(_, SELECTION)))
                .count()
        };
        input.replace_selection("x");
        assert_eq!(update(&input, &doc, &layout), 0);
        let layout = test_layout(&mut input);
        doc.painted(&input.document_owner, input.revision());
        assert_eq!(update(&input, &doc, &layout), 1);
        assert_eq!(update(&input, &doc, &layout), 0);
        // A field that still lacks its paint on the next publication can
        // nevertheless report its logical offset to a screen reader.
        input.replace_selection("y");
        assert_eq!(update(&input, &doc, &layout), 0);
        assert_eq!(update(&input, &doc, &layout), 1);
        assert_eq!(update(&input, &doc, &layout), 0);
    }

    #[test]
    fn marks_and_commits_publish_distinct_events() {
        let doc = EditorDocument::default();
        let mut input = TextInput::new("x".into(), false);
        let (tree, _, _) = publication(&doc, &input, true);
        let ctx = Context::new(HWND::default(), Arc::new(|_| {}), tree, true, false);
        let update = |input: &TextInput| {
            let (tree, mark, _) = publication(&doc, input, true);
            ctx.update(tree, mark, true).events
        };
        for text in ["가", "간"] {
            input.set_preedit(text.into(), None);
            let events = update(&input);
            assert_eq!(
                events
                    .iter()
                    .filter(|e| matches!(e, Event::Composition(_, s) if s == text))
                    .count(),
                1
            );
            assert!(!events.iter().any(|e| matches!(e, Event::Simple(_, TEXT))));
            assert!(update(&input).is_empty());
        }
        // Both syllables have the same extent; replacing the mark with committed
        // text reshapes its runs but leaves the logical caret exactly in place.
        input.clear_preedit();
        input.replace_selection("간");
        let commit = update(&input);
        assert_eq!(
            commit
                .iter()
                .filter(|e| matches!(e, Event::Simple(_, TEXT)))
                .count(),
            1
        );
        assert!(
            !commit
                .iter()
                .any(|e| matches!(e, Event::Composition(..) | Event::Simple(_, SELECTION)))
        );
    }
}
