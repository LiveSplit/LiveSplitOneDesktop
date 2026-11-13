//! Word movement over Unicode's default segmentation, independent of the
//! platform provider. Cases mirror Blink's `visible_units_word_test.cc` (with
//! HTML whitespace collapsing applied by hand); `|` marks the caret.

use crate::words::{Policy, Words, unicode_boundaries};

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

/// Analyze with the hermetic Rust provider, whatever the platform uses.
fn unicode(text: &str) -> Words {
    let mut boundaries = Vec::new();
    unicode_boundaries(text, &mut boundaries);
    from_boundaries(text, boundaries)
}

fn from_boundaries(text: &str, mut boundaries: Vec<usize>) -> Words {
    let mut words = Words::default();
    words.build(text, &mut boundaries);
    words
}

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

        let words = unicode(&text);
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
fn every_ideograph_is_a_word_without_a_dictionary() {
    // Unicode's default rules have no dictionary for scripts written without
    // spaces. A native provider may group these differently.
    assert_moves(&[("|日本語", "日|本語")], |words, offset| {
        words.next(offset, UNIX)
    });
}

#[test]
fn native_units_with_trailing_spaces_and_line_breaks_are_split() {
    // Windows' selectable word units fold following whitespace into a word,
    // including a line break (observed on build 26300).
    let text = "abc\n def";
    let words = from_boundaries(text, vec![0, 5, 8]);
    assert_eq!(words.next(0, WINDOWS), 3);
    assert_eq!(words.next(3, WINDOWS), 5);
    assert_eq!(words.next(3, UNIX), 4);
    assert_eq!(words.previous(5), 3);

    let text = "alpha beta";
    let words = from_boundaries(text, vec![6, 0, 10, 6]);
    assert_eq!(words.next(0, WINDOWS), 6);
    assert_eq!(words.next(0, UNIX), 5);
}

#[test]
fn boundaries_inside_characters_are_ignored() {
    let text = "éa b";
    let words = from_boundaries(text, vec![1, 3]);
    assert_eq!(words.next(0, UNIX), 3);
    assert_eq!(words.previous(3), 0);
}

#[test]
fn analysis_of_the_empty_text_has_no_stops() {
    let words = unicode("");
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
    use crate::graphics::text::Affinity::{Downstream, Upstream};

    let text = "alpha  beta... gamma\nnext";
    let words = unicode(text);
    let select = |offset, affinity, policy| {
        let range = words.selection_at(offset, affinity, policy);
        &text[range]
    };

    // Inside a word, and on either half of its first and last characters.
    for (offset, affinity) in [
        (2, Downstream),
        (0, Downstream),
        (1, Upstream),
        (5, Upstream),
    ] {
        assert_eq!(select(offset, affinity, UNIX), "alpha");
        assert_eq!(select(offset, affinity, WINDOWS), "alpha  ");
    }

    // The left half of a space belongs to the spaces, not the word before.
    assert_eq!(select(5, Downstream, WINDOWS), "  ");
    assert_eq!(select(11, Downstream, UNIX), "...");
    assert_eq!(select(11, Downstream, WINDOWS), "... ");
    // Right of a line's last character: the word, without the line break.
    assert_eq!(select(20, Downstream, WINDOWS), "gamma");
    assert_eq!(select(text.len(), Downstream, WINDOWS), "next");

    // Dragging adds units without the trailing spaces.
    assert_eq!(&text[words.unit_at(2, Downstream)], "alpha");
    assert_eq!(&text[words.unit_at(6, Downstream)], "  ");
}

#[test]
fn an_empty_line_selects_nothing() {
    use crate::graphics::text::Affinity::Downstream;

    let words = unicode("a\n\nb");
    assert_eq!(words.selection_at(2, Downstream, WINDOWS), 2..2);
    assert_eq!(unicode("").selection_at(0, Downstream, WINDOWS), 0..0);
}

#[test]
fn dragging_keeps_the_initial_unit_and_anchors_at_its_far_edge() {
    use crate::words::drag_by_units;

    // "alpha beta gamma" with "beta " double-clicked (Windows).
    let initial = 6..11;
    assert_eq!(drag_by_units(initial.clone(), 11..16), (6, 16));
    assert_eq!(drag_by_units(initial.clone(), 6..10), (6, 11));
    assert_eq!(drag_by_units(initial, 0..5), (11, 0));
}
