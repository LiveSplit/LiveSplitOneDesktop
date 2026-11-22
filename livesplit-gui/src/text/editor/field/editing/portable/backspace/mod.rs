//! What one Backspace removes before the caret when nothing is selected.
//!
//! Backspace is not the mirror of forward Delete. Forward Delete removes a
//! whole user-perceived character (an extended grapheme cluster), but
//! Backspace removes only the last code point of most characters, so a
//! mistyped accent, Thai vowel mark, Devanagari sign or conjoining Hangul jamo
//! can be corrected without retyping its base: `é` written as `e` + U+0301
//! becomes `e`, `ที่` becomes `ที`. Sequences that only make sense as a whole
//! are removed together: CRLF, keycaps (`1️⃣`), emoji with a skin tone or a
//! variation selector, ZWJ sequences (`👩‍💻`), flags (pairs of regional
//! indicators, counted from the start of the run) and emoji tag sequences.
//!
//! This is a port of Chromium's `BackspaceStateMachine`
//! (`third_party/blink/renderer/core/editing/state_machines/`), the reference
//! for how Backspace behaves in every browser text field, and the tests follow
//! its cases. Copyright 2016 The Chromium Authors; used under Chromium's
//! BSD-style license. The emoji predicates come from Blink's `character.cc`,
//! copyright 2014 Google Inc. and used under its BSD-style license. Blink works on UTF-16 and repairs unpaired
//! surrogates; a Rust string cannot contain those, so the port walks `char`s
//! instead. Offsets are UTF-8 byte offsets on character boundaries. The
//! module owns no text, selection or history.

use icu_properties::{
    CodePointMapData, CodePointSetData,
    props::{
        CanonicalCombiningClass, Emoji, EmojiModifier, EmojiModifierBase, ExtendedPictographic,
        RegionalIndicator, VariationSelector,
    },
};

/// U+20E3 COMBINING ENCLOSING KEYCAP, which ends a keycap sequence.
const KEYCAP: char = '\u{20E3}';
/// U+200D ZERO WIDTH JOINER, which joins emoji into one sequence.
const ZWJ: char = '\u{200D}';
/// U+E007F CANCEL TAG, which ends an emoji tag sequence.
const CANCEL_TAG: char = '\u{E007F}';

/// Where a Backspace from `caret` starts deleting: everything from the
/// returned offset to `caret` goes. `caret` must be a character boundary;
/// at the start of the text, the result is 0 and nothing is deleted.
pub(crate) fn backspace_start(text: &str, caret: usize) -> usize {
    let mut preceding = text[..caret].char_indices().rev();
    let Some((last, character)) = preceding.next() else {
        return 0;
    };

    let mut machine = Machine {
        start: last,
        state: State::initial(character, last),
        tag_base: false,
    };

    for (index, character) in preceding {
        if !machine.feed(index, character) {
            break;
        }
    }

    machine.finish()
}

/// What the characters seen so far, nearest the caret first, are part of.
/// States that wait for a base remember where a variation selector they have
/// not committed to yet began.
#[derive(Clone, Copy)]
enum State {
    BeforeLineFeed,
    BeforeKeycap,
    BeforeVariationSelectorAndKeycap,
    BeforeEmojiModifier,
    BeforeVariationSelectorAndEmojiModifier,
    BeforeVariationSelector,
    BeforeZwjEmoji,
    BeforeZwj,
    BeforeVariationSelectorAndZwj,
    /// A run of regional indicators: the nearest one starts at `nearest`, the
    /// one before it at `pair`. An odd run deletes one, an even run a flag.
    RegionalIndicators {
        nearest: usize,
        pair: Option<usize>,
        odd: bool,
    },
    BeforeTagTerminator,
    InTagSequence,
    Finished,
}

impl State {
    /// The state after the code point right before the caret.
    fn initial(character: char, index: usize) -> Self {
        if character == '\n' {
            Self::BeforeLineFeed
        } else if is_variation_selector(character) {
            Self::BeforeVariationSelector
        } else if is_regional_indicator(character) {
            Self::RegionalIndicators {
                nearest: index,
                pair: None,
                odd: true,
            }
        } else if is_emoji_modifier(character) {
            Self::BeforeEmojiModifier
        } else if is_pictographic(character) {
            Self::BeforeZwjEmoji
        } else if character == KEYCAP {
            Self::BeforeKeycap
        } else if character == CANCEL_TAG {
            Self::BeforeTagTerminator
        } else {
            Self::Finished
        }
    }
}

struct Machine {
    /// Where the deletion currently starts.
    start: usize,
    state: State,
    /// Inside a tag sequence's base, which ends the sequence: a ZWJ before it
    /// belongs to another sequence (UTS #51 ED-14a).
    tag_base: bool,
}

impl Machine {
    /// Feed the next preceding code point, which starts at `index`. Returns
    /// whether the machine needs more.
    fn feed(&mut self, index: usize, character: char) -> bool {
        self.state = match self.state {
            State::BeforeLineFeed => {
                if character == '\r' {
                    self.start = index;
                }
                State::Finished
            }
            State::BeforeKeycap => {
                if is_variation_selector(character) {
                    State::BeforeVariationSelectorAndKeycap
                } else {
                    if is_keycap_base(character) {
                        self.start = index;
                    }
                    State::Finished
                }
            }
            State::BeforeVariationSelectorAndKeycap => {
                if is_keycap_base(character) {
                    self.start = index;
                }
                State::Finished
            }
            State::BeforeEmojiModifier => {
                if is_variation_selector(character) {
                    State::BeforeVariationSelectorAndEmojiModifier
                } else if is_emoji_modifier_base(character) {
                    self.start = index;
                    self.after_emoji_base()
                } else {
                    State::Finished
                }
            }
            State::BeforeVariationSelectorAndEmojiModifier => {
                if is_emoji_modifier_base(character) {
                    self.start = index;
                }
                State::Finished
            }
            State::BeforeVariationSelector => {
                if is_pictographic(character) {
                    self.start = index;
                    self.after_emoji_base()
                } else {
                    // A text-style or emoji-style selector on any other
                    // starter goes with it; a selector after a mark or
                    // another selector goes alone.
                    if !is_variation_selector(character) && is_starter(character) {
                        self.start = index;
                    }
                    State::Finished
                }
            }
            State::BeforeZwjEmoji => {
                if character == ZWJ {
                    State::BeforeZwj
                } else {
                    State::Finished
                }
            }
            State::BeforeZwj => {
                if is_pictographic(character) {
                    self.start = index;
                    if is_emoji_modifier(character) {
                        State::BeforeEmojiModifier
                    } else {
                        State::BeforeZwjEmoji
                    }
                } else if is_variation_selector(character) {
                    State::BeforeVariationSelectorAndZwj
                } else {
                    State::Finished
                }
            }
            State::BeforeVariationSelectorAndZwj => {
                if is_pictographic(character) {
                    self.start = index;
                    State::BeforeZwjEmoji
                } else {
                    State::Finished
                }
            }
            State::RegionalIndicators { nearest, pair, odd } => {
                if is_regional_indicator(character) {
                    State::RegionalIndicators {
                        nearest,
                        pair: pair.or(Some(index)),
                        odd: !odd,
                    }
                } else {
                    State::Finished
                }
            }
            State::BeforeTagTerminator => {
                if is_tag(character) {
                    self.start = index;
                    State::InTagSequence
                } else {
                    // Not a tag sequence: the CANCEL TAG goes alone.
                    State::Finished
                }
            }
            State::InTagSequence => {
                if is_tag(character) {
                    self.start = index;
                    State::InTagSequence
                } else if is_emoji_modifier(character) {
                    self.start = index;
                    self.tag_base = true;
                    State::BeforeEmojiModifier
                } else if is_variation_selector(character) {
                    self.start = index;
                    self.tag_base = true;
                    State::BeforeVariationSelector
                } else {
                    if is_pictographic(character) {
                        self.start = index;
                    }
                    State::Finished
                }
            }
            State::Finished => State::Finished,
        };

        // A run of regional indicators decides its extent only at its end.
        if let State::RegionalIndicators { nearest, pair, odd } = self.state {
            self.start = if odd {
                nearest
            } else {
                pair.unwrap_or(nearest)
            };
        }

        !matches!(self.state, State::Finished)
    }

    /// After an emoji base: a ZWJ before it joins a longer sequence, unless
    /// the base belongs to a tag sequence.
    fn after_emoji_base(&mut self) -> State {
        if self.tag_base {
            self.tag_base = false;
            State::Finished
        } else {
            State::BeforeZwjEmoji
        }
    }

    fn finish(self) -> usize {
        self.start
    }
}

fn is_variation_selector(character: char) -> bool {
    CodePointSetData::new::<VariationSelector>().contains(character)
}

fn is_regional_indicator(character: char) -> bool {
    CodePointSetData::new::<RegionalIndicator>().contains(character)
}

fn is_emoji_modifier(character: char) -> bool {
    CodePointSetData::new::<EmojiModifier>().contains(character)
}

fn is_emoji_modifier_base(character: char) -> bool {
    CodePointSetData::new::<EmojiModifierBase>().contains(character)
}

/// Blink's `IsExtendedPictographicGb11`: Extended_Pictographic or Emoji. The
/// union also covers emoji modifiers, which a ZWJ sequence can end with.
fn is_pictographic(character: char) -> bool {
    CodePointSetData::new::<ExtendedPictographic>().contains(character)
        || CodePointSetData::new::<Emoji>().contains(character)
}

/// The characters a keycap can enclose (UTS #51 `emoji_keycap_sequence`).
fn is_keycap_base(character: char) -> bool {
    matches!(character, '0'..='9' | '#' | '*')
}

/// The tag characters of a valid emoji tag sequence: tag digits and
/// lowercase tag letters, as Blink's `IsEmojiTagSequence` accepts (UTS #51
/// valid emoji tag sequences). Other tag characters are not part of one, so
/// a cancel tag after them goes alone.
fn is_tag(character: char) -> bool {
    ('\u{E0030}'..='\u{E0039}').contains(&character)
        || ('\u{E0061}'..='\u{E007A}').contains(&character)
}

/// Whether `character` has canonical combining class 0, so it is no mark
/// that combines with a preceding character.
fn is_starter(character: char) -> bool {
    CodePointMapData::<CanonicalCombiningClass>::new().get(character)
        == CanonicalCombiningClass::NotReordered
}

#[cfg(test)]
mod tests;
