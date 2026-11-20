//! Unicode range and rich-fragment contracts, without a clipboard or renderer.

use super::*;

#[test]
fn unicode_selection_exports_only_the_selected_formatted_content() {
    let document = Document::parse(
        "# Heading\n\nplain **bold 🏁** and *italic* [guide](https://example.org/)",
    );
    let index = Index::new(&document);

    let fragment = index.fragment(
        &document,
        Selection {
            anchor: Position {
                block: 1,
                offset: 6,
            },
            focus: index.end(),
        },
    );

    assert_eq!(fragment.plain, "bold 🏁 and italic guide");
    assert!(fragment.html.contains("<strong>bold 🏁</strong>"));
    assert!(fragment.html.contains("<em>italic</em>"));

    assert!(
        fragment
            .html
            .contains("<a href=\"https://example.org/\">guide</a>")
    );

    assert!(!fragment.html.contains("Heading"));
}

#[test]
fn copied_html_is_inert_and_cannot_export_filesystem_image_references() {
    let document = Document::parse(
        "<script>alert(1)</script>\n\n![private](file:///P:/private.png)\n\n`<b>literal</b>`",
    );
    let index = Index::new(&document);

    let fragment = index.fragment(
        &document,
        Selection {
            anchor: Position::default(),
            focus: index.end(),
        },
    );

    assert!(!fragment.html.contains("<script>"));
    assert!(fragment.html.contains("&lt;script&gt;"));
    assert!(!fragment.html.contains("file:"));
    assert!(fragment.plain.contains("private"));

    assert!(
        fragment
            .html
            .contains("<code>&lt;b&gt;literal&lt;/b&gt;</code>")
    );
}

#[test]
fn structural_formats_survive_select_all_with_a_plain_text_fallback() {
    let document = Document::parse(
        "# Heading\n\n- **first**\n- second\n\n> quote\n\n| A | B |\n| - | - |\n| C | D |\n\n```text\ncode\n```",
    );
    let index = Index::new(&document);

    let fragment = index.fragment(
        &document,
        Selection {
            anchor: Position::default(),
            focus: index.end(),
        },
    );

    for tag in [
        "<h1>Heading</h1>",
        "<ul><li>",
        "<strong>first</strong>",
        "<blockquote>",
        "<table><tr><th>",
        "<td>C</td>",
        "<pre><code>",
    ] {
        assert!(
            fragment.html.contains(tag),
            "missing {tag} in {}",
            fragment.html
        );
    }

    assert!(fragment.plain.contains("• first\n• second"));
    assert!(fragment.plain.contains("A\tB\nC\tD"));
}

#[test]
fn movement_uses_graphemes_and_images_are_atomic_selection_objects() {
    let document = Document::parse("a👩‍💻![alt](https://example.org/image.png)z\n\nnext");
    let index = Index::new(&document);
    let after_a = index.step(Position::default(), false);
    let after_emoji = index.step(after_a, false);
    let after_image = index.step(after_emoji, false);
    assert_eq!(after_a.offset, 1);
    assert_eq!(&index.body(0)[after_a.offset..after_emoji.offset], "👩‍💻");

    assert_eq!(
        &index.body(0)[after_emoji.offset..after_image.offset],
        OBJECT
    );

    let fragment = index.fragment(
        &document,
        Selection {
            anchor: after_emoji,
            focus: after_image,
        },
    );

    assert_eq!(fragment.plain, "alt");

    assert!(
        fragment
            .html
            .contains("<img src=\"https://example.org/image.png\" alt=\"alt\">")
    );

    assert_eq!(
        index
            .step(
                Position {
                    block: 1,
                    offset: 0
                },
                true
            )
            .block,
        0
    );
}

#[track_caller]
fn assert_balanced(html: &str) {
    let mut stack = Vec::new();

    for part in html.split('<').skip(1) {
        let tag = part.split('>').next().unwrap();

        if let Some(closing) = tag.strip_prefix('/') {
            assert_eq!(stack.pop(), Some(closing), "unbalanced copied HTML");
        } else {
            let name = tag.split_whitespace().next().unwrap();

            if !matches!(name, "br" | "hr" | "img") {
                stack.push(name);
            }
        }
    }

    assert!(stack.is_empty());
}

#[test]
fn partial_nested_lists_quotes_and_adjacent_tables_export_balanced_fragments() {
    let document = Document::parse(
        "7. outer\n   - nested\n\n     > quoted\n\n8. next\n\n| A |\n| - |\n| B |\n\n| C |\n| - |\n| D |",
    );
    let index = Index::new(&document);

    for block in 0..document.blocks.len() {
        let fragment = index.fragment(
            &document,
            Selection {
                anchor: Position { block, offset: 0 },
                focus: index.end(),
            },
        );

        assert_balanced(&fragment.html);
    }
}

#[test]
fn reverse_and_partial_unicode_ranges_preserve_only_selected_span_text() {
    let document = Document::parse("before **café 👩‍💻 after**");
    let index = Index::new(&document);

    let start = Position {
        block: 0,
        offset: "before ca".len(),
    };

    let end = Position {
        block: 0,
        offset: "before café 👩‍💻".len(),
    };

    let fragment = index.fragment(
        &document,
        Selection {
            anchor: end,
            focus: start,
        },
    );

    assert_eq!(fragment.plain, "fé 👩‍💻");
    assert_eq!(fragment.html, "<p><strong>fé 👩‍💻</strong></p>");
}

#[test]
fn a_selection_ending_at_a_list_start_does_not_copy_its_unselected_marker() {
    let document = Document::parse("before\n\n- item");
    let index = Index::new(&document);

    let fragment = index.fragment(
        &document,
        Selection {
            anchor: Position::default(),
            focus: Position {
                block: 1,
                offset: 0,
            },
        },
    );

    assert_eq!(fragment.plain, "before");
    assert_eq!(fragment.html, "<p>before</p>");
}

#[test]
fn selecting_through_document_end_includes_trailing_empty_structure() {
    for (source, plain, html) in [
        ("text\n\n---", "text\n\n---", "<hr>"),
        ("- a\n-", "• a\n• ", "<li><p></p></li>"),
    ] {
        let document = Document::parse(source);
        let index = Index::new(&document);

        let fragment = index.fragment(
            &document,
            Selection {
                anchor: Position::default(),
                focus: index.end(),
            },
        );

        assert_eq!(fragment.plain, plain);
        assert!(fragment.html.contains(html));
    }
}

#[test]
fn selected_empty_list_items_between_text_blocks_keep_their_structure() {
    let document = Document::parse("before\n\n-\n\n- after");
    let index = Index::new(&document);

    let fragment = index.fragment(
        &document,
        Selection {
            anchor: Position::default(),
            focus: index.end(),
        },
    );

    assert!(fragment.plain.contains("• \n• after"));
    assert_eq!(fragment.html.matches("<li>").count(), 2);
}

#[test]
fn word_steps_follow_the_policy_and_stop_at_block_edges() {
    let document = Document::parse("**hel**lo world\n\nnext");
    let index = Index::new(&document);
    let at = |block, offset| Position { block, offset };

    for (skip_spaces_forward, after_hello) in [(true, 6), (false, 5)] {
        let policy = Policy {
            skip_spaces_forward,
            select_trailing_spaces: false,
            extend_across_anchor: true,
        };

        // Formatting inside a word does not split it.
        assert_eq!(index.step_word(at(0, 0), false, policy), at(0, after_hello));
        assert_eq!(index.step_word(at(0, 11), false, policy), at(1, 0));
    }

    let policy = Policy {
        skip_spaces_forward: false,
        select_trailing_spaces: false,
        extend_across_anchor: true,
    };
    assert_eq!(index.step_word(at(0, 11), true, policy), at(0, 6));
    assert_eq!(index.step_word(at(1, 0), true, policy), at(0, 11));
}

#[test]
fn an_empty_document_has_no_words_to_move_or_select() {
    let document = Document::parse("");
    assert!(
        document.blocks.is_empty(),
        "the case needs a document without blocks"
    );
    let index = Index::new(&document);
    let policy = Policy {
        skip_spaces_forward: true,
        select_trailing_spaces: true,
        extend_across_anchor: true,
    };
    let start = Position::default();

    for backwards in [false, true] {
        assert_eq!(index.step_word(start, backwards, policy), start);
    }

    let clicked = index.word_selection_at(start, policy);
    assert_eq!(clicked.unit, start..start);
    assert_eq!(clicked.click_end, start);
    assert_eq!(index.word_unit_at(start), start..start);
}

#[test]
fn a_word_step_from_beyond_the_last_block_moves_from_its_clamped_position() {
    let document = Document::parse("one two");
    let index = Index::new(&document);
    let policy = Policy {
        skip_spaces_forward: true,
        select_trailing_spaces: true,
        extend_across_anchor: true,
    };
    let beyond = Position {
        block: 1,
        offset: 5,
    };

    for backwards in [false, true] {
        assert_eq!(
            index.step_word(beyond, backwards, policy),
            index.step_word(index.clamp(beyond), backwards, policy),
            "backwards: {backwards}"
        );
    }
}
