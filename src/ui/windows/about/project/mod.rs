//! Project information embedded by Cargo. This module selects a translation
//! and builds a selectable document, without opening windows or making requests.

use crate::localization::{CalendarDate, Label, locale, long_date, resolve};
use livesplit_core::Lang;
use livesplit_gui::markdown::{Block, Content, Document, Format, Kind, SoftBreaks, Span};

pub const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

pub struct Change {
    pub commit: &'static str,
    pub date: CalendarDate,
    pub messages: &'static [(&'static str, &'static str)],
}

include!(concat!(env!("OUT_DIR"), "/about.rs"));

impl Change {
    fn message(&self, locale: &str) -> &str {
        let base = locale.split('-').next().unwrap_or(locale);
        [locale, base, "en", "en-US"]
            .into_iter()
            .find_map(|wanted| {
                self.messages
                    .iter()
                    .find(|(lang, _)| lang.eq_ignore_ascii_case(wanted))
            })
            .or_else(|| self.messages.first())
            .map_or("", |(_, text)| *text)
    }
}

fn paragraph(kind: Kind, text: impl Into<String>, link: Option<String>) -> Block {
    Block {
        kind,
        spans: vec![Span {
            content: Content::Text(text.into()),
            format: Format {
                link,
                ..Format::default()
            },
        }],
        ..Block::default()
    }
}

pub fn document(lang: Lang, changes: &[Change], has_contributors: bool) -> Document {
    let mut doc = Document {
        blocks: vec![
            paragraph(
                Kind::Paragraph,
                format!("{} {BUILD_DATE}", resolve(Label::AboutVersionPrefix, lang)),
                HEAD.map(|hash| format!("{REPOSITORY}/commit/{hash}")),
            ),
            paragraph(
                Kind::Paragraph,
                resolve(Label::AboutDescription, lang),
                None,
            ),
            paragraph(
                Kind::Paragraph,
                resolve(Label::AboutViewSource, lang),
                Some(REPOSITORY.into()),
            ),
        ],
    };

    // Source archives and early development builds can have no marked history.
    // Keep empty sections out of the reading and keyboard navigation order.
    if !changes.is_empty() {
        doc.blocks.push(paragraph(
            Kind::Heading(2),
            resolve(Label::AboutRecentChanges, lang),
            None,
        ));
        for change in changes {
            // Match the web About layout: the date belongs to Recent Changes
            // and the authored Markdown sits one level further under its date.
            doc.blocks.push(Block {
                section_depth: 1,
                ..paragraph(
                    Kind::Paragraph,
                    long_date(lang, change.date),
                    Some(format!("{REPOSITORY}/commit/{}", change.commit)),
                )
            });
            // Commit authors wrap prose for Git. The About window supplies its
            // own line width, so only explicit Markdown breaks start a new line.
            let mut message =
                Document::parse_with_soft_breaks(change.message(locale(lang)), SoftBreaks::Space);
            message.resolve_urls(&format!("{REPOSITORY}/blob/{}/", change.commit));
            for mut block in message.blocks {
                block.section_depth = 2;
                doc.blocks.push(block);
            }
        }
    }
    if has_contributors {
        doc.blocks.push(paragraph(
            Kind::Heading(2),
            resolve(Label::AboutContributors, lang),
            None,
        ));
    }
    doc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localized_notes_keep_links_structure_and_utc_date() {
        let change = Change {
            commit: "deadbeef",
            date: CalendarDate {
                year: 2026,
                month: 3,
                day: 9,
            },
            messages: &[
                ("en", "Fallback"),
                ("pt", "**Mudança**"),
                ("pt-BR", "[Detalhes](notes.md)"),
            ],
        };
        assert_eq!(change.message("pt-PT"), "**Mudança**");
        assert_eq!(change.message("de"), "Fallback");
        let doc = document(Lang::BrazilianPortuguese, &[change], false);
        let date = &doc.blocks[4].spans[0];
        assert_eq!(date.content, Content::Text("9 de março de 2026".into()));
        assert_eq!(
            date.format.link.as_deref(),
            Some(concat!(env!("CARGO_PKG_REPOSITORY"), "/commit/deadbeef"))
        );
        assert_eq!(doc.blocks[3].section_depth, 0);
        assert_eq!(doc.blocks[4].section_depth, 1);
        assert_eq!(doc.blocks[5].section_depth, 2);
        assert_eq!(doc.blocks[5].indent, 0, "the note is an ordinary paragraph");
        assert_eq!(
            doc.blocks[5].spans[0].format.link.as_deref(),
            Some(concat!(
                env!("CARGO_PKG_REPOSITORY"),
                "/blob/deadbeef/notes.md"
            ))
        );
        assert_eq!(document(Lang::English, &[], false).blocks.len(), 3);
    }

    #[test]
    fn changelog_reflows_commit_wrapping_and_preserves_authored_breaks() {
        let change = Change {
            commit: "deadbeef",
            date: CalendarDate {
                year: 2026,
                month: 3,
                day: 9,
            },
            messages: &[(
                "en",
                "**LiveSplit One**\ncontinues here.  \nNext line.\\\nLast line.\n\n```\none\ntwo\n```",
            )],
        };
        let doc = document(Lang::English, &[change], false);
        let mut entry = doc.blocks.iter().filter(|block| block.section_depth == 2);
        let prose = entry.next().unwrap();
        assert!(prose.spans[0].format.bold);
        assert_eq!(
            prose.spans[1].content,
            Content::Text(" continues here.\nNext line.\nLast line.".into())
        );

        let code = entry.next().unwrap();
        assert_eq!(code.kind, Kind::Code);
        assert_eq!(code.spans[0].content, Content::Text("one\ntwo\n".into()));
        assert!(entry.next().is_none());
    }
}
