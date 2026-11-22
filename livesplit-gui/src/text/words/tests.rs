//! Word movement and selection over ICU4X's segmentation. Cases mirror
//! Blink's `visible_units_word_test.cc` (with HTML whitespace collapsing
//! applied by hand); `|` marks the caret. The adapted cases are copyright 2017
//! The Chromium Authors and used under Chromium's BSD-style license.

use crate::text::words::{Policy, Words};

const WINDOWS: Policy = Policy {
    skip_spaces_forward: true,
    select_trailing_spaces: true,
    extend_across_anchor: true,
};

const UNIX: Policy = Policy {
    skip_spaces_forward: false,
    select_trailing_spaces: false,
    extend_across_anchor: true,
};

const MAC: Policy = Policy {
    skip_spaces_forward: false,
    select_trailing_spaces: false,
    extend_across_anchor: false,
};

#[track_caller]
fn caret(marked: &str) -> (String, usize) {
    let offset = marked.find('|').expect("the case marks its caret");
    (marked.replacen('|', "", 1), offset)
}

#[track_caller]
fn assert_moves(cases: &[(&str, &str)], movement: impl Fn(&Words, usize) -> usize) {
    for &(before, after) in cases {
        let (text, offset) = caret(before);
        let (expected_text, expected) = caret(after);
        assert_eq!(text, expected_text, "the case pairs one text");

        let words = Words::new(&text);
        let actual = movement(&words, offset);
        let mut result = text.clone();
        result.insert(actual, '|');
        assert_eq!(result, after, "from {before:?}");
        assert_eq!(actual, expected);
    }
}

#[test]
fn forward_movement_stops_at_word_ends_except_on_windows() {
    let unix = [
        ("|(1) abc def", "(|1) abc def"),
        ("(|1) abc def", "(1|) abc def"),
        ("(1|) abc def", "(1)| abc def"),
        ("(1)| abc def", "(1) abc| def"),
        ("(1) |abc def", "(1) abc| def"),
        ("(1) a|bc def", "(1) abc| def"),
        ("(1) abc| def", "(1) abc def|"),
        ("(1) abc d|ef", "(1) abc def|"),
        ("(1) abc def|", "(1) abc def|"),
    ];
    let windows = [
        ("|(1) abc def", "(|1) abc def"),
        ("(|1) abc def", "(1|) abc def"),
        ("(1|) abc def", "(1) |abc def"),
        ("(1)| abc def", "(1) |abc def"),
        ("(1) |abc def", "(1) abc |def"),
        ("(1) a|bc def", "(1) abc |def"),
        ("(1) abc| def", "(1) abc |def"),
        ("(1) abc |def", "(1) abc def|"),
        ("(1) abc def|", "(1) abc def|"),
    ];

    assert_moves(&unix, |words, offset| words.next(offset, UNIX));
    assert_moves(&unix, |words, offset| words.next(offset, MAC));
    assert_moves(&windows, |words, offset| words.next(offset, WINDOWS));
}

#[test]
fn backward_movement_stops_at_word_starts_on_every_platform() {
    assert_moves(
        &[
            ("|(1) abc def", "|(1) abc def"),
            ("(|1) abc def", "|(1) abc def"),
            ("(1|) abc def", "(|1) abc def"),
            ("(1)| abc def", "(1|) abc def"),
            ("(1) |abc def", "(1|) abc def"),
            ("(1) a|bc def", "(1) |abc def"),
            ("(1) abc| def", "(1) |abc def"),
            ("(1) abc |def", "(1) |abc def"),
            ("(1) abc def|", "(1) abc |def"),
            ("abc |((())) def", "|abc ((())) def"),
            ("abc ((())) |def", "abc |((())) def"),
            ("abc |32.3 def", "|abc 32.3 def"),
            ("abc 32.3 |def", "abc |32.3 def"),
        ],
        Words::previous,
    );
}

#[test]
fn punctuation_and_emoji_runs_are_single_stops() {
    assert_moves(
        &[
            ("|abc...def", "abc|...def"),
            ("ab|c...def", "abc|...def"),
            ("abc|...def", "abc...|def"),
            ("abc.|..def", "abc...|def"),
            ("abc..|.def", "abc...|def"),
            ("abc...|def", "abc...def|"),
            ("|abc ((())) def", "abc| ((())) def"),
            ("abc |((())) def", "abc ((()))| def"),
            ("abc |😂 def", "abc 😂| def"),
            ("abc |😂😂 def", "abc 😂😂| def"),
        ],
        |words, offset| words.next(offset, UNIX),
    );
    assert_moves(
        &[
            ("|abc 😂 def", "abc |😂 def"),
            ("abc |😂 def", "abc 😂 |def"),
            ("abc 😂 |def", "abc 😂 def|"),
        ],
        |words, offset| words.next(offset, WINDOWS),
    );
}

#[test]
fn words_keep_contractions_and_decimal_numbers_together() {
    assert_moves(
        &[
            ("|can't wait", "can't| wait"),
            ("|abc 32.3 def", "abc| 32.3 def"),
            ("abc |32.3 def", "abc 32.3| def"),
            ("|snake_case x", "snake_case| x"),
        ],
        |words, offset| words.next(offset, UNIX),
    );
    assert_moves(
        &[("|can't wait", "can't |wait"), ("|32.3 x", "32.3 |x")],
        |words, offset| words.next(offset, WINDOWS),
    );
    assert_moves(&[("can't| wait", "|can't wait")], Words::previous);
}

#[test]
fn line_breaks_are_stops_that_windows_never_skips_with_spaces() {
    assert_moves(
        &[
            ("|    {\n", "    |{\n"),
            ("    |{\n", "    {|\n"),
            ("foo|\n    {\n", "foo\n    |{\n"),
            ("|\n   .", "\n   |."),
            ("|\n.", "\n|."),
            ("f|oo{bar}", "foo|{bar}"),
            ("foo|{bar}", "foo{|bar}"),
            ("foo{|bar}", "foo{bar|}"),
            ("foo|{ { bar} }", "foo{ |{ bar} }"),
            ("foo{ |{ bar} }", "foo{ { |bar} }"),
            ("foo{ { bar|} }", "foo{ { bar} |}"),
            ("|{\nhello\n}", "{|\nhello\n}"),
            ("{|\nhello\n}", "{\n|hello\n}"),
            ("{\nhe|llo\n}", "{\nhello|\n}"),
            ("{\nhello|\n}", "{\nhello\n|}"),
            ("ab|c\n def", "abc|\n def"),
            ("abc|\n def", "abc\n |def"),
            ("abc|\n\ndef", "abc\n|\ndef"),
        ],
        |words, offset| words.next(offset, WINDOWS),
    );
    assert_moves(
        &[
            ("ab|c\n def", "abc|\n def"),
            ("abc|\n def", "abc\n| def"),
            ("abc\n| def", "abc\n def|"),
        ],
        |words, offset| words.next(offset, UNIX),
    );
    assert_moves(
        &[("abc\n |def", "abc|\n def"), ("abc\n|\ndef", "abc|\n\ndef")],
        Words::previous,
    );
}

#[test]
fn crlf_is_one_line_break() {
    assert_moves(&[("a|\r\nb", "a\r\n|b")], |words, offset| {
        words.next(offset, UNIX)
    });
    assert_moves(&[("a\r\n|b", "a|\r\nb")], Words::previous);
}

#[test]
fn chinese_japanese_and_thai_words_come_from_dictionaries_and_models() {
    // Without them, every ideograph and Thai letter would be a word of its
    // own. The expectations match Chromium's (ICU4C's) segmentation.
    assert_moves(
        &[
            ("|ゼルダの伝説", "ゼルダ|の伝説"),
            ("ゼルダの|伝説", "ゼルダの伝説|"),
            ("|超级马里奥奥德赛", "超级|马里奥奥德赛"),
            ("|薩爾達傳說", "薩爾|達傳說"),
            ("|ภาษาไทยง่าย", "ภาษา|ไทยง่าย"),
        ],
        |words, offset| words.next(offset, UNIX),
    );
    assert_moves(&[("ゼルダの伝説|", "ゼルダの|伝説")], Words::previous);
}

#[test]
fn analysis_of_the_empty_text_has_no_stops() {
    let words = Words::new("");
    assert_eq!(words.next(0, WINDOWS), 0);
    assert_eq!(words.previous(0), 0);
}

#[test]
fn mac_extension_collapses_onto_the_anchor_before_crossing_it() {
    for policy in [WINDOWS, UNIX] {
        assert_eq!(policy.extended_focus(5, 3, 8), 8);
    }

    assert_eq!(MAC.extended_focus(5, 3, 8), 5);
    assert_eq!(MAC.extended_focus(5, 8, 2), 5);
    assert_eq!(MAC.extended_focus(5, 5, 8), 8);
    assert_eq!(MAC.extended_focus(5, 3, 1), 1);
}

#[test]
fn double_click_selects_the_unit_under_the_pointer() {
    let text = "alpha  beta... gamma\nnext";
    let words = Words::new(text);
    let select = |character, policy| {
        let clicked = words.selection_at(character, policy);
        &text[clicked.unit.start..clicked.click_end]
    };

    // Every character of a word selects it.
    for character in [0, 2, 4] {
        assert_eq!(select(character, UNIX), "alpha");
        assert_eq!(select(character, WINDOWS), "alpha  ");
    }

    // A space belongs to the spaces, not the word before.
    assert_eq!(select(5, WINDOWS), "  ");
    assert_eq!(select(11, UNIX), "...");
    assert_eq!(select(11, WINDOWS), "... ");
    // Right of a line's last character: the word, without the line break.
    assert_eq!(select(20, WINDOWS), "gamma");
    assert_eq!(select(text.len(), WINDOWS), "next");

    // Dragging adds units without the trailing spaces.
    assert_eq!(&text[words.unit_at(2)], "alpha");
    assert_eq!(&text[words.unit_at(6)], "  ");
}

#[test]
fn an_empty_line_selects_nothing() {
    let words = Words::new("a\n\nb");
    for (words, at) in [(words, 2), (Words::new(""), 0)] {
        let clicked = words.selection_at(at, WINDOWS);
        assert_eq!(clicked.unit, at..at);
        assert_eq!(clicked.click_end, at);
    }
}

#[test]
fn directional_word_drag_uses_the_pressed_unit_after_the_click() {
    use crate::text::words::drag_by_units;

    // The sequence measured in Chromium for both a textarea and selectable
    // text. In particular, returning from the left keeps a backward selection.
    let words = Words::new("alpha beta   gamma");
    let clicked = words.selection_at(8, WINDOWS);
    assert_eq!(clicked.click_end, 13);
    let mut anchor = clicked.unit.start;

    for (caret, expected) in [
        (8, (6, 10)),
        (2, (10, 0)),
        (8, (10, 6)),
        (14, (6, 18)),
        (8, (6, 10)),
        (11, (6, 13)),
    ] {
        let selection = drag_by_units(clicked.unit.clone(), anchor, caret, words.unit_at(caret));
        assert_eq!(selection, expected);
        anchor = selection.0;
    }
}

#[test]
fn a_mark_on_a_space_stays_with_its_space() {
    // A space and a combining mark are one user-perceived character: no stop
    // may fall between them, and word deletion must take both. The mark is
    // printable, so Blink's forward scan stops right after it everywhere.
    let text = " \u{301}x";
    let words = Words::new(text);
    assert_eq!(words.previous(3), 0);
    assert_eq!(words.next(0, WINDOWS), 3);
    assert_eq!(words.next(0, UNIX), 3);
}

#[test]
fn windows_skips_a_mark_that_joins_the_last_space() {
    // After "a", Windows passes the whitespace that follows a word. The mark
    // joins the space into one character, so the stop comes after the mark,
    // not between the two.
    let text = "a \u{301}b";
    let words = Words::new(text);
    assert_eq!(words.next(0, WINDOWS), 4);
    assert_eq!(words.next(0, UNIX), 1);

    // After a tab the mark is a character of its own (GB4): the stop comes
    // before it, and Ctrl+Delete leaves it.
    let words = Words::new("a\t\u{301}b");
    assert_eq!(words.next(0, WINDOWS), 2);

    // Several marks after a space all join it.
    let words = Words::new("a \u{301}\u{302}b");
    assert_eq!(words.next(0, WINDOWS), 6);
}

#[test]
fn a_long_run_of_whitespace_is_analyzed_in_one_pass() {
    // Every tab is a candidate. Finding each one's stop by scanning the rest
    // of the run took the square of its length; this would not finish.
    let text = format!("a{}b", "\t".repeat(200_000));
    let words = Words::new(&text);
    assert_eq!(words.next(0, WINDOWS), text.len() - 1);
    assert_eq!(words.next(1, WINDOWS), text.len() - 1);
    assert_eq!(words.next(0, UNIX), 1);
}

#[test]
fn punctuation_after_a_non_alphanumeric_word_end_continues_the_word() {
    // Blink stops between a word and punctuation only after a letter or
    // digit. After an underscore its forward scan keeps going.
    let forward = [
        ("|foo_...bar", "foo_...|bar"),
        ("foo_.|..bar", "foo_...|bar"),
    ];
    assert_moves(&forward, |words, offset| words.next(offset, UNIX));
    assert_moves(&forward, |words, offset| words.next(offset, WINDOWS));
    assert_moves(
        &[
            ("foo_...|bar", "foo_|...bar"),
            ("foo_|...bar", "|foo_...bar"),
        ],
        Words::previous,
    );

    // After a letter, the word's end is still a stop.
    assert_moves(&[("|foo...bar", "foo|...bar")], |words, offset| {
        words.next(offset, UNIX)
    });
}

#[test]
fn the_scan_tests_characters_as_blink_does() {
    let forward = [
        // A zero-width space is neither punctuation nor whitespace: the scan
        // stops before it instead of accumulating it.
        ("|foo_\u{200B}...bar", "foo_|\u{200B}...bar"),
        // A vowel sign, a letter number and a letter outside the Basic
        // Multilingual Plane are not alphanumeric for Blink (ICU's letters and
        // decimal digits, tested per UTF-16 code unit), so the punctuation
        // after them accumulates.
        ("|\u{915}\u{93E}...bar", "\u{915}\u{93E}...|bar"),
        ("|\u{216B}...bar", "\u{216B}...|bar"),
        ("|\u{1D400}...bar", "\u{1D400}...|bar"),
        // An underscore between punctuation is punctuation too.
        ("|foo_..._...bar", "foo_..._...|bar"),
    ];
    assert_moves(&forward, |words, offset| words.next(offset, UNIX));
    assert_moves(&forward, |words, offset| words.next(offset, WINDOWS));
}

#[test]
fn line_and_paragraph_separators_are_printable_characters_in_blink() {
    // Blink's line breaks are LF and CR only. The separators are printable
    // and not whitespace there, so movement stops next to them like next to
    // punctuation. Windows' forward movement passes characters whose bidi
    // class is whitespace, which U+2028 is and U+2029 is not.
    for (separator, windows_lands_after_it) in [('\u{2028}', true), ('\u{2029}', false)] {
        let text = format!("a{separator}b");
        let after_separator = 1 + separator.len_utf8();
        let words = Words::new(&text);
        assert_eq!(words.previous(after_separator), 1, "{separator:?}");
        assert_eq!(words.next(0, UNIX), 1, "{separator:?}");
        assert_eq!(
            words.next(0, WINDOWS),
            if windows_lands_after_it {
                after_separator
            } else {
                1
            },
            "{separator:?}"
        );
    }
}
