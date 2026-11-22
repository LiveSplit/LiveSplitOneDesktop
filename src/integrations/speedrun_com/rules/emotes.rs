//! The web editor's fixed Twitch-emote vocabulary and literal-text expansion.
//! Emotes are images in the generic document model; code and link targets remain
//! literal. No mutable global renderer mode or network work is involved.

use livesplit_gui::markdown::{Content, Document, Span};

// Preserve the web renderer's IDs and scale. A sorted immutable table keeps a
// lookup logarithmic without initializing a process-wide hash map.
const EMOTES: &[(&str, u32)] = &[
    ("4Head", 354),
    (":(", 2),
    (":)", 1),
    (":-(", 2),
    (":-)", 1),
    (":-/", 10),
    (":-D", 3),
    (":-O", 8),
    (":-P", 12),
    (":-Z", 5),
    (":-\\", 10),
    (":-o", 8),
    (":-p", 12),
    (":-z", 5),
    (":/", 10),
    (":D", 3),
    (":O", 8),
    (":P", 12),
    (":Z", 5),
    (":\\", 10),
    (":o", 8),
    (":p", 12),
    (":z", 5),
    (";)", 11),
    (";-)", 11),
    (";-P", 13),
    (";-p", 13),
    (";P", 13),
    (";p", 13),
    ("<3", 9),
    (">(", 4),
    ("ANELE", 3792),
    ("AngryJack", 551866),
    ("ArgieB8", 51838),
    ("ArigatoNas", 160393),
    ("ArsonNoSexy", 50),
    ("AsianGlow", 74),
    ("B)", 7),
    ("B-)", 7),
    ("BCWarrior", 30),
    ("BabyRage", 22639),
    ("BatChest", 115234),
    ("BegWan", 160394),
    ("BibleThump", 86),
    ("BigBrother", 1904),
    ("BigPhish", 160395),
    ("BlargNaut", 114738),
    ("BlessRNG", 153556),
    ("BloodTrail", 69),
    ("BrainSlug", 115233),
    ("BrokeBack", 4057),
    ("BuddhaBar", 27602),
    ("CarlSmile", 166266),
    ("ChefFrank", 90129),
    ("CoolCat", 58127),
    ("CoolStoryBob", 123171),
    ("CorgiDerp", 49106),
    ("CrreamAwk", 191313),
    ("CurseLit", 116625),
    ("DAESuppy", 973),
    ("DBstyle", 73),
    ("DansGame", 33),
    ("DarkMode", 461298),
    ("DatSheffy", 111700),
    ("DendiFace", 58135),
    ("DogFace", 114835),
    ("DoritosChip", 102242),
    ("DrinkPurple", 110785),
    ("DxCat", 110734),
    ("EarthDay", 959018),
    ("EleGiggle", 4339),
    ("EntropyWins", 376765),
    ("FBtouchdown", 626795),
    ("FUNgineer", 244),
    ("FailFish", 360),
    ("FrankerZ", 65),
    ("FreakinStinkin", 117701),
    ("FunRun", 48),
    ("FutureMan", 98562),
    ("GOWAtreus", 953283),
    ("GOWKratos", 953285),
    ("GingerPower", 32),
    ("GivePLZ", 112291),
    ("GrammarKing", 3632),
    ("GreenTeam", 530890),
    ("HSCheers", 444572),
    ("HSWP", 446979),
    ("HappyJack", 551865),
    ("HassaanChop", 20225),
    ("HassanChop", 68),
    ("HeyGuys", 30259),
    ("HotPokket", 357),
    ("HumbleLife", 46881),
    ("InuyoFace", 160396),
    ("ItsBoshyTime", 133468),
    ("JKanStyle", 15),
    ("Jebaited", 114836),
    ("JonCarnage", 26),
    ("KAPOW", 133537),
    ("Kappa", 25),
    ("KappaClaus", 74510),
    ("KappaPride", 55338),
    ("KappaRoss", 70433),
    ("KappaWealth", 81997),
    ("Kappu", 160397),
    ("Keepo", 1902),
    ("KevinTurtle", 40),
    ("Kippa", 1901),
    ("KomodoHype", 81273),
    ("KonCha", 160400),
    ("Kreygasm", 41),
    ("LUL", 425618),
    ("MVGame", 142140),
    ("Mau5", 30134),
    ("MercyWing1", 1003187),
    ("MercyWing2", 1003189),
    ("MikeHogu", 81636),
    ("MingLee", 68856),
    ("MorphinTime", 156787),
    ("MrDestructoid", 28),
    ("NinjaGrumpy", 138325),
    ("NomNom", 90075),
    ("NotATK", 34875),
    ("NotLikeThis", 58765),
    ("OSFrog", 81248),
    ("OSSmooth", 918524),
    ("O_o", 6),
    ("OhMyDog", 81103),
    ("OneHand", 66),
    ("OpieOP", 100590),
    ("OptimizePrime", 16),
    ("PJSalt", 36),
    ("PJSugar", 102556),
    ("PMSTwin", 92),
    ("PRChase", 28328),
    ("PanicVis", 3668),
    ("PartyHat", 965738),
    ("PartyTime", 135393),
    ("PeoplesChamp", 3412),
    ("PermaSmug", 27509),
    ("PicoMause", 111300),
    ("PinkMercy", 1003190),
    ("PipeHype", 4240),
    ("PogChamp", 88),
    ("Poooound", 117484),
    ("PopCorn", 724216),
    ("PowerUpL", 425688),
    ("PowerUpR", 425671),
    ("PraiseIt", 38586),
    ("PrimeMe", 115075),
    ("PunOko", 160401),
    ("PunchTrees", 47),
    ("PurpleStar", 624501),
    ("R)", 14),
    ("R-)", 14),
    ("RaccAttack", 114870),
    ("RalpherZ", 1900),
    ("RedCoat", 22),
    ("RedTeam", 530888),
    ("ResidentSleeper", 245),
    ("RitzMitz", 4338),
    ("RlyTho", 134256),
    ("RuleFive", 107030),
    ("SMOrc", 52),
    ("SOTahoy", 848260),
    ("SOTshark", 848256),
    ("SSSsss", 46),
    ("SabaPing", 160402),
    ("SeemsGood", 64138),
    ("SeriousSloth", 81249),
    ("ShadyLulu", 52492),
    ("ShazBotstix", 87),
    ("SmoocherZ", 89945),
    ("SoBayed", 1906),
    ("SoonerLater", 134472),
    ("Squid1", 191762),
    ("Squid2", 191763),
    ("Squid3", 191764),
    ("Squid4", 191767),
    ("StinkyCheese", 90076),
    ("StoneLightning", 17),
    ("StrawBeary", 114876),
    ("SuperVinlin", 118772),
    ("SwiftRage", 34),
    ("TBAngel", 143490),
    ("TF2John", 1899),
    ("TPFufun", 508650),
    ("TPcrunchyroll", 323914),
    ("TTours", 38436),
    ("TakeNRG", 112292),
    ("TearGlove", 160403),
    ("TehePelo", 160404),
    ("ThankEgg", 160392),
    ("TheIlluminati", 145315),
    ("TheRinger", 18),
    ("TheTarFu", 111351),
    ("TheThing", 7427),
    ("ThunBeast", 1898),
    ("TinyFace", 111119),
    ("TombRaid", 864205),
    ("TooSpicy", 114846),
    ("TriHard", 120232),
    ("TwitchLit", 166263),
    ("TwitchRPG", 191747),
    ("TwitchUnity", 196892),
    ("TwitchVotes", 479745),
    ("UWot", 134255),
    ("UnSane", 111792),
    ("UncleNox", 114856),
    ("VoHiYo", 81274),
    ("VoteNay", 106294),
    ("VoteYea", 106293),
    ("WTRuck", 114847),
    ("WholeWheat", 1896),
    ("WutFace", 28087),
    ("YouDontSay", 134254),
    ("YouWHY", 4337),
    ("bleedPurple", 62835),
    ("cmonBruh", 84608),
    ("copyThis", 112288),
    ("duDudu", 62834),
    ("imGlitch", 112290),
    ("mcaT", 35063),
    ("o_O", 6),
    ("panicBasket", 22998),
    ("pastaThat", 112289),
    ("riPepperonis", 62833),
    ("twitchRaid", 62836),
];

fn token_character(character: char) -> bool {
    // Hyphens belong to the vocabulary's nose-bearing smileys (:-), B-), ...).
    // Splitting them as punctuation makes those table entries unreachable.
    character.is_ascii_alphanumeric()
        || "<):(-".contains(character)
        || "\\;_>#/]|".contains(character)
}

pub fn expand(document: &mut Document) {
    for block in &mut document.blocks {
        let original = std::mem::take(&mut block.spans);

        for span in original {
            let Content::Text(text) = &span.content else {
                block.spans.push(span);
                continue;
            };

            if span.format.code || span.format.link.is_some() {
                block.spans.push(span);
                continue;
            }

            let mut start = 0;

            while start < text.len() {
                let token = text[start..].chars().next().is_some_and(token_character);
                let end = text[start..]
                    .char_indices()
                    .find_map(|(offset, character)| {
                        (token_character(character) != token).then_some(start + offset)
                    })
                    .unwrap_or(text.len());
                let piece = &text[start..end];
                let content = if token {
                    EMOTES
                        .binary_search_by_key(&piece, |(name, _)| *name)
                        .ok()
                        .map(|index| Content::Image {
                            source: format!(
                                "https://static-cdn.jtvnw.net/emoticons/v1/{}/1.0",
                                EMOTES[index].1
                            ),
                            alt: piece.into(),
                            title: None,
                            inline: true,
                        })
                } else {
                    None
                }
                .unwrap_or_else(|| Content::Text(piece.into()));
                block.spans.push(Span {
                    content,
                    format: span.format.clone(),
                });
                start = end;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! Vocabulary lookup order and reachability, independent of Markdown syntax.

    use super::*;
    use livesplit_gui::markdown::{Block, Format};

    #[test]
    fn the_sorted_vocabulary_expands_every_emote() {
        assert!(EMOTES.windows(2).all(|pair| pair[0].0 < pair[1].0));

        let mut document = Document {
            blocks: vec![Block {
                spans: EMOTES
                    .iter()
                    .map(|(name, _)| Span {
                        content: Content::Text(format!(" {name} ")),
                        format: Format::default(),
                    })
                    .collect(),
                ..Block::default()
            }],
        };

        expand(&mut document);
        let names: Vec<_> = document.blocks[0]
            .spans
            .iter()
            .filter_map(|span| {
                if let Content::Image { alt, .. } = &span.content {
                    Some(alt.as_str())
                } else {
                    None
                }
            })
            .collect();

        assert_eq!(
            names,
            EMOTES.iter().map(|(name, _)| *name).collect::<Vec<_>>()
        );
    }
}
