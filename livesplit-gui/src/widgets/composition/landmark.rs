//! Structural landmarks around existing widget content. The child keeps its layout,
//! events and focus. The caller chooses the landmark by purpose and supplies its
//! localized name or a visible heading as the first accessible child.

use crate::{
    AccessibilityBuilder, FontContext, GuiResult,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    graphics::Rect,
    widgets::{Event, FlexProperties, Update, Widget},
};
use accesskit::{ActionRequest, Node, NodeId, Role};
use std::borrow::Cow;

enum Kind {
    Main,
    Form(Cow<'static, str>),
    Region {
        label: Option<Cow<'static, str>>,
        localized_type: Cow<'static, str>,
    },
}

/// Adds a non-focusable landmark when its child publishes accessible content.
/// Construction and ordinary event routing require no additional allocation.
pub struct Landmark<W> {
    kind: Kind,
    child: W,
    bounds: Rect,
}

impl<W> Landmark<W> {
    fn new(kind: Kind, child: W) -> Self {
        Self {
            kind,
            child,
            bounds: Rect::new_empty(),
        }
    }

    /// Identify the window's primary working area. Use once per document.
    pub fn main(child: W) -> Self {
        Self::new(Kind::Main, child)
    }

    /// Identify related editable fields with a caller-supplied name.
    pub fn form(label: impl Into<Cow<'static, str>>, child: W) -> Self {
        Self::new(Kind::Form(label.into()), child)
    }

    /// Identify a named section that merits a navigation stop in a screen reader.
    /// Supply the localized word for the region role separately from its name.
    pub fn region(
        label: impl Into<Cow<'static, str>>,
        localized_type: impl Into<Cow<'static, str>>,
        child: W,
    ) -> Self {
        Self::new(
            Kind::Region {
                label: Some(label.into()),
                localized_type: localized_type.into(),
            },
            child,
        )
    }

    /// Use the first accessible child, which must be the visible heading, as
    /// the name. The localized role describes the section independently of
    /// that heading, which stays available for heading navigation.
    pub fn headed_region(localized_type: impl Into<Cow<'static, str>>, child: W) -> Self {
        Self::new(
            Kind::Region {
                label: None,
                localized_type: localized_type.into(),
            },
            child,
        )
    }
}

impl<Message, W: Widget<Message>> Widget<Message> for Landmark<W> {
    fn single_child(&self) -> Option<&dyn Widget<Message>> {
        Some(&self.child)
    }

    fn single_child_mut(&mut self) -> Option<&mut dyn Widget<Message>> {
        Some(&mut self.child)
    }

    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        self.child.handle_event(event)
    }

    fn flex_properties(&self) -> FlexProperties {
        self.child.flex_properties()
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        if !is_accessible_rect(self.bounds) {
            return;
        }

        let mut children = Vec::new();
        path.push(0);
        self.child
            .append_accessibility(builder, path, &mut children);
        path.pop();
        let Some(&first) = children.first() else {
            return;
        };
        let mut node = match &self.kind {
            Kind::Main => Node::new(Role::Main),
            Kind::Form(name) => {
                let mut node = Node::new(Role::Form);
                node.set_label(name.as_ref());
                node
            }
            Kind::Region {
                label,
                localized_type,
            } => {
                let mut node = Node::new(Role::Region);
                AccessibilityBuilder::set_region_type(&mut node, localized_type);
                if let Some(label) = label {
                    node.set_label(label.as_ref());
                } else {
                    // Retain the heading relationship so a language change
                    // reaches a client querying the same region provider.
                    node.push_labelled_by(first);
                }
                node
            }
        };
        node.set_bounds(rect_to_accesskit(self.bounds));
        nodes.push(builder.push_node(path, node, children));
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        match path.split_first() {
            Some((&0, rest)) => self.child.handle_accessibility_action(rest, request),
            _ => Update::none(),
        }
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.child.layout(fonts, rect)?;
        self.bounds = rect;
        Ok(())
    }
}
