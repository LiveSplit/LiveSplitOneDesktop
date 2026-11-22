//! Backspace extents for single code points and the sequences that go whole,
//! following the cases of Blink's `backspace_state_machine_test.cc` and its
//! web platform tests. Each case lists the text before the caret (at its end)
//! and what remains after one Backspace. The adapted cases are copyright 2016
//! The Chromium Authors and used under Chromium's BSD-style license.

use crate::text::editor::field::editing::portable::backspace::backspace_start;

#[track_caller]
fn assert_backspace(cases: &[(&str, &str)]) {
    for &(text, remaining) in cases {
        let start = backspace_start(text, text.len());
        assert_eq!(&text[..start], remaining, "Backspace after {text:?}");
    }
}

#[test]
fn nothing_precedes_the_start_of_the_text() {
    assert_eq!(backspace_start("abc", 0), 0);
    assert_eq!(backspace_start("", 0), 0);
}

#[test]
fn plain_characters_go_one_code_point_at_a_time() {
    assert_backspace(&[
        ("ab", "a"),
        ("a😀", "a"),
        ("a中", "a"),
        ("a\u{10000}", "a"),
        // A precomposed character is one code point.
        ("é", ""),
        ("각", ""),
    ]);
}

#[test]
fn marks_peel_off_their_base_one_at_a_time() {
    assert_backspace(&[
        // Decomposed accents, including several on one base.
        ("e\u{301}", "e"),
        ("a\u{301}\u{323}", "a\u{301}"),
        // Thai, Devanagari and conjoining Hangul jamo.
        ("ที่", "ที"),
        ("क्षि", "क्ष"),
        ("\u{1100}\u{1161}\u{11A8}", "\u{1100}\u{1161}"),
        // A dangling joiner goes alone.
        ("a\u{200D}", "a"),
    ]);
}

#[test]
fn crlf_is_one_line_break() {
    assert_backspace(&[("a\r\n", "a"), ("a\n", "a"), ("a\r", "a"), ("\n\n", "\n")]);
}

#[test]
fn keycaps_go_whole() {
    assert_backspace(&[
        ("a1\u{20E3}", "a"),
        ("a1\u{FE0F}\u{20E3}", "a"),
        ("a#\u{20E3}", "a"),
        // A keycap without a valid base goes alone.
        ("ab\u{20E3}", "ab"),
        ("a\u{FE0F}\u{20E3}", "a\u{FE0F}"),
    ]);
}

#[test]
fn emoji_with_modifiers_and_variation_selectors_go_whole() {
    assert_backspace(&[
        // Skin tone on a modifier base, with and without a selector.
        ("a👍🏽", "a"),
        ("a👍\u{FE0F}🏽", "a"),
        // A skin tone on something else goes alone.
        ("a🏽", "a"),
        ("ab🏽", "ab"),
        // Emoji and text presentation selectors.
        ("a❤\u{FE0F}", "a"),
        ("a\u{2614}\u{FE0E}", "a"),
        ("a\u{FE0F}", ""),
        // A selector after a mark leaves the mark.
        ("e\u{301}\u{FE0F}", "e\u{301}"),
    ]);
}

#[test]
fn zwj_sequences_go_whole() {
    assert_backspace(&[
        ("a👩\u{200D}💻", "a"),
        ("a👨\u{200D}👩\u{200D}👧\u{200D}👦", "a"),
        ("a👩🏽\u{200D}💻", "a"),
        ("a🏳\u{FE0F}\u{200D}🌈", "a"),
        // A joiner without an emoji before it keeps the base text.
        ("a\u{200D}💻", "a\u{200D}"),
    ]);
}

#[test]
fn regional_indicators_pair_up_from_the_start_of_their_run() {
    const R: &str = "\u{1F1EF}";
    const P: &str = "\u{1F1F5}";

    assert_backspace(&[
        // One indicator alone, a flag, and an odd third.
        (&format!("a{R}"), "a"),
        (&format!("a{R}{P}"), "a"),
        (&format!("a{R}{P}{R}"), &format!("a{R}{P}")),
        (&format!("a{R}{P}{R}{P}"), &format!("a{R}{P}")),
    ]);
}

#[test]
fn tag_sequences_go_whole() {
    // England's flag: black flag, tags "gbeng", cancel tag.
    let england = "🏴\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}";

    assert_backspace(&[
        (&format!("a{england}"), "a"),
        // A cancel tag without tags goes alone.
        ("ab\u{E007F}", "ab"),
        // A tag sequence's base ends it: a ZWJ before belongs elsewhere.
        (&format!("👩\u{200D}{england}"), "👩\u{200D}"),
        // A base with a skin tone or a presentation selector ends it too.
        ("👩\u{200D}👍🏽\u{E0061}\u{E007F}", "👩\u{200D}"),
        ("👩\u{200D}🏴\u{FE0F}\u{E0061}\u{E007F}", "👩\u{200D}"),
        // Only tag digits and lowercase tag letters form a sequence; after
        // others the cancel tag goes alone, as in Blink.
        ("🏴\u{E0020}\u{E007F}", "🏴\u{E0020}"),
        ("🏴\u{E0041}\u{E007F}", "🏴\u{E0041}"),
        ("🏴\u{E0031}\u{E007F}", ""),
    ]);
}

#[test]
fn deletion_stops_at_the_caret_inside_the_text() {
    let text = "e\u{301}x";
    assert_eq!(backspace_start(text, 3), 1);
    assert_eq!(backspace_start(text, 1), 0);
}
