//! Convert a shaped paragraph hit into caret and character positions in the source text.
//! Preserve affinity across soft wraps while walking supplementary characters only once.

use crate::{
    graphics::text::{Affinity, PositionWithAffinity},
    text::boundaries::walk_to_utf16,
};

/// What a paragraph hit means in `text`, as UTF-8 offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HitOffsets {
    /// Where a caret placed at the hit goes.
    pub caret: usize,
    /// Where the character under the hit starts, or the text's length right
    /// of its end. An upstream hit lies past the middle of the character
    /// before the reported position, so that character is the one under the
    /// pointer.
    pub character: usize,
    /// Which line the caret belongs to at a soft wrap: the hit's affinity,
    /// unless the position was inside a character and rounded down to its
    /// start. That start is not the boundary the renderer meant, so the
    /// caret stands before the character there (downstream) rather than
    /// after the one before it.
    pub affinity: Affinity,
}

/// Convert a paragraph hit on `text`. The character's side is resolved in
/// the paragraph's own UTF-16 units before converting: a renderer may report
/// a position inside a surrogate pair (Skia does for some right-to-left
/// runs), which the conversion rounds down to the start of that character.
/// Stepping back after converting would then land one character too far, on
/// the character before it.
///
/// Both offsets come from one walk over the text, since the character never
/// starts after the caret: hit testing runs on every pointer move of a drag,
/// and the walk is linear in the text before the hit.
pub(crate) fn hit_offsets(text: &str, hit: PositionWithAffinity) -> HitOffsets {
    let position = usize::try_from(hit.position).unwrap_or(0);
    let character_unit = match hit.affinity {
        Affinity::Upstream => position.saturating_sub(1),
        Affinity::Downstream => position,
    };
    let character = walk_to_utf16(text, (0, 0), character_unit);
    let caret = walk_to_utf16(text, character, position);
    let affinity = if caret.1 == position {
        hit.affinity
    } else {
        Affinity::Downstream
    };

    HitOffsets {
        caret: caret.0,
        character: character.0,
        affinity,
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        graphics::text::{Affinity, PositionWithAffinity},
        text::{boundaries::utf16_to_utf8, paragraph::hit::hit_offsets},
    };

    #[test]
    fn the_hit_side_picks_the_character_before_conversion() {
        // Two supplementary Adlam letters (two UTF-16 units each) after "x ".
        let text = "x \u{1E900}\u{1E901}";
        let hit = |position, affinity| {
            hit_offsets(text, PositionWithAffinity { position, affinity }).character
        };

        assert_eq!(hit(2, Affinity::Downstream), 2);
        assert_eq!(hit(4, Affinity::Upstream), 2);
        // A position inside the first letter's surrogate pair still names it.
        assert_eq!(hit(3, Affinity::Upstream), 2);
        assert_eq!(hit(3, Affinity::Downstream), 2);
        assert_eq!(hit(6, Affinity::Upstream), 6);
        assert_eq!(hit(6, Affinity::Downstream), text.len());
        assert_eq!(hit(0, Affinity::Upstream), 0);
    }

    #[test]
    fn a_hit_rounded_out_of_a_surrogate_pair_stands_before_its_character() {
        // Skia can report a position inside a supplementary letter's
        // surrogate pair. The caret rounds down to the letter's start, and
        // must stand before it rather than after the space before it.
        let text = "x \u{1E900}\u{1E901}";
        let offsets = |position, affinity| {
            let offsets = hit_offsets(text, PositionWithAffinity { position, affinity });
            (offsets.caret, offsets.affinity)
        };

        assert_eq!(offsets(3, Affinity::Upstream), (2, Affinity::Downstream));
        assert_eq!(offsets(3, Affinity::Downstream), (2, Affinity::Downstream));

        // At a real boundary the hit's own affinity stands.
        assert_eq!(offsets(4, Affinity::Upstream), (6, Affinity::Upstream));
        assert_eq!(offsets(2, Affinity::Upstream), (2, Affinity::Upstream));
    }

    #[test]
    fn one_walk_converts_the_caret_like_the_plain_conversion() {
        for text in ["", "x \u{1E900}\u{1E901}", "a\u{E9}\u{1F600}b"] {
            let units = text.encode_utf16().count();

            for position in 0..=units + 1 {
                for affinity in [Affinity::Upstream, Affinity::Downstream] {
                    let offsets = hit_offsets(
                        text,
                        PositionWithAffinity {
                            position: position as i32,
                            affinity,
                        },
                    );
                    assert_eq!(
                        offsets.caret,
                        utf16_to_utf8(text, position),
                        "{text:?} {position} {affinity:?}"
                    );
                    assert!(offsets.character <= offsets.caret);
                }
            }
        }
    }
}
