//! Windowless paragraph shaping, hover and asset lifetime regressions.

use crate::{
    PopupCommandQueue, appearance::theme::Appearance, graphics::text::FontMgr,
    widgets::content::markdown::paragraph::*,
};

#[test]
fn stationary_pointer_after_scroll_can_arm_only_the_current_image_title() {
    let fonts = FontContext::new(FontMgr::new());
    let popups = PopupCommandQueue::new();
    let document = Arc::new(Document::parse("![a](a \"title A\")\n![b](b \"title B\")"));

    let mut widget = ParagraphView::new(
        document,
        0,
        MarkdownImageHandle::default(),
        Appearance::Dark.markdown_style(),
        &popups.producer(),
        &mut |_, _| (),
    );

    let bounds = Rect::from_wh(200.0, 200.0);
    widget.layout(&fonts, bounds).unwrap();
    let shape = &widget.cache.as_ref().unwrap().shape;
    let point = shape.pictures[0].rect.center();
    let scroll = shape.pictures[1].rect.center_y() - point.y;
    widget.handle_event(Event::PointerPosition { position: point });
    assert_eq!(widget.tooltip.text, "title A");
    assert!(widget.frame_request().deadline.is_some());

    widget
        .layout(&fonts, bounds.with_offset((0.0, -scroll)))
        .unwrap();
    widget.handle_event(Event::PointerPosition { position: point });
    assert_eq!(widget.tooltip.text, "title B");
    assert!(widget.frame_request().deadline.is_some());

    widget
        .layout(&fonts, bounds.with_offset((0.0, -500.0)))
        .unwrap();
    widget.handle_event(Event::PointerPosition { position: point });
    assert!(widget.tooltip.text.is_empty());
    assert!(widget.frame_request().deadline.is_none());
}

#[test]
fn measurement_probes_do_not_cancel_help_for_unchanged_final_geometry() {
    let fonts = FontContext::new(FontMgr::new());
    let popups = PopupCommandQueue::new();
    let document = Arc::new(Document::parse("[Guide](https://example.org/guide)"));

    let mut widget = ParagraphView::new(
        document,
        0,
        MarkdownImageHandle::default(),
        Appearance::Dark.markdown_style(),
        &popups.producer(),
        &mut |_, _| (),
    );

    let bounds = Rect::from_wh(200.0, 40.0);
    widget.layout(&fonts, bounds).unwrap();
    let position = widget.cache.as_ref().unwrap().shape.links[0][0].center();
    widget.handle_event(Event::PointerPosition { position });
    widget.measure(&fonts, bounds.width()).unwrap();
    let deadline = widget.frame_request().deadline.unwrap();

    // Flex layout can probe min-content and full-width sizes before choosing
    // the same final cell width. Those temporary shapes do not move help.
    for width in [0.0, 400.0, bounds.width()] {
        widget.measure(&fonts, width).unwrap();
    }

    widget.layout(&fonts, bounds).unwrap();
    assert_eq!(widget.frame_request().deadline, Some(deadline));
    widget
        .layout(
            &fonts,
            Rect::from_xywh(10.0, 0.0, bounds.width(), bounds.height()),
        )
        .unwrap();
    assert!(widget.frame_request().deadline.is_none());
}

#[test]
fn hover_underlines_change_paint_without_reshaping_and_skip_linked_images() {
    use crate::graphics::{Color, surfaces};

    let fonts = FontContext::new(FontMgr::new());
    let popups = PopupCommandQueue::new();
    let mut document = Document::parse(
        "[Hover **this**](https://example.org/) [![](image.png)](https://example.org/image)",
    );
    document.resolve_urls("https://example.org/");

    let mut widget = ParagraphView::new(
        Arc::new(document),
        0,
        MarkdownImageHandle::default(),
        Appearance::Dark.markdown_style(),
        &popups.producer(),
        &mut |_, _| (),
    );

    widget.layout(&fonts, Rect::from_wh(300.0, 100.0)).unwrap();
    assert!(!widget.cache.as_ref().unwrap().shape.link_text[0].is_empty());
    assert!(widget.cache.as_ref().unwrap().shape.link_text[1].is_empty());
    let position = widget.cache.as_ref().unwrap().shape.links[0][0].center();
    let mut surface = surfaces::raster_n32_premul((300, 100)).unwrap();

    surface.canvas().clear(Color::TRANSPARENT);
    widget.draw(surface.canvas(), &fonts, false).unwrap();
    let idle = surface.image_snapshot().encode_png().unwrap();
    widget.handle_event(Event::PointerPosition { position });
    surface.canvas().clear(Color::TRANSPARENT);
    widget.draw(surface.canvas(), &fonts, false).unwrap();
    let hovered = surface.image_snapshot().encode_png().unwrap();
    assert_ne!(idle, hovered);

    widget.handle_event(Event::CursorLeft);
    surface.canvas().clear(Color::TRANSPARENT);
    widget.draw(surface.canvas(), &fonts, false).unwrap();
    let restored = surface.image_snapshot().encode_png().unwrap();
    assert_eq!(idle, restored);
    assert_eq!(widget.shapes, 1);
}

#[test]
fn emotes_keep_natural_web_dimensions_and_shrink_to_available_width() {
    use crate::graphics::surfaces;

    let fonts = FontContext::new(FontMgr::new());
    let popups = PopupCommandQueue::new();
    let mut document = Document::parse("![emote](https://example.org/emote.png)");

    if let Content::Image { inline, .. } = &mut document.blocks[0].spans[0].content {
        *inline = true;
    }

    // Twitch's 1x Kappa asset is 25 by 28 pixels. These intrinsic dimensions
    // should survive even though the body font is only 14 logical pixels.
    let mut surface = surfaces::raster_n32_premul((25, 28)).unwrap();
    let handle = MarkdownImageHandle::default();
    handle.replace(Arc::new(MarkdownImages::from([(
        "https://example.org/emote.png".into(),
        surface.image_snapshot(),
    )])));

    let mut widget = ParagraphView::new(
        Arc::new(document),
        0,
        handle,
        Appearance::Dark.markdown_style(),
        &popups.producer(),
        &mut |_, _| (),
    );

    widget.layout(&fonts, Rect::from_wh(100.0, 100.0)).unwrap();
    let picture = &widget.cache.as_ref().unwrap().shape.pictures[0];
    assert_eq!(picture.rect.width(), 25.0);
    assert_eq!(picture.rect.height(), 28.0);
    assert!(
        widget.interactions.hints.is_empty(),
        "alt text is not an implicit title"
    );

    // The host reserves the link-focus gutter in addition to this narrow image
    // content width; the image still shrinks proportionally to the usable width.
    let insets = widget.insets();
    widget
        .layout(
            &fonts,
            Rect::from_wh(12.5 + insets.left + insets.right, 100.0),
        )
        .unwrap();
    let picture = &widget.cache.as_ref().unwrap().shape.pictures[0];
    assert_eq!(picture.rect.width(), 12.5);
    assert_eq!(picture.rect.height(), 14.0);
}

#[test]
fn hover_targets_follow_wrapped_fragments_and_images_without_idle_rearming() {
    let fonts = FontContext::new(FontMgr::new());
    let popups = PopupCommandQueue::new();
    let mut document = Document::parse(
        "[A link with enough words to wrap over several lines](https://example.org/) ![image alt](missing \"image title\")",
    );
    document.resolve_urls("https://example.org/");

    let mut widget = ParagraphView::new(
        Arc::new(document),
        0,
        MarkdownImageHandle::default(),
        Appearance::Dark.markdown_style(),
        &popups.producer(),
        &mut |_, _| (),
    );

    widget.layout(&fonts, Rect::from_wh(120.0, 500.0)).unwrap();
    let fragments = widget.cache.as_ref().unwrap().shape.hints[0].clone();
    assert!(fragments.len() > 1);

    for fragment in fragments {
        widget.handle_event(Event::PointerPosition {
            position: fragment.center(),
        });
        widget.measure(&fonts, 120.0).unwrap();
        assert_eq!(widget.tooltip.text, "https://example.org/");
        assert!(widget.frame_request().deadline.is_some());
    }

    let image = widget.cache.as_ref().unwrap().shape.pictures[0].rect;
    widget.handle_event(Event::PointerPosition {
        position: image.center(),
    });
    widget.measure(&fonts, 120.0).unwrap();
    assert_eq!(widget.tooltip.text, "image title");
    assert!(widget.frame_request().deadline.is_some());
    let shapes = widget.shapes;
    widget.handle_event(Event::PointerPosition {
        position: Point::new(500.0, 500.0),
    });
    assert!(widget.frame_request().deadline.is_none());
    widget.handle_event(Event::CursorLeft);
    assert!(widget.frame_request().deadline.is_none());
    assert_eq!(widget.shapes, shapes);
}

#[test]
fn list_text_and_markers_have_independent_wrapping_geometry() {
    let fonts = FontContext::new(FontMgr::new());
    let popups = PopupCommandQueue::new();
    let document = Arc::new(Document::parse(
        "- a long list item that wraps several times\n  - nested\n-",
    ));
    let style = Appearance::Dark.markdown_style();

    let mut outer = ParagraphView::new(
        document.clone(),
        0,
        MarkdownImageHandle::default(),
        style.clone(),
        &popups.producer(),
        &mut |_, _| (),
    );

    outer.layout(&fonts, Rect::from_wh(140.0, 500.0)).unwrap();
    assert_eq!(
        outer.insets().left,
        style.list_indent + style.link.padding_x
    );
    let shape = &outer.cache.as_ref().unwrap().shape;
    assert!(shape.marker.is_some());
    assert!(shape.paragraph.line_number() > 1);
    assert!(outer.interactions.text.starts_with("• a long"));

    let mut nested = ParagraphView::new(
        document.clone(),
        1,
        MarkdownImageHandle::default(),
        style.clone(),
        &popups.producer(),
        &mut |_, _| (),
    );

    assert_eq!(
        nested.insets().left,
        style.list_indent * 2.0 + style.link.padding_x
    );
    assert!(nested.measure(&fonts, 140.0).unwrap().height > 0.0);

    let mut empty = ParagraphView::new(
        document,
        2,
        MarkdownImageHandle::default(),
        style,
        &popups.producer(),
        &mut |_, _| (),
    );

    assert!(empty.measure(&fonts, 140.0).unwrap().height > 0.0);
}

#[test]
fn list_gutter_keeps_both_ordinary_and_oversized_markers_inside_the_block() {
    let fonts = FontContext::new(FontMgr::new());
    let popups = PopupCommandQueue::new();
    let style = Appearance::Dark.markdown_style();

    for markdown in ["- Item", "10. Item", "99. Item", "1234. Item", "1234. שלום"] {
        let mut paragraph = ParagraphView::new(
            Arc::new(Document::parse(markdown)),
            0,
            MarkdownImageHandle::default(),
            style.clone(),
            &popups.producer(),
            &mut |_, _| (),
        );

        paragraph
            .layout(&fonts, Rect::from_wh(140.0, 100.0))
            .unwrap();
        let marker = paragraph
            .cache
            .as_ref()
            .unwrap()
            .shape
            .marker
            .as_ref()
            .unwrap();

        let insets = paragraph.insets();
        let leading = match paragraph.direction() {
            TextDirection::LTR => insets.left,
            TextDirection::RTL => insets.right,
        };
        // Size the gutter from the actual marker, on the paragraph's reading edge.
        assert!(
            marker.longest_line() + style.marker_gap <= leading,
            "marker exceeds the list gutter: {markdown}"
        );
    }
}

#[test]
fn images_shrunk_to_the_text_width_average_their_detail() {
    use crate::graphics::canvas::tests::{
        AVERAGE_TOLERANCE, AVERAGED_GRAY, REDUCED_SIZE, drawn_gray, stripes,
    };

    let fonts = FontContext::new(FontMgr::new());
    let popups = PopupCommandQueue::new();
    let document = Document::parse("![stripes](https://example.org/stripes.png)");
    let handle = MarkdownImageHandle::default();
    handle.replace(Arc::new(MarkdownImages::from([(
        "https://example.org/stripes.png".into(),
        stripes(),
    )])));

    let mut widget = ParagraphView::new(
        Arc::new(document),
        0,
        handle,
        Appearance::Dark.markdown_style(),
        &popups.producer(),
        &mut |_, _| (),
    );

    // Leave the text exactly the reduced surface's width, so the image is
    // shrunk to an eighth of its size.
    let insets = widget.insets();
    let size = REDUCED_SIZE as f32;
    widget
        .layout(
            &fonts,
            Rect::from_wh(size + insets.left + insets.right, 4.0 * size),
        )
        .unwrap();
    let picture = widget.cache.as_ref().unwrap().shape.pictures[0].rect;
    assert_eq!(picture.width(), size);

    let gray = drawn_gray(|canvas, _| {
        // Move the picture onto the surface's origin.
        canvas.translate((-(insets.left + picture.left), -(insets.top + picture.top)));
        widget.draw(canvas, &fonts, false).unwrap();
    });

    assert!(
        (gray - AVERAGED_GRAY).abs() <= AVERAGE_TOLERANCE,
        "the image reduced to gray {gray}, not about {AVERAGED_GRAY}"
    );
}
