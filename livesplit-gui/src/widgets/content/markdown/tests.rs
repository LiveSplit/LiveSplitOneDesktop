//! CPU-only layout, link activation and immutable paragraph-cache checks.

use crate::{
    appearance::theme::Appearance,
    graphics::{surfaces, text::FontMgr},
    widgets::content::markdown::{paragraph::ParagraphView, *},
};
use accesskit::{Action, ActionRequest, Role, TreeId};

const LABELS: MarkdownLabels = MarkdownLabels {
    link: crate::widgets::LinkMenuLabels {
        open: "fixture.open",
        copy_address: "fixture.address",
    },
    document: "fixture.document",
    copy: "fixture.copy",
    select_all: "fixture.select_all",
};

#[test]
fn section_margins_inset_paragraphs_and_whole_table_rows() {
    let mut document = Document::parse("Section\n\nDate\n\n|Left|Right|\n|---|---|\n\nNext");
    document.blocks[1].section_depth = 1;
    for cell in &mut document.blocks[2..4] {
        cell.section_depth = 2;
    }

    let style = Appearance::Light.markdown_style();
    let indent = f64::from(style.indent);
    let mut widget = Markdown::with_overlays(
        Arc::new(document),
        MarkdownImageHandle::default(),
        style,
        &crate::PopupCommandQueue::new().producer(),
        LABELS,
        RichClipboard::default(),
        |_, _| (),
    );
    let bounds = Rect::from_wh(400.0, 260.0);
    widget
        .layout(&FontContext::new(FontMgr::new()), bounds)
        .unwrap();
    let mut builder = AccessibilityBuilder::new("fixture", bounds);
    let mut nodes = Vec::new();
    widget.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    let (tree, _) = builder.finish(nodes).into_parts();
    let rect = |label: &str| {
        tree.nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Label && node.value() == Some(label))
            .and_then(|(_, node)| node.bounds())
            .unwrap()
    };
    let section = rect("Section");
    assert_eq!(rect("Date").x0, section.x0 + indent);
    assert_eq!(rect("Left").x0, section.x0 + 2.0 * indent);
    assert_eq!(rect("Left").x1, rect("Right").x0);
    assert_eq!(rect("Right").x1, section.x1);
    assert_eq!(rect("Next").x0, section.x0);
}

#[test]
fn accessible_link_focus_releases_document_selection_and_keeps_link_order() {
    let fonts = FontContext::new(FontMgr::new());

    let mut widget = Markdown::with_overlays(
        Arc::new(Document::parse(
            "[one](https://example.org/1) [two](https://example.org/2) [three](https://example.org/3)",
        )),
        MarkdownImageHandle::default(),
        Appearance::Dark.markdown_style(),
        &crate::PopupCommandQueue::new().producer(),
        LABELS,
        crate::RichClipboard::default(),
        |url, _| url.to_owned(),
    );

    let bounds = Rect::from_wh(300.0, 100.0);
    widget.layout(&fonts, bounds).unwrap();
    let mut builder = AccessibilityBuilder::new("fixture", bounds);
    let mut nodes = Vec::new();
    widget.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    let (tree, paths) = builder.finish(nodes).into_parts();
    let links: Vec<_> = tree
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::Link)
        .collect();
    assert_eq!(links.len(), 3);

    widget.selection.select_all();
    let old_target = widget.editing().unwrap().target;
    let (id, _) = links[2];

    widget.handle_accessibility_action(
        &paths[id],
        &ActionRequest {
            action: Action::Focus,
            target_tree: TreeId::ROOT,
            target_node: *id,
            data: None,
        },
    );

    assert!(widget.content.has_focus());
    assert!(!widget.selection.view.focused.get());
    assert!(widget.selection.view.selection.get().is_empty());
    assert!(!old_target.is_live());
    assert!(widget.advance_focus_within(true));

    let mut builder = AccessibilityBuilder::new("fixture", bounds);
    let mut nodes = Vec::new();
    widget.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    let (tree, _) = builder.finish(nodes).into_parts();
    let (_, focused) = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();

    assert_eq!(focused.label(), Some("two"));
}

#[test]
fn markdown_focus_skips_documents_without_links() {
    let mut widget = Markdown::with_overlays(
        Arc::new(Document::parse("# Rules\n\nPlain selectable content.")),
        MarkdownImageHandle::default(),
        Appearance::Dark.markdown_style(),
        &crate::PopupCommandQueue::new().producer(),
        LABELS,
        crate::RichClipboard::default(),
        |_, _| (),
    );

    assert!(!widget.focus_first());
    assert!(!widget.has_focus());

    assert!(!widget.focus_last());
    assert!(!widget.has_focus());

    for backwards in [false, true] {
        widget.selection.select_all();
        let previous_target = widget.editing().unwrap().target;

        assert!(!widget.advance_focus_within(backwards));
        assert!(!widget.has_focus());
        assert!(widget.selection.view.selection.get().is_empty());
        assert!(!previous_target.is_live());
    }
}

#[test]
fn markdown_focus_moves_from_text_selection_into_links_in_both_directions() {
    for backwards in [false, true] {
        let mut widget = Markdown::with_overlays(
            Arc::new(Document::parse(
                "Read [the guide](https://example.org/guide).",
            )),
            MarkdownImageHandle::default(),
            Appearance::Dark.markdown_style(),
            &crate::PopupCommandQueue::new().producer(),
            LABELS,
            crate::RichClipboard::default(),
            |_, _| (),
        );

        widget.selection.select_all();
        let previous_target = widget.editing().unwrap().target;

        assert!(widget.advance_focus_within(backwards));
        assert!(widget.content.has_focus());
        assert!(!widget.selection.view.focused.get());
        assert!(widget.selection.view.selection.get().is_empty());
        assert!(!previous_target.is_live());

        assert!(!widget.advance_focus_within(backwards));
        assert!(!widget.has_focus());
    }
}

/// A fixed CPU surface isolates document painting from OS focus/blink timing.
#[track_caller]
fn selection_pixels(widget: &mut Markdown<()>, fonts: &FontContext, caret: bool) -> Vec<u8> {
    use crate::graphics::Color;

    const WIDTH: i32 = 300;
    const HEIGHT: i32 = 100;
    let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT)).unwrap();
    surface.canvas().clear(Color::TRANSPARENT);
    widget.draw(surface.canvas(), fonts, caret).unwrap();
    surface.image_snapshot().encode_png().unwrap()
}

#[test]
fn focused_read_only_content_paints_selection_but_never_an_insertion_caret() {
    use crate::text::{
        editor::{EditCommand, Movement},
        markdown::selection::Position,
    };

    let fonts = FontContext::new(FontMgr::new());
    let popups = crate::PopupCommandQueue::new();

    let mut widget = Markdown::with_overlays(
        Arc::new(Document::parse("Selectable **formatted** content")),
        MarkdownImageHandle::default(),
        Appearance::Dark.markdown_style(),
        &popups.producer(),
        LABELS,
        crate::RichClipboard::default(),
        |_, _| (),
    );

    widget.layout(&fonts, Rect::from_wh(300.0, 100.0)).unwrap();
    let idle = selection_pixels(&mut widget, &fonts, false);

    widget.selection.focus();
    assert_eq!(selection_pixels(&mut widget, &fonts, true), idle);

    // Both keyboard movement and assistive-technology selection can leave a
    // collapsed range in focused text. Neither turns the viewer into an input.
    widget.selection.command(
        &mut widget.content,
        EditCommand::Move {
            movement: Movement::WordRight,
            extend: false,
        },
    );

    assert_eq!(selection_pixels(&mut widget, &fonts, true), idle);

    let position = Position {
        block: 0,
        offset: 5,
    };

    widget.selection.select(position, position);
    assert_eq!(selection_pixels(&mut widget, &fonts, true), idle);
    assert_eq!(selection_pixels(&mut widget, &fonts, false), idle);

    widget.selection.select(Position::default(), position);
    let active_selection = selection_pixels(&mut widget, &fonts, true);
    assert_ne!(active_selection, idle);
    widget.handle_event(Event::WindowFocused(false));
    widget.handle_event(Event::SelectionActive(false));
    let inactive_selection = selection_pixels(&mut widget, &fonts, false);
    assert_ne!(inactive_selection, active_selection);
    assert_ne!(inactive_selection, idle);
    widget.handle_event(Event::SelectionActive(true));

    assert_eq!(
        selection_pixels(&mut widget, &fonts, false),
        active_selection
    );

    widget.clear_focus();
    assert!(widget.selection.view.selection.get().is_empty());
    assert_eq!(selection_pixels(&mut widget, &fonts, false), idle);

    // Collapsing a previously painted selection also clears its cached boxes.
    widget.selection.select(position, position);
    widget.selection.focus();
    assert_eq!(selection_pixels(&mut widget, &fonts, true), idle);
}

#[test]
fn native_markdown_exposes_headings_and_activatable_links() {
    let fonts = FontContext::new(FontMgr::new());
    let mut document = Document::parse(
        "# Rules\n\nRead **[the full guide](guide)**.\n\n![diagram](https://example.org/image.png)\n\nA **bold** conclusion.\n\n---",
    );
    document.resolve_urls("https://example.org/");

    let mut widget = Markdown::with_overlays(
        Arc::new(document),
        MarkdownImageHandle::default(),
        Appearance::Dark.markdown_style(),
        &crate::PopupCommandQueue::new().producer(),
        LABELS,
        crate::RichClipboard::default(),
        |url, _| url.to_owned(),
    );

    let bounds = Rect::from_wh(240.0, 500.0);
    widget.layout(&fonts, bounds).unwrap();
    let mut builder = AccessibilityBuilder::new("fixture", bounds);
    let mut nodes = Vec::new();
    widget.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    let (tree, paths) = builder.finish(nodes).into_parts();

    let node = |id| {
        &tree
            .nodes
            .iter()
            .find(|(candidate, _)| candidate == id)
            .unwrap()
            .1
    };
    let (_, heading) = tree
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Heading)
        .unwrap();
    assert_eq!((heading.label(), heading.level()), (Some("Rules"), Some(1)));
    let paragraphs: Vec<_> = tree
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::Paragraph)
        .collect();
    assert_eq!(paragraphs.len(), 1);
    let paragraph = &paragraphs[0].1;
    assert_eq!(paragraph.label(), None);
    let contents: Vec<_> = paragraph
        .children()
        .iter()
        .map(|id| {
            let n = node(id);
            (n.role(), n.value().or_else(|| n.label()))
        })
        .collect();
    assert_eq!(
        contents,
        [
            (Role::Label, Some("Read ")),
            (Role::Link, Some("the full guide")),
            (Role::Label, Some(".")),
        ]
    );
    for id in paragraph.children() {
        let n = node(id);
        let [run] = n.children() else {
            panic!("each inline owns its selectable text")
        };
        assert_eq!(node(run).role(), Role::TextRun);
        assert_eq!(node(run).value(), n.value().or_else(|| n.label()));
    }
    for visible in ["diagram", "A bold conclusion."] {
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.role() == Role::Label && n.value() == Some(visible))
        );
    }
    assert!(tree.nodes.iter().any(|(_, n)| n.role() == Role::Splitter));

    let (id, link) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Link)
        .unwrap();
    assert_eq!(link.label(), Some("the full guide"));
    assert_eq!(link.url(), Some("https://example.org/guide"));
    assert!(widget.focus_first());
    assert!(widget.focused_rect().is_some());
    assert!(!widget.selection.view.focused.get());

    // Link activation must reach the embedded control rather than be swallowed
    // as the document's read-only InsertNewline editing intention.
    use crate::interaction::events::{
        ElementState, Key, KeyEvent, KeyLocation, NamedKey, PhysicalKey,
    };

    for logical_key in [Key::Named(NamedKey::Enter), Key::Character(" ".into())] {
        let key = KeyEvent {
            physical_key: PhysicalKey::Unidentified,
            key_without_modifiers: logical_key.clone(),
            logical_key,
            text: None,
            location: KeyLocation::Standard,
            state: ElementState::Pressed,
            repeat: false,
            text_with_all_modifiers: None,
        };

        assert_eq!(
            widget
                .handle_event(Event::KeyboardInput(&key))
                .message
                .as_deref(),
            Some("https://example.org/guide")
        );
    }

    let update = widget.handle_accessibility_action(
        &paths[id],
        &ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: *id,
            data: None,
        },
    );

    assert_eq!(update.message.as_deref(), Some("https://example.org/guide"));
    assert!(widget.clear_focus());
}

#[test]
fn paragraph_layout_and_paint_reuse_shapes_until_width_or_fonts_change() {
    let fonts = FontContext::new(FontMgr::new());
    let other_fonts = FontContext::new(FontMgr::new());
    let document = Arc::new(Document::parse(
        "Unicode **日本語** and a long [wrapped link with several words](https://example.org/)",
    ));

    let mut widget = ParagraphView::new(
        document,
        0,
        MarkdownImageHandle::default(),
        Appearance::Dark.markdown_style(),
        &crate::PopupCommandQueue::new().producer(),
        &mut |url, _| url.to_owned(),
    );

    let mut surface = surfaces::raster_n32_premul((300, 300)).unwrap();

    for _ in 0..3 {
        widget.measure(&fonts, 160.0).unwrap();
        widget
            .layout(&fonts, Rect::from_xywh(5.0, 10.0, 160.0, 280.0))
            .unwrap();
        widget.draw(surface.canvas(), &fonts, false).unwrap();
    }

    assert_eq!(widget.shapes, 1);
    widget.layout(&fonts, Rect::from_wh(100.0, 280.0)).unwrap();
    assert_eq!(widget.shapes, 2);
    widget
        .layout(&other_fonts, Rect::from_wh(100.0, 280.0))
        .unwrap();
    assert_eq!(widget.shapes, 3);
}

#[test]
fn image_snapshots_preserve_link_focus_and_invalidate_only_referenced_images() {
    let fonts = FontContext::new(FontMgr::new());
    let mut document = Document::parse(
        "[Guide](https://example.org/guide) ![diagram](https://example.org/image.png)",
    );
    document.resolve_urls("https://example.org/");

    let images = MarkdownImageHandle::default();

    let mut widget = ParagraphView::new(
        Arc::new(document),
        0,
        images.clone(),
        Appearance::Dark.markdown_style(),
        &crate::PopupCommandQueue::new().producer(),
        &mut |url, _| url.to_owned(),
    );

    let bounds = Rect::from_wh(200.0, 300.0);
    widget.layout(&fonts, bounds).unwrap();
    assert!(widget.focus_first());

    let mut surface = surfaces::raster_n32_premul((20, 30)).unwrap();
    let image = surface.image_snapshot();
    let mut snapshot = MarkdownImages::new();
    snapshot.insert("https://example.org/image.png".into(), image.clone());
    images.replace(Arc::new(snapshot.clone()));
    widget.layout(&fonts, bounds).unwrap();

    assert!(widget.has_focus());
    assert_eq!(widget.shapes, 2);

    snapshot.insert("https://example.org/unrelated.png".into(), image);
    images.replace(Arc::new(snapshot));
    widget.layout(&fonts, bounds).unwrap();

    assert!(widget.has_focus());
    assert_eq!(widget.shapes, 2);
}

#[test]
fn linked_decorative_images_have_destination_names_and_keyboard_actions() {
    let fonts = FontContext::new(FontMgr::new());
    let popups = crate::PopupCommandQueue::new();
    let mut document = Document::parse("[![](image.png)](https://example.org/destination)");
    document.resolve_urls("https://example.org/");

    let mut widget = Markdown::with_overlays(
        Arc::new(document),
        MarkdownImageHandle::default(),
        Appearance::Dark.markdown_style(),
        &popups.producer(),
        LABELS,
        crate::RichClipboard::default(),
        |url, _| url.to_owned(),
    );

    let bounds = Rect::from_wh(240.0, 200.0);
    widget.layout(&fonts, bounds).unwrap();
    let mut builder = AccessibilityBuilder::new("fixture", bounds);
    let mut nodes = Vec::new();
    widget.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    let tree = builder.finish(nodes).into_parts().0;
    assert!(tree.nodes.iter().any(|(_, node)| node.role() == Role::Link
        && node.url() == Some("https://example.org/destination")
        && node.label() == Some("https://example.org/destination")));
    assert!(widget.focus_first());
    assert!(widget.focused_rect().is_some());
}

#[test]
fn markdown_tables_have_compact_rows_and_keep_columns_side_by_side() {
    let fonts = FontContext::new(FontMgr::new());
    let popups = crate::PopupCommandQueue::new();
    let document = Arc::new(Document::parse(
        "| First | Second |\n| - | - |\n| Value | Other |",
    ));

    let mut widget = Markdown::with_overlays(
        document,
        MarkdownImageHandle::default(),
        Appearance::Dark.markdown_style(),
        &popups.producer(),
        LABELS,
        crate::RichClipboard::default(),
        |_, _| (),
    );

    let width = 400.0;
    let measure = widget.measure(&fonts, width).unwrap();

    assert!(
        measure.height < 100.0,
        "two short table rows measured {measure_height}px",
        measure_height = measure.height
    );

    let bounds = Rect::from_wh(width, measure.height);
    widget.layout(&fonts, bounds).unwrap();
    let mut builder = AccessibilityBuilder::new("fixture", bounds);
    let mut nodes = Vec::new();
    widget.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    let tree = builder.finish(nodes).into_parts().0;
    let first = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Label && node.value() == Some("First"))
        .unwrap()
        .1
        .bounds()
        .unwrap();
    let second = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Label && node.value() == Some("Second"))
        .unwrap()
        .1
        .bounds()
        .unwrap();
    let value = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Label && node.value() == Some("Value"))
        .unwrap()
        .1
        .bounds()
        .unwrap();
    assert_eq!(first.y0, second.y0);
    assert!(first.x1 <= second.x0);
    assert!(value.y0 > first.y0 && value.y0 < first.y1 + 20.0);
}

#[test]
fn accessible_document_is_read_only_and_selection_uses_grapheme_positions() {
    use crate::text::markdown::selection::Position;
    use accesskit::{ActionData, TextPosition, TextSelection};

    let fonts = FontContext::new(FontMgr::new());
    let queue = crate::PopupCommandQueue::new();
    let document = Arc::new(Document::parse("# Title\n\na👩‍💻 bold"));

    let mut widget = Markdown::with_overlays(
        document.clone(),
        MarkdownImageHandle::default(),
        Appearance::Dark.markdown_style(),
        &queue.producer(),
        LABELS,
        crate::RichClipboard::default(),
        |_, _| (),
    );

    let bounds = Rect::from_wh(400.0, 200.0);
    widget.layout(&fonts, bounds).unwrap();
    let mut builder = AccessibilityBuilder::new("fixture", bounds);
    let mut nodes = Vec::new();
    widget.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    let (tree, paths) = builder.finish(nodes).into_parts();
    let (document_id, document_node) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some(LABELS.document))
        .unwrap();
    assert!(document_node.is_read_only());
    assert!(!document_node.supports_action(Action::SetValue));
    let (text_id, _) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::TextRun && node.value() == Some("a👩‍💻 bold"))
        .unwrap();

    let request = ActionRequest {
        action: Action::SetTextSelection,
        target_tree: TreeId::ROOT,
        target_node: *document_id,
        data: Some(ActionData::SetTextSelection(TextSelection {
            anchor: TextPosition {
                node: *text_id,
                character_index: 1,
            },
            focus: TextPosition {
                node: *text_id,
                character_index: 2,
            },
        })),
    };

    assert!(
        widget
            .handle_accessibility_action(&paths[document_id], &request)
            .needs_redraw
    );

    assert_eq!(
        widget.selection.view.selection.get().anchor,
        Position {
            block: 1,
            offset: 1
        }
    );

    assert_eq!(
        widget
            .selection
            .index
            .fragment(&document, widget.selection.view.selection.get())
            .plain,
        "👩‍💻"
    );
}

#[test]
fn selection_across_link_and_image_uses_the_document_offsets() {
    use accesskit::{ActionData, TextPosition, TextSelection};

    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(400.0, 200.0);
    let document = Arc::new(Document::parse(
        "- ![picture](icon.png) [**bold** link](https://example.org/) end",
    ));
    let mut widget = Markdown::with_overlays(
        document.clone(),
        MarkdownImageHandle::default(),
        Appearance::Dark.markdown_style(),
        &crate::PopupCommandQueue::new().producer(),
        LABELS,
        RichClipboard::default(),
        |_, _| (),
    );
    widget.layout(&fonts, bounds).unwrap();
    let publish = |widget: &Markdown<()>| {
        let mut builder = AccessibilityBuilder::new("fixture", bounds);
        let mut nodes = Vec::new();
        widget.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
        builder.finish(nodes).into_parts()
    };
    let (tree, paths) = publish(&widget);
    let run = |value| {
        tree.nodes
            .iter()
            .find(|(_, n)| n.role() == Role::TextRun && n.value() == Some(value))
            .unwrap()
            .0
    };
    let (doc, _) = tree
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some(LABELS.document))
        .unwrap();
    // Select backwards, starting in the trailing text and ending inside the
    // link. The list marker and the spelled-out image alt are display content.
    let selection = TextSelection {
        anchor: TextPosition {
            node: run(" end"),
            character_index: 2,
        },
        focus: TextPosition {
            node: run("bold link"),
            character_index: 1,
        },
    };
    let request = ActionRequest {
        action: Action::SetTextSelection,
        target_tree: TreeId::ROOT,
        target_node: *doc,
        data: Some(ActionData::SetTextSelection(selection)),
    };
    widget.handle_accessibility_action(&paths[doc], &request);
    assert_eq!(
        widget
            .selection
            .index
            .fragment(&document, widget.selection.view.selection.get())
            .plain,
        "old link e"
    );
    let updated = publish(&widget).0;
    assert_eq!(
        updated
            .nodes
            .iter()
            .find(|(id, _)| id == doc)
            .unwrap()
            .1
            .text_selection(),
        Some(&selection)
    );
}
