//! Hermetic structure, formatting and safe URL-resolution regressions.

use super::*;
use std::assert_matches;

fn text(document: &Document) -> String {
    document
        .blocks
        .iter()
        .flat_map(|block| &block.spans)
        .map(|span| match &span.content {
            Content::Text(text) => text.as_str(),
            Content::Image { alt, .. } => alt.as_str(),
        })
        .collect()
}

#[test]
fn markdown_keeps_nested_formatting_structure_and_literal_html() {
    let document = Document::parse(
        "# Heading\n\n**bold *both*** and ~~old~~ `code`\nnext\n\n> quote\n\n1. first\n2. second\n\n<script>alert(1)</script>",
    );
    assert_eq!(document.blocks[0].kind, Kind::Heading(1));

    assert!(
        document
            .blocks
            .iter()
            .flat_map(|block| &block.spans)
            .any(|span| span.format.bold && span.format.italic)
    );

    assert!(
        document
            .blocks
            .iter()
            .flat_map(|block| &block.spans)
            .any(|span| span.format.strike)
    );

    assert!(
        document
            .blocks
            .iter()
            .flat_map(|block| &block.spans)
            .any(|span| span.format.code)
    );

    assert!(document.blocks.iter().any(|block| block.quote_depth == 1));
    let text = text(&document);
    assert!(text.contains("\nnext") && text.contains("first") && text.contains("second"));

    assert!(
        document
            .blocks
            .iter()
            .any(|block| block.marker.as_deref() == Some("1."))
    );

    assert!(
        document
            .blocks
            .iter()
            .any(|block| block.marker.as_deref() == Some("2."))
    );

    assert!(text.contains("<script>alert(1)</script>"));
}

#[test]
fn references_resolve_against_the_document_without_executable_targets() {
    let mut document = Document::parse(
        "[guide](/guide) ![flag](/images/flags/de.png) [bad](javascript:alert) ![bad](file:///image)",
    );
    document.resolve_urls("https://www.speedrun.com/game");

    assert!(
        document
            .blocks
            .iter()
            .flat_map(|block| &block.spans)
            .any(|span| span.format.link.as_deref() == Some("https://www.speedrun.com/guide"))
    );

    assert_eq!(
        document.images().collect::<Vec<_>>(),
        ["https://www.speedrun.com/images/flags/de.png"]
    );

    assert!(
        document
            .blocks
            .iter()
            .flat_map(|block| &block.spans)
            .all(|span| span
                .format
                .link
                .as_ref()
                .is_none_or(|target| target.starts_with("https://")))
    );
}

#[test]
fn tables_and_code_blocks_keep_structure_and_images_keep_alternative_text() {
    let document = Document::parse(
        "| A | B |\n| - | - |\n| 1 | 2 |\n\n```text\none\ntwo\n```\n\n![alt](https://example.org/image.png)",
    );

    assert_eq!(
        document
            .blocks
            .iter()
            .filter(|block| matches!(block.kind, Kind::TableCell { .. }))
            .count(),
        4
    );

    assert!(document.blocks.iter().any(|block| block.kind == Kind::Code));
    assert!(text(&document).contains("one\ntwo") && text(&document).contains("alt"));
}

#[test]
fn bare_web_urls_keep_punctuation_outside_the_link_and_code_stays_literal() {
    let mut document = Document::parse(
        "See www.example.org/guide, or https://example.org/page. `https://example.org/code`",
    );
    document.resolve_urls("https://www.speedrun.com/");
    let targets = document
        .blocks
        .iter()
        .flat_map(|block| &block.spans)
        .filter_map(|span| span.format.link.as_deref())
        .collect::<Vec<_>>();

    assert_eq!(
        targets,
        ["https://www.example.org/guide", "https://example.org/page"]
    );

    assert!(text(&document).contains("guide, or"));
}

#[test]
fn list_markers_are_separate_from_wrapping_text_and_follow_content_depth() {
    let document = Document::parse(
        "7. first\n8. second\n   - nested\n     - deeper\n\n- loose\n\n  continuation\n\n- ![only image](image.png)\n-\n- final",
    );
    let first = &document.blocks[0];
    assert_eq!((first.indent, first.marker.as_deref()), (1, Some("7.")));

    assert_eq!(
        text(&Document {
            blocks: vec![first.clone()]
        }),
        "first"
    );

    assert!(
        document
            .blocks
            .iter()
            .any(|block| block.indent == 3 && block.marker.as_deref() == Some("•"))
    );

    assert!(document.blocks.iter().any(|block| block.indent == 1
        && block.marker.is_none()
        && block.spans.iter().any(
            |span| matches!(&span.content, Content::Text(text) if text.contains("continuation"))
        )));
    assert!(document.blocks.iter().any(|block| block.marker.is_some()
        && matches!(
            block.spans.first().map(|span| &span.content),
            Some(Content::Image { .. })
        )));

    assert!(
        document
            .blocks
            .iter()
            .any(|block| block.marker.is_some() && block.spans.is_empty())
    );
}

#[test]
fn image_and_link_titles_survive_nested_alt_text_and_url_resolution() {
    let mut document = Document::parse(
        "[![outer ![inner](inner.png) alt](outer.png \"image title\")](guide \"link title\")",
    );
    document.resolve_urls("https://example.org/");
    let span = &document.blocks[0].spans[0];

    assert_eq!(
        span.format.link.as_deref(),
        Some("https://example.org/guide")
    );

    assert_eq!(span.format.link_title.as_deref(), Some("link title"));

    assert_matches!(&span.content, Content::Image { source, alt, title, .. }
        if source == "https://example.org/outer.png"
            && alt == "outer inner alt"
            && title.as_deref() == Some("image title")
    );

    assert_eq!(document.images().count(), 1);
}

#[test]
fn remote_markdown_rejects_file_drive_unc_and_executable_image_targets() {
    for target in [
        "file:///P:/private/image.png",
        "FILE://server/share/image.png",
        "P:/private/image.png",
        r"P:\private\image.png",
        r"\\server\share\image.png",
        r"\\?\P:\private\image.png",
        "data:image/png;base64,AA==",
        "javascript:alert",
    ] {
        // Direct model construction also exercises hostile references without
        // relying on Markdown escaping to strip backslashes first.
        let mut document = Document {
            blocks: vec![Block {
                spans: vec![Span {
                    content: Content::Image {
                        source: target.into(),
                        alt: "fallback".into(),
                        title: None,
                        inline: false,
                    },
                    format: Format {
                        link: Some(target.into()),
                        ..Format::default()
                    },
                }],
                ..Block::default()
            }],
        };

        document.resolve_urls("https://www.speedrun.com/");
        assert_eq!(document.images().count(), 0, "{target}");

        assert!(
            document.blocks[0].spans[0].format.link.is_none(),
            "{target}"
        );

        assert_eq!(text(&document), "fallback");
    }
}

#[test]
fn web_origins_resolve_relative_assets_without_a_local_file_mode() {
    let mut document =
        Document::parse("![flag](/images/flags/de.png) ![illustration](assets/illustration.png)");
    document.resolve_urls("https://www.speedrun.com/");

    assert_eq!(
        document.images().collect::<Vec<_>>(),
        [
            "https://www.speedrun.com/images/flags/de.png",
            "https://www.speedrun.com/assets/illustration.png",
        ]
    );

    let mut local_origin = Document::parse("![private](secret.png)");
    local_origin.resolve_urls("file:///P:/private/");
    assert_eq!(local_origin.images().count(), 0);
}

#[test]
fn empty_structural_blocks_do_not_style_the_following_tight_list() {
    for prefix in ["#\n", "```\n```\n"] {
        let document = Document::parse(&format!("{prefix}- item"));

        assert_eq!(document.blocks.len(), 1);
        assert_eq!(document.blocks[0].kind, Kind::Paragraph);
        assert_eq!(document.blocks[0].marker.as_deref(), Some("•"));

        assert!(
            document.blocks[0]
                .spans
                .iter()
                .all(|span| !span.format.code)
        );
    }
}
